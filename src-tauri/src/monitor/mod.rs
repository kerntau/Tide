//! 本机 Agent 进程与会话采样。
//!
//! 只读：进程扫描（sysinfo）+ 各 Agent 的会话日志增量解析（Claude Code / Codex / Pi），
//! 输出一份 `Snapshot` 给 Tide 的看板和悬浮球。不落盘、不发网络请求、不保存消息正文。

mod ball;
pub(crate) use ball::BallSummary;
pub mod files;
pub mod parsers;
mod performance;
pub mod pricing;
mod requests;
pub use requests::{DailyUsage, Request};
pub(crate) use requests::{Page as RequestPage, Query as RequestQuery};
pub mod process;
pub mod sqlite;
#[cfg(windows)]
mod windows;
pub use parsers::Activity;
pub use performance::Performance;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sysinfo::System;

pub use files::Roots;
pub use parsers::AgentKind;

pub type Result<T> = std::result::Result<T, String>;

/// 活跃会话 / 吞吐量窗口（秒）。
const ACTIVE_SECS: i64 = 60;
/// 近 1 小时用量窗口（秒）。
const HOUR_SECS: i64 = 3600;
/// 趋势图分钟桶数。
const TREND_MINUTES: i64 = 60;
/// 会话明细保留时间（秒）：覆盖 60 分钟趋势 + 1 分钟活跃。
const SESSION_KEEP_SECS: i64 = 3700;
/// 高延迟阈值（毫秒）。
const SLOW_MS: u64 = 30_000;
/// 告警统计窗口（秒）。
const ALERT_WINDOW_SECS: i64 = 600;
/// 进程扫描节流间隔。
const PROCESS_SCAN_EVERY: Duration = Duration::from_millis(2500);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Usage {
    /// 新输入（不含缓存命中）。
    pub input: u64,
    /// 输出（包含 reasoning）。
    pub output: u64,
    /// 缓存命中读取。
    pub cache_read: u64,
    /// 缓存写入。
    pub cache_write: u64,
    /// 推理 token（output 的拆分，不额外相加）。
    pub reasoning: u64,
    /// 消息/响应条数。
    pub messages: u64,
    /// 估算成本（美元）；未知模型或未提供时为 null。
    pub cost: Option<f64>,
}

impl Usage {
    pub fn total_tokens(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write
    }

    pub fn cache_hit_rate(&self) -> Option<f64> {
        let denominator = self.input + self.cache_read + self.cache_write;
        (denominator > 0).then_some(self.cache_read as f64 / denominator as f64)
    }

    fn add(&mut self, other: &Usage) {
        self.input += other.input;
        self.output += other.output;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
        self.reasoning += other.reasoning;
        self.messages += other.messages;
        self.cost = add_cost(self.cost, other.cost);
    }
}

fn add_cost(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x + y),
        (Some(x), None) => Some(x),
        (None, Some(y)) => Some(y),
        (None, None) => None,
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Totals {
    pub running_agents: usize,
    pub processes: usize,
    pub sessions: usize,
    pub throughput: f64,
    pub today: Usage,
    pub hour: Usage,
    pub all: Usage,
    pub cache_hit_rate: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentSnapshot {
    /// 近 60 秒的去重用量。
    #[serde(default)]
    pub minute: Usage,
    /// 最近一小时有用量的秒，供速览切换趋势粒度。
    #[serde(default)]
    pub samples: Vec<UsageSample>,
    #[serde(default)]
    pub process_details: Vec<process::ProcessInfo>,
    /// 当前 Agent 的分钟用量与活跃会话，使用与总览相同的时间窗口。
    #[serde(default)]
    pub trend: Vec<TrendBucket>,
    pub id: String,
    pub name: String,
    /// 是否有 token 用量解析器（false 表示目前只有进程识别）。
    pub parser: bool,
    pub running: bool,
    pub processes: usize,
    pub sessions: usize,
    pub throughput: f64,
    pub last_activity: Option<i64>,
    pub today: Usage,
    pub hour: Usage,
    pub all: Usage,
    pub models: Vec<ModelUsage>,
    pub alerts: Vec<performance::AgentAlert>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelUsage {
    pub model: String,
    #[serde(default)]
    pub provider: Option<String>,
    pub agents: Vec<String>,
    pub hour: Usage,
    pub today: Usage,
    pub all: Usage,
    pub cache_hit_rate: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionSnapshot {
    /// 仅在本次快照内关联趋势采样，避免向前端重复传输长会话标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream: Option<usize>,
    /// 最近一次响应写入日志的毫秒时间，区别于请求发起时间。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_ms: Option<i64>,
    #[serde(default)]
    pub minute: Usage,
    #[serde(default)]
    pub last_request: Option<Request>,
    #[serde(default)]
    pub context: Option<ContextUsage>,
    #[serde(default)]
    pub has_requests: bool,
    #[serde(default)]
    pub activity: Activity,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub first_activity: i64,
    #[serde(default)]
    pub throughput: f64,
    #[serde(default)]
    pub latency_ms: Option<u64>,
    #[serde(default)]
    pub first_token_ms: Option<u64>,
    #[serde(default)]
    pub turn_ms: Option<u64>,
    pub id: String,
    pub agent: String,
    pub model: Option<String>,
    pub project: Option<String>,
    pub last_activity: i64,
    pub today: Usage,
}

/// 日志报告的最近一轮上下文用量和模型窗口上限。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ContextUsage {
    pub used: u64,
    pub limit: u64,
}

/// 同一会话同一秒内的输出和缓存统计。输入总数含缓存读取与写入，跨秒按 Token 加权。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UsageSample {
    #[serde(default)]
    pub stream: usize,
    pub ts: i64,
    pub output: u64,
    pub input_total: u64,
    pub cache_read: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrendBucket {
    pub minute: i64,
    pub output_tokens: u64,
    pub throughput: f64,
    pub sessions: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BackfillInfo {
    pub done: bool,
    pub total: usize,
    pub remaining: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub now: i64,
    pub totals: Totals,
    /// 管理窗口需要完整的候选列表。其他统计字段只包含已选来源。
    pub agents: Vec<AgentSnapshot>,
    pub models: Vec<ModelUsage>,
    pub active_sessions: Vec<SessionSnapshot>,
    /// 近一小时内有活动、已离开 60 秒窗口的会话。
    #[serde(default)]
    pub inactive_sessions: Vec<SessionSnapshot>,
    #[serde(default)]
    pub performance: Vec<Performance>,
    /// 最近 500 条本地请求，按时间倒序。
    #[serde(default)]
    pub requests: Vec<Request>,
    /// 历史汇总中只有别名的型号线索，不进入用量和费用计算。
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub model_hints: HashMap<String, String>,
    #[serde(default)]
    pub history_count: usize,
    /// 请求数量不变但 HTTP 计时或展示范围改变时，明细仍需刷新。
    #[serde(default)]
    pub history_revision: u64,
    #[serde(default)]
    pub daily: Vec<DailyUsage>,
    pub trend: Vec<TrendBucket>,
    pub warnings: Vec<String>,
    pub backfill: BackfillInfo,
}

#[derive(Debug, Default)]
struct AgentAgg {
    today: Usage,
    all: Usage,
    models: ModelGroups,
}

type ModelGroups = BTreeMap<(String, Option<String>), ModelAgg>;

/// 合并时不保留供应商维度。拆分时缺失来源也有独立分组，不用 Agent 名称代替供应商。
pub(crate) fn group_provider(provider: Option<&str>, split: bool) -> Option<&str> {
    split.then_some(provider.unwrap_or("未知供应商"))
}

fn model_rows(groups: ModelGroups) -> Vec<ModelUsage> {
    let mut rows: Vec<_> = groups
        .into_iter()
        .map(|((model, provider), usage)| ModelUsage {
            model,
            provider,
            agents: usage.agents.into_iter().map(str::to_owned).collect(),
            cache_hit_rate: usage.today.cache_hit_rate(),
            hour: usage.hour,
            today: usage.today,
            all: usage.all,
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.today.total_tokens()));
    rows
}

#[derive(Debug, Default)]
struct ModelAgg {
    hour: Usage,
    agents: BTreeSet<&'static str>,
    today: Usage,
    all: Usage,
}

#[derive(Debug)]
struct SessionState {
    first_activity: i64,
    last_event_ms: i64,
    activity: Activity,
    provider: Option<String>,
    log_path: Option<PathBuf>,
    context: Option<ContextUsage>,
    pending: Option<sqlite::PendingGeneration>,
    latency_ms: Option<u64>,
    first_token_ms: Option<u64>,
    turn_ms: Option<u64>,
    agent: AgentKind,
    id: String,
    project: Option<String>,
    model: Option<String>,
    last_activity: i64,
    active_minutes: BTreeSet<i64>,
    today: Usage,
}

#[derive(Debug, Clone)]
struct RecentEvent {
    request_index: Option<usize>,
    telemetry: parsers::Telemetry,
    latency_ms: Option<u64>,
    error: bool,
    ts: i64,
    agent: AgentKind,
    model: String,
    session: String,
    usage: Usage,
}

impl RecentEvent {
    // 导入顺序可能与实际响应顺序不同。优先使用同秒内的毫秒级结束时间。
    fn stamp(&self) -> i64 {
        self.telemetry
            .request
            .end
            .filter(|ms| ms / 1000 == self.ts)
            .unwrap_or_else(|| self.ts.saturating_mul(1000))
    }
}

struct BackfillMsg {
    events: Vec<parsers::Event>,
    kind: AgentKind,
    path: PathBuf,
    state: files::FileState,
}

struct Backfill {
    rx: Receiver<BackfillMsg>,
}

/// 采样器：持有进程缓存、文件读取状态、会话与聚合状态。
pub struct Monitor {
    roots: Roots,
    system: System,
    processes: process::Processes,
    last_process_scan: Option<Instant>,
    process_scan: bool,
    files: HashMap<PathBuf, files::FileState>,
    hot_files: Vec<(AgentKind, PathBuf)>,
    // 同一秒内仅在会话、请求计时或回填进度变化时重建相应窗口的快照。
    last_ball: Option<(i64, u64, u64)>,
    last_desktop: Option<(i64, u64, u64, usize)>,
    changes: u64,
    last_scan: Option<Instant>,
    last_tail: Option<Instant>,
    #[cfg(windows)]
    owners: windows::LogOwners,
    #[cfg(windows)]
    database_changes: windows::DirectoryChanges,
    #[cfg(windows)]
    last_databases: Option<Instant>,
    #[cfg(windows)]
    directory_changes: windows::DirectoryChanges,
    #[cfg(windows)]
    last_inventory: Option<Instant>,
    desktop_links: HashMap<String, String>,
    pending_backfill: HashSet<PathBuf>,
    backfill: Option<Backfill>,
    first_scan: bool,
    backfill_total: usize,
    backfill_done: usize,
    backfill_finished: bool,
    sessions: HashMap<(AgentKind, String), SessionState>,
    agents: HashMap<AgentKind, AgentAgg>,
    global_seen: HashMap<AgentKind, HashSet<u64>>,
    minimax_last_id: i64,
    antigravity_states: HashMap<PathBuf, sqlite::AntigravityState>,
    pi_desktop_fingerprint: Option<sqlite::DbFingerprint>,
    minimax_fingerprint: Option<sqlite::DbFingerprint>,
    sqlite_warnings: Vec<String>,
    recent: VecDeque<RecentEvent>,
    requests: requests::History,
    code_summaries: Vec<parsers::Event>,
    cli_sessions: HashSet<String>,
    today_start: i64,
}

impl Default for Monitor {
    fn default() -> Self {
        Self {
            roots: Roots::defaults(),
            system: System::new(),
            processes: HashMap::new(),
            last_process_scan: None,
            process_scan: true,
            files: HashMap::new(),
            hot_files: Vec::new(),
            last_ball: None,
            last_desktop: None,
            changes: 0,
            last_scan: None,
            last_tail: None,
            #[cfg(windows)]
            owners: windows::LogOwners::default(),
            #[cfg(windows)]
            database_changes: windows::DirectoryChanges::default(),
            #[cfg(windows)]
            last_databases: None,
            #[cfg(windows)]
            directory_changes: windows::DirectoryChanges::default(),
            #[cfg(windows)]
            last_inventory: None,
            desktop_links: HashMap::new(),
            pending_backfill: HashSet::new(),
            backfill: None,
            first_scan: false,
            backfill_total: 0,
            backfill_done: 0,
            backfill_finished: false,
            sessions: HashMap::new(),
            agents: HashMap::new(),
            global_seen: HashMap::new(),
            minimax_last_id: 0,
            antigravity_states: HashMap::new(),
            pi_desktop_fingerprint: None,
            minimax_fingerprint: None,
            sqlite_warnings: Vec::new(),
            recent: VecDeque::new(),
            requests: requests::History::default(),
            code_summaries: Vec::new(),
            cli_sessions: HashSet::new(),
            today_start: 0,
        }
    }
}

impl Monitor {
    pub fn new() -> Self {
        Self::default()
    }

    /// 指定会话根目录（测试用）。
    pub fn with_roots(roots: Roots) -> Self {
        Self {
            roots,
            ..Self::default()
        }
    }

    /// 为一次性命令预采样，最短间隔过后才计算 CPU 差值。
    pub fn prime_cpu(&mut self) {
        self.scan_processes();
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
        self.last_process_scan = None;
    }

    /// 采集一次快照（以当前时间为准）。
    pub fn snapshot(&mut self) -> Result<Snapshot> {
        self.snapshot_grouped(false)
    }

    /// 按展示偏好汇总已计价的本地用量，不重扫历史或改写已有记录。
    pub(crate) fn snapshot_grouped(&mut self, split_providers: bool) -> Result<Snapshot> {
        self.poll_live()?;
        self.scan_processes();
        Ok(self.build(now_secs(), split_providers))
    }

    /// 桌面按可见页面构建快照。请求明细由分页接口单独提供。
    pub(crate) fn desktop_snapshot(
        &mut self,
        split: bool,
        view: &str,
        incremental: bool,
    ) -> Result<Option<Snapshot>> {
        self.poll_live()?;
        let now = now_secs();
        let stamp = (
            now,
            self.changes,
            self.requests.revision,
            self.backfill_done,
        );
        if incremental && self.last_desktop == Some(stamp) {
            return Ok(None);
        }
        self.scan_processes();
        #[cfg(windows)]
        if matches!(view, "agents" | "live") {
            self.owners.refresh(
                self.sessions
                    .values()
                    .filter(|s| {
                        self.requests.includes(s.agent.id())
                            && self.processes.contains_key(&s.agent)
                            && (s.last_activity > now - ACTIVE_SECS
                                || (s.last_activity > now - HOUR_SECS
                                    && matches!(
                                        s.activity,
                                        Activity::Waiting | Activity::Working | Activity::Tool
                                    )))
                    })
                    .filter_map(|s| s.log_path.as_ref()),
            );
        }
        self.last_desktop = Some(stamp);
        Ok(Some(self.build_view(now, split, view)))
    }

    /// 在同一份已去重的历史上筛选并定位一页请求。
    pub(crate) fn request_page(
        &mut self,
        query: RequestQuery,
        page: usize,
        anchor: Option<usize>,
    ) -> RequestPage {
        self.requests.query(query, page, anchor)
    }

    // 两个窗口共享一次目录发现，间隔内只检查近期日志的尾部。悬浮球无需重建整份看板。
    fn poll_live(&mut self) -> Result<()> {
        let now = now_secs();
        if self
            .last_scan
            .is_none_or(|at| at.elapsed() >= Duration::from_millis(640))
            || now < self.today_start
            || local_day_start(now) != self.today_start
        {
            return self.poll_all(now);
        }
        if self
            .last_tail
            .is_some_and(|t| t.elapsed() < Duration::from_millis(40))
        {
            return Ok(());
        }
        self.last_tail = Some(Instant::now());
        self.read_hot_files(now);
        if !self.backfill_finished {
            self.drain_backfill(now);
        }
        self.poll_sqlite(now, true);
        // Code 汇总留到下一次目录发现后再合并，避免先到的账本与新文件里的明细重复。
        Ok(())
    }

    fn read_hot_files(&mut self, now: i64) {
        let mut files = std::mem::take(&mut self.hot_files);
        files.retain(|(kind, path)| self.read_file(*kind, path, now));
        self.hot_files = files;
    }

    /// 以指定时间采集一次快照（测试用，避免依赖真实时钟）。
    pub fn snapshot_at(&mut self, now: i64) -> Result<Snapshot> {
        self.poll_all(now)?;
        self.scan_processes();
        Ok(self.build(now, false))
    }

    fn poll_all(&mut self, now: i64) -> Result<()> {
        if now <= 0 {
            return Err("时钟异常：无法取得当前时间".to_string());
        }
        self.ensure_today(now);
        self.ensure_backfill(now);
        self.discover_and_read(now);
        self.drain_backfill(now);
        self.fill_code_history(now);
        self.poll_sqlite(now, false);
        self.prune(now);
        self.last_scan = Some(Instant::now());
        Ok(())
    }

    /// 按导入顺序读取一批历史明细，结束位置取自同一快照的 history_count。
    pub fn history(&self, start: usize, end: usize) -> Vec<Request> {
        self.requests.batch(start, end)
    }

    /// 仅改变展示与统计范围，始终采集所有来源，返回筛选条件是否变化。
    pub(crate) fn select_agents(&mut self, ids: Option<Vec<String>>) -> Result<bool> {
        if let Some(ids) = &ids {
            if ids.is_empty()
                || ids.iter().any(|id| {
                    !AgentKind::ALL
                        .iter()
                        .any(|kind| kind.has_usage_parser() && kind.id() == id)
                })
            {
                return Err("请至少选中一个支持用量统计的 Agent".into());
            }
        }
        Ok(self
            .requests
            .select(ids.map(|ids| ids.into_iter().collect())))
    }

    /// 按引用聚合，避免复制全量请求明细。
    pub(crate) fn records(&self) -> impl Iterator<Item = &Request> {
        self.requests.records()
    }

    /// 自选时段只扫描已去重的请求，按模型返回小计，不将整份明细传给窗口。
    pub(crate) fn models_in_window(
        &self,
        (since, until): (i64, i64),
        agent: &str,
        split: bool,
        history_count: usize,
    ) -> Vec<ModelUsage> {
        let mut groups = HashMap::new();
        let sources: HashMap<_, _> = AgentKind::ALL
            .iter()
            .map(|kind| (kind.id(), kind.id()))
            .collect();
        // 与热力图按同一份快照截断，查询期间追加的记录在下一次刷新时一起展示。
        for row in self.records().take(history_count) {
            if row.usage.messages == 0
                || !(since..until).contains(&row.recorded_at)
                || (!agent.is_empty() && row.agent != agent)
            {
                continue;
            }
            let key = (&row.model, group_provider(row.provider.as_deref(), split));
            let group = groups.entry(key).or_insert_with(ModelAgg::default);
            group.all.add(&row.usage);
            if let Some(&source) = sources.get(row.agent.as_str()) {
                group.agents.insert(source);
            }
        }
        model_rows(
            groups
                .into_iter()
                .map(|((model, source), usage)| ((model.clone(), source.map(str::to_owned)), usage))
                .collect(),
        )
    }

    // 等所有 CLI 明细入库后再检查桌面端汇总。会话索引可能随旧会话一起被清理。
    fn fill_code_history(&mut self, now: i64) {
        if !self.backfill_finished || self.code_summaries.is_empty() {
            return;
        }
        if self
            .code_summaries
            .iter()
            .any(|event| !self.desktop_links.contains_key(&event.session_id))
        {
            self.desktop_links
                .extend(files::claude_session_links(&self.roots));
        }
        let summaries = std::mem::take(&mut self.code_summaries);
        for event in summaries {
            let id = event.session_id.as_str();
            let cli = self
                .desktop_links
                .get(id)
                .map(String::as_str)
                .unwrap_or_else(|| id.strip_prefix("local_").unwrap_or(id));
            if self.cli_sessions.contains(cli) || self.cli_sessions.contains(id) {
                continue;
            }
            self.record_event(event, now);
        }
    }

    fn ensure_today(&mut self, now: i64) {
        let start = local_day_start(now);
        if self.today_start == start {
            return;
        }
        self.today_start = start;
        for agg in self.agents.values_mut() {
            agg.today = Usage::default();
            for model in agg.models.values_mut() {
                model.today = Usage::default();
            }
        }
        for session in self.sessions.values_mut() {
            session.today = Usage::default();
        }
        // 跨过本地零点时，最近一小时里仍属于“今天”的事件重新计入今日。
        let recent: Vec<RecentEvent> = self
            .recent
            .iter()
            .filter(|event| event.ts >= start)
            .cloned()
            .collect();
        for event in recent {
            if event.usage.messages == 0 {
                continue;
            }
            let agent = self.agents.entry(event.agent).or_default();
            agent.today.add(&event.usage);
            if let Some(model) = agent
                .models
                .get_mut(&(event.model, event.telemetry.provider))
            {
                model.today.add(&event.usage);
            }
            if let Some(session) = self.sessions.get_mut(&(event.agent, event.session.clone())) {
                session.today.add(&event.usage);
            }
        }
    }

    fn scan_processes(&mut self) {
        if !self.process_scan {
            return;
        }
        let due = self
            .last_process_scan
            .map(|at| at.elapsed() >= PROCESS_SCAN_EVERY)
            .unwrap_or(true);
        if !due {
            return;
        }
        self.processes = process::sample(&mut self.system, &self.processes);
        self.last_process_scan = Some(Instant::now());
    }

    fn ensure_backfill(&mut self, now: i64) {
        if self.first_scan {
            return;
        }
        self.first_scan = true;
        self.desktop_links = files::claude_session_links(&self.roots);
        let mut old: Vec<(AgentKind, PathBuf, i64)> = Vec::new();
        for (kind, root) in self.roots.entries.clone() {
            for path in files::discover(kind, &root) {
                if kind == AgentKind::Antigravity
                    && files::has_antigravity_db(&self.roots, &files::session_fallback(kind, &path))
                {
                    continue;
                }
                let mtime = files::mtime_secs(&path).unwrap_or(now);
                if mtime < self.today_start - HOUR_SECS {
                    old.push((kind, path, mtime));
                }
            }
        }
        if old.is_empty() {
            self.backfill_finished = true;
            return;
        }
        old.sort_by_key(|row| std::cmp::Reverse(row.2));
        self.backfill_total = old.len();
        for (_, path, _) in &old {
            self.pending_backfill.insert(path.clone());
        }
        let (tx, rx) = mpsc::channel::<BackfillMsg>();
        std::thread::spawn(move || {
            for (kind, path, _) in old {
                let mut state = files::FileState::default();
                let events = files::read_events(kind, &path, &mut state, now);
                if tx
                    .send(BackfillMsg {
                        path,
                        kind,
                        state,
                        events,
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        self.backfill = Some(Backfill { rx });
    }

    fn discover_and_read(&mut self, now: i64) {
        let roots = self.roots.entries.clone();
        // Windows 只枚举有变动的目录，活跃日志仍逐次读取尾部。定期全量核对以覆盖通知丢失。
        #[cfg(windows)]
        let roots = {
            let full = self
                .last_inventory
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(30));
            if full {
                self.last_inventory = Some(Instant::now());
            }
            let mut roots = roots;
            roots.retain(|(_, root)| self.directory_changes.changed(root) || full);
            roots
        };
        let full = roots.len() == self.roots.entries.len();
        if full {
            self.hot_files.clear();
        } else {
            self.hot_files
                .retain(|(_, path)| !roots.iter().any(|(_, root)| path.starts_with(root)));
            self.read_hot_files(now);
        }
        let mut seen = HashSet::new();
        for (kind, root) in roots {
            for path in files::discover(kind, &root) {
                if kind == AgentKind::Antigravity
                    && files::has_antigravity_db(&self.roots, &files::session_fallback(kind, &path))
                {
                    continue;
                }
                if full {
                    seen.insert(path.clone());
                }
                if self.pending_backfill.contains(&path) {
                    continue;
                }
                if self.read_file(kind, &path, now) {
                    self.hot_files.push((kind, path));
                }
            }
        }
        if full {
            self.files
                .retain(|path, _| seen.contains(path) || self.pending_backfill.contains(path));
        }
    }

    // 返回是否需要在两次目录扫描之间继续跟踪此文件。
    fn read_file(&mut self, kind: AgentKind, path: &Path, now: i64) -> bool {
        let state = self.files.entry(path.to_owned()).or_default();
        let before = (state.offset, state.size, state.mtime);
        let events = files::read_events(kind, path, state, now);
        if let Some(ts) = events.iter().map(|event| event.ts).max() {
            state.last_event = state.last_event.max(ts.min(now));
        }
        let hot = state.mtime.max(state.last_event) >= now - 900;
        if before != (state.offset, state.size, state.mtime) || !events.is_empty() {
            self.changes = self.changes.wrapping_add(1);
            self.apply_file(kind, path, events, now);
        }
        hot
    }

    // 同一份项目日志的活动、请求和后续分块必须归于同一个来源。
    fn apply_file(&mut self, kind: AgentKind, path: &Path, events: Vec<parsers::Event>, now: i64) {
        let Some(state) = self.files.get_mut(path) else {
            return;
        };
        let id = state
            .parse
            .session_id
            .clone()
            .unwrap_or_else(|| files::session_fallback(kind, path));
        let agent = if kind == AgentKind::ClaudeCode {
            *state.parse.claude_source.get_or_insert_with(|| {
                if self.desktop_links.values().any(|cli| cli == &id) {
                    AgentKind::ClaudeDesktop
                } else {
                    AgentKind::ClaudeCode
                }
            })
        } else {
            kind
        };
        let project = state.parse.project.clone();
        let mtime = state.mtime;
        let last_event = state.last_event;
        let updates = std::mem::take(&mut state.parse.claude_updates);
        for mut event in events {
            event.agent = agent;
            self.apply_event(event, now);
        }
        for (key, end) in updates {
            self.requests.extend_claude(agent, key, end);
        }
        if kind == AgentKind::ClaudeDesktop {
            // 共享账本没有可用于单个会话的修改时间。
            return;
        }
        let session = if matches!(kind, AgentKind::ClaudeCode | AgentKind::Codex) {
            // 标题编辑、归档复制和上下文同步也会改变修改时间，不能用它们来续期活跃状态。
            self.sessions.get_mut(&(agent, id))
        } else {
            self.touch_session(agent, &id, project.as_deref(), mtime, now)
        };
        if let Some(session) = session {
            // 归档副本不能抢走活跃日志的上下文和进程关联。
            if session.log_path.is_none()
                || (last_event >= session.last_activity
                    && path.extension().is_none_or(|ext| ext != "zst"))
            {
                session.log_path = Some(path.to_owned());
            }
        }
    }

    fn drain_backfill(&mut self, now: i64) {
        let Some(backfill) = self.backfill.take() else {
            return;
        };
        let started = Instant::now();
        // 发送端只属于回填线程。队列排空且线程释放发送端后，才合并桌面端汇总。
        loop {
            match backfill.rx.try_recv() {
                Ok(BackfillMsg {
                    path,
                    kind,
                    state,
                    events,
                }) => {
                    self.pending_backfill.remove(&path);
                    self.backfill_done += 1;
                    let mut state = state;
                    state.last_event = events.iter().map(|e| e.ts).max().unwrap_or(0).min(now);
                    self.files.insert(path.clone(), state);
                    self.apply_file(kind, &path, events, now);
                    // 补录期间有可能继续追加，立即补读已跳过的增量。
                    if self.read_file(kind, &path, now) {
                        self.hot_files.push((kind, path));
                    }
                    // 只在文件边界让出锁，避免连续合并数万行使悬浮球停顿。
                    if started.elapsed() >= Duration::from_millis(16) {
                        self.backfill = Some(backfill);
                        return;
                    }
                }
                Err(TryRecvError::Empty) => {
                    self.backfill = Some(backfill);
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    self.backfill_finished = true;
                    return;
                }
            }
        }
    }

    fn touch_session(
        &mut self,
        agent: AgentKind,
        session_id: &str,
        project: Option<&str>,
        mtime: i64,
        now: i64,
    ) -> Option<&mut SessionState> {
        if mtime < self.today_start && mtime < now - SESSION_KEEP_SECS {
            return None;
        }
        let key = (agent, session_id.to_string());
        let session = self.sessions.entry(key).or_insert_with(|| SessionState {
            agent,
            id: session_id.to_string(),
            project: project.map(str::to_string),
            model: None,
            last_activity: mtime,
            first_activity: mtime,
            last_event_ms: 0,
            activity: Activity::Active,
            provider: None,
            log_path: None,
            context: None,
            pending: None,
            latency_ms: None,
            first_token_ms: None,
            turn_ms: None,
            active_minutes: BTreeSet::new(),
            today: Usage::default(),
        });
        if session.project.is_none() {
            session.project = project.map(str::to_string);
        }
        if mtime > session.last_activity {
            session.last_activity = mtime;
        }
        if mtime >= now - HOUR_SECS {
            session.active_minutes.insert(minute_key(mtime));
        }
        session.first_activity = session.first_activity.min(mtime);
        Some(session)
    }

    fn apply_event(&mut self, event: parsers::Event, now: i64) {
        if event.telemetry.code_summary {
            self.code_summaries.push(event);
            return;
        }
        if matches!(
            event.agent,
            AgentKind::ClaudeCode | AgentKind::ClaudeDesktop
        ) && !event.telemetry.turn_summary
            && event.usage.messages > 0
        {
            self.cli_sessions.insert(event.session_id.clone());
        }
        self.record_event(event, now);
    }

    fn record_event(&mut self, mut event: parsers::Event, now: i64) {
        if let Some(key) = event.key {
            if !self.global_seen.entry(event.agent).or_default().insert(key) {
                return;
            }
        }
        event.prepare_usage();
        if event.telemetry.price_issue.is_some() {
            let alias = (event.agent == AgentKind::ClaudeDesktop && event.telemetry.turn_summary)
                .then(|| self.requests.observed_model(&event.model))
                .flatten();
            // 历史汇总最后导入，可从已完成的同源响应中选用量最大的有价型号。
            let common = if event.telemetry.code_summary && alias.is_none() {
                self.agents.get(&event.agent).and_then(|agent| {
                    agent
                        .models
                        .iter()
                        .filter(|((model, _), _)| {
                            pricing::quote(
                                model,
                                &Usage::default(),
                                event.ts,
                                pricing::Service::Standard,
                                false,
                            )
                            .is_ok()
                        })
                        .max_by_key(|(_, group)| group.all.total_tokens())
                        .map(|((model, _), _)| model.as_str())
                })
            } else {
                None
            };
            let (rate, model) = pricing::reference_rate(&event, alias, common);
            event.usage.cost = Some(rate.cost(&event.usage, event.telemetry.long_write));
            event.telemetry.rate = Some(rate);
            event.telemetry.reference_model = Some(model);
        }
        self.changes = self.changes.wrapping_add(1);
        let request_index = self.requests.record(&event);
        let ts = event.ts;
        let agent = event.agent;
        let has_usage = event.usage.messages > 0;

        if has_usage {
            let agg = self.agents.entry(agent).or_default();
            let model = agg
                .models
                .entry((event.model.clone(), event.telemetry.provider.clone()))
                .or_default();
            agg.all.add(&event.usage);
            model.all.add(&event.usage);
            if ts >= self.today_start {
                agg.today.add(&event.usage);
                model.today.add(&event.usage);
            }
        }
        let today = ts >= self.today_start;
        if let Some(session) =
            self.touch_session(agent, &event.session_id, event.project.as_deref(), ts, now)
        {
            if today {
                session.today.add(&event.usage);
            }
            // 文件回填、SQLite 和增量事件可能乱序，旧事件只计入统计。
            let event_ms = event
                .telemetry
                .request
                .end
                .filter(|ms| ms / 1000 == ts)
                .unwrap_or_else(|| ts.saturating_mul(1000));
            if event_ms >= session.last_event_ms {
                if agent == AgentKind::Antigravity && has_usage {
                    session.context = event.telemetry.context;
                    session.pending = None;
                }
                session.last_event_ms = session.last_event_ms.max(event_ms);
                // Codex 先记录工具调用，再写本轮计费。计费记录不能结束正在进行的工具或审批。
                let billing_only = agent == AgentKind::Codex
                    && has_usage
                    && matches!(
                        session.activity,
                        Activity::Tool | Activity::Waiting | Activity::Working
                    );
                if !billing_only {
                    session.activity = event.telemetry.activity;
                }
                if !event.model.is_empty() {
                    if session.model.as_ref() != Some(&event.model)
                        || session.provider != event.telemetry.provider
                    {
                        session.latency_ms = None;
                        session.first_token_ms = None;
                        session.turn_ms = None;
                    }
                    session.model = Some(event.model.clone());
                    session.provider = event.telemetry.provider.clone();
                }
                session.latency_ms = event.latency_ms.or(session.latency_ms);
                session.first_token_ms = event.telemetry.first_token_ms.or(session.first_token_ms);
                session.turn_ms = event.telemetry.turn_ms.or(session.turn_ms);
            }
        }
        if ts >= now - HOUR_SECS {
            self.recent.push_back(RecentEvent {
                request_index,
                ts,
                agent,
                model: event.model,
                session: event.session_id,
                usage: event.usage,
                error: event.error,
                latency_ms: event.latency_ms,
                telemetry: event.telemetry,
            });
        }
    }

    /// 会话用量与本地客户端日志分开读取，后者只给已有请求补字段。
    fn poll_sqlite(&mut self, now: i64, hot: bool) {
        // 目录通知用于发现新增或恢复的会话，活跃中的数据库另走热路径。
        #[cfg(windows)]
        let scan_all = {
            let due = !hot
                && self
                    .last_databases
                    .is_none_or(|t| t.elapsed() >= Duration::from_millis(1800));
            if due {
                self.last_databases = Some(Instant::now());
            }
            due
        };
        if hot {
            // 目录发现之间只跟进活跃的反重力会话，避免反复遍历所有历史数据库。
            let databases: Vec<_> = self
                .antigravity_states
                .iter()
                .filter(|(_, state)| state.last_active >= now - 900)
                .map(|(path, _)| path.clone())
                .collect();
            for path in databases {
                self.poll_antigravity_file(&path, now);
            }
        }
        for (kind, path) in self.roots.sqlite.clone() {
            if hot && matches!(kind, AgentKind::Codex | AgentKind::Antigravity) {
                continue;
            }
            if kind == AgentKind::Antigravity {
                #[cfg(windows)]
                if !self.database_changes.changed(&path) && !scan_all {
                    continue;
                }
                self.poll_antigravity_dir(&path, now);
                continue;
            }
            if !path.exists() {
                continue;
            }
            let result = match kind {
                AgentKind::Codex => {
                    if let Err(error) = self.requests.enrich_codex(&path, now) {
                        self.add_sqlite_warning(error);
                    }
                    continue;
                }
                AgentKind::MiniMax | AgentKind::PiDesktop => {
                    let previous = if kind == AgentKind::MiniMax {
                        &mut self.minimax_fingerprint
                    } else {
                        &mut self.pi_desktop_fingerprint
                    };
                    let stamp = sqlite::fingerprint(&path);
                    if previous.as_ref() == Some(&stamp) {
                        continue;
                    }
                    let result = if kind == AgentKind::MiniMax {
                        sqlite::minimax(&path, &mut self.minimax_last_id, now)
                    } else {
                        sqlite::pi_desktop(&path, now)
                    };
                    if result.is_ok() {
                        *previous = Some(stamp);
                    }
                    result
                }
                _ => continue,
            };
            match result {
                Ok((events, touches)) => {
                    for event in events {
                        self.apply_event(event, now);
                    }
                    for touch in touches {
                        self.touch_session(
                            kind,
                            &touch.session_id,
                            touch.project.as_deref(),
                            touch.ts,
                            now,
                        );
                    }
                }
                Err(error) => self.add_sqlite_warning(error),
            }
        }
    }

    /// 轮询 Antigravity 扩展 / CLI 的会话数据库目录（每个 `<uuid>.db` 是一个会话）。
    fn poll_antigravity_dir(&mut self, dir: &Path, now: i64) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| ext.eq_ignore_ascii_case("db"))
                    .unwrap_or(false)
            })
            .collect();
        files.sort();
        for path in files {
            self.poll_antigravity_file(&path, now);
        }
    }

    fn poll_antigravity_file(&mut self, path: &Path, now: i64) {
        let state = self.antigravity_states.entry(path.to_owned()).or_default();
        let (events, touches) = match sqlite::antigravity_db(path, state, now) {
            Ok(batch) => batch,
            Err(error) => {
                self.add_sqlite_warning(error);
                return;
            }
        };
        let pending = state.pending;
        if !touches.is_empty() {
            self.changes = self.changes.wrapping_add(1);
        }
        for event in events {
            self.apply_event(event, now);
        }
        for touch in touches {
            let Some(session) = self.touch_session(
                AgentKind::Antigravity,
                &touch.session_id,
                touch.project.as_deref(),
                touch.ts,
                now,
            ) else {
                continue;
            };
            if let Some(generation) = pending {
                if let Some(model) = generation.model.map(pricing::model_id) {
                    if session.model.as_ref() != Some(&model) {
                        session.provider = None;
                        session.context = None;
                        session.model = Some(model);
                    }
                }
                session.activity = Activity::Working;
                session.last_event_ms = session.last_event_ms.max(generation.started_ms);
            } else if session.pending.is_some() {
                session.activity = Activity::Interrupted;
            }
            session.pending = pending;
        }
    }

    fn add_sqlite_warning(&mut self, message: String) {
        if self.sqlite_warnings.len() < 8 && !self.sqlite_warnings.contains(&message) {
            self.sqlite_warnings.push(message);
        }
    }

    fn prune(&mut self, now: i64) {
        let recent_cutoff = now - HOUR_SECS;
        self.recent.retain(|event| event.ts >= recent_cutoff);
        let minute_cutoff = minute_key(now) - TREND_MINUTES * 60;
        let session_cutoff = now - SESSION_KEEP_SECS;
        self.sessions.retain(|_, session| {
            session.last_activity >= session_cutoff || session.last_activity >= self.today_start
        });
        for session in self.sessions.values_mut() {
            session
                .active_minutes
                .retain(|minute| *minute >= minute_cutoff);
        }
    }

    fn session_pid(&self, session: &SessionState, check: bool) -> Option<u32> {
        #[cfg(windows)]
        if check {
            let processes = self.processes.get(&session.agent)?;
            let owners = self.owners.get(session.log_path.as_deref()?)?;
            let mut matches = processes.iter().filter(|row| owners.contains(&row.pid));
            let pid = matches.next()?.pid;
            return matches.next().is_none().then_some(pid);
        }
        #[cfg(not(windows))]
        let _ = (session, check);
        None
    }

    fn session_context(&self, session: &SessionState) -> Option<ContextUsage> {
        if session.context.is_some() {
            return session.context;
        }
        session
            .log_path
            .as_ref()
            .and_then(|path| self.files.get(path))
            .filter(|state| {
                state
                    .parse
                    .session_id
                    .as_deref()
                    .is_none_or(|id| id == session.id)
            })
            .and_then(|state| state.parse.context)
    }

    fn build(&self, now: i64, split_providers: bool) -> Snapshot {
        self.build_view(now, split_providers, "full")
    }

    fn build_view(&self, now: i64, split_providers: bool, view: &str) -> Snapshot {
        let full = view == "full";
        let need_history = full || view == "history";
        let need_samples = full || view == "agents";
        let need_live = full || view == "live";
        let need_sessions = need_live || need_samples;
        let hour_cutoff = now - HOUR_SECS;
        let active_cutoff = now - ACTIVE_SECS;
        let minute_now = minute_key(now);
        let mut trend: Vec<_> = (0..if need_live { TREND_MINUTES } else { 0 })
            .rev()
            .map(|offset| TrendBucket {
                minute: minute_now - offset * 60,
                ..Default::default()
            })
            .collect();
        let mut agent_trends: HashMap<AgentKind, Vec<TrendBucket>> = AgentKind::ALL
            .into_iter()
            .filter(|_| need_live)
            .map(|kind| (kind, trend.clone()))
            .collect();
        let first_minute = minute_now - (TREND_MINUTES - 1) * 60;
        let index = |ts| ((minute_key(ts) - first_minute) / 60) as usize;
        for session in self.sessions.values() {
            if let Some(series) = agent_trends.get_mut(&session.agent) {
                for &minute in session.active_minutes.range(first_minute..=minute_now) {
                    series[index(minute)].sessions += 1;
                }
            }
        }

        let mut hour_agent: HashMap<AgentKind, Usage> = HashMap::new();
        let mut hour_model: HashMap<(AgentKind, &str, Option<&str>), Usage> = HashMap::new();
        let mut session_usage: HashMap<(AgentKind, &str), Usage> = HashMap::new();
        let mut latest: HashMap<(AgentKind, &str), (i64, &Request)> = HashMap::new();
        let mut performance = if need_live {
            performance::summarize(&self.recent, &self.requests, now, split_providers)
        } else {
            Vec::new()
        };
        let mut minute_usage: HashMap<AgentKind, Usage> = HashMap::new();
        let mut streams = HashMap::new();
        let mut samples: HashMap<AgentKind, BTreeMap<(i64, usize), UsageSample>> = HashMap::new();
        for event in &self.recent {
            if event.ts > now || event.usage.messages == 0 {
                continue;
            }
            let session = (event.agent, event.session.as_str());
            if let Some(row) = need_sessions
                .then(|| self.requests.for_event(event))
                .flatten()
            {
                if latest
                    .get(&session)
                    .is_none_or(|(ts, prior)| (event.stamp(), row.index) > (*ts, prior.index))
                {
                    latest.insert(session, (event.stamp(), row));
                }
            }
            if need_samples && event.ts > hour_cutoff {
                // 同秒并发响应必须先按会话区分，之后才能在界面任意切换单会话和合计。
                let next = streams.len();
                let stream = *streams.entry(session).or_insert(next);
                let point = samples
                    .entry(event.agent)
                    .or_default()
                    .entry((event.ts, stream))
                    .or_default();
                point.stream = stream;
                point.ts = event.ts;
                point.output += event.usage.output;
                point.input_total +=
                    event.usage.input + event.usage.cache_read + event.usage.cache_write;
                point.cache_read += event.usage.cache_read;
            }
            if event.ts > hour_cutoff {
                if let Some(bucket) = agent_trends
                    .get_mut(&event.agent)
                    .and_then(|series| series.get_mut(index(event.ts)))
                {
                    bucket.output_tokens += event.usage.output;
                }
                hour_agent.entry(event.agent).or_default().add(&event.usage);
                if need_history {
                    hour_model
                        .entry((
                            event.agent,
                            &event.model,
                            event.telemetry.provider.as_deref(),
                        ))
                        .or_default()
                        .add(&event.usage);
                }
            }
            if event.ts > active_cutoff {
                minute_usage
                    .entry(event.agent)
                    .or_default()
                    .add(&event.usage);
                session_usage.entry(session).or_default().add(&event.usage);
            }
        }

        let active: Vec<&SessionState> = self
            .sessions
            .values()
            .filter(|session| session.last_activity > active_cutoff)
            .collect();
        let mut active_by_agent: HashMap<AgentKind, usize> = HashMap::new();
        for session in &active {
            *active_by_agent.entry(session.agent).or_insert(0) += 1;
        }
        let mut last_by_agent: HashMap<AgentKind, i64> = HashMap::new();
        for session in self.sessions.values() {
            let entry = last_by_agent
                .entry(session.agent)
                .or_insert(session.last_activity);
            if session.last_activity > *entry {
                *entry = session.last_activity;
            }
        }

        let mut combined = ModelGroups::new();
        let mut agents = Vec::new();
        let mut totals = Totals::default();
        let mut output_60_total = 0u64;
        for kind in AgentKind::ALL {
            let visible = self.requests.includes(kind.id());
            let raw_processes = self
                .processes
                .get(&kind)
                .map(Vec::as_slice)
                .unwrap_or_default();
            let processes = raw_processes.len();
            let process_details = if need_sessions {
                raw_processes.to_vec()
            } else {
                Vec::new()
            };
            let sessions = active_by_agent.get(&kind).copied().unwrap_or(0);
            let running = processes > 0 || sessions > 0;
            let last_activity = last_by_agent.get(&kind).copied();
            let minute = minute_usage.remove(&kind).unwrap_or_default();
            let throughput = minute.output as f64 / ACTIVE_SECS as f64;
            let agg = self.agents.get(&kind);
            let today = agg.map(|a| a.today.clone()).unwrap_or_default();
            let all = agg.map(|a| a.all.clone()).unwrap_or_default();
            let hour = hour_agent.get(&kind).cloned().unwrap_or_default();

            let mut alerts = Vec::new();
            if need_sessions
                && kind.has_usage_parser()
                && processes > 0
                && process_details
                    .iter()
                    .all(|p| p.started_at > 0 && now - p.started_at as i64 > ALERT_WINDOW_SECS)
                && last_activity.is_none_or(|at| now - at > ALERT_WINDOW_SECS)
            {
                alerts.push(performance::AgentAlert::NoActivity);
            }
            alerts.extend(performance::alerts(&performance, kind));
            let mut groups = ModelGroups::new();
            if let Some(agg) = agg.filter(|_| need_history || need_live) {
                for ((name, source), usage) in &agg.models {
                    let provider = group_provider(source.as_deref(), split_providers);
                    let key = (name.clone(), provider.map(str::to_owned));
                    let hour = hour_model.get(&(kind, name.as_str(), source.as_deref()));
                    let add = |target: &mut ModelAgg| {
                        target.agents.insert(kind.id());
                        if let Some(hour) = hour {
                            target.hour.add(hour);
                        }
                        target.today.add(&usage.today);
                        target.all.add(&usage.all);
                    };
                    if visible && need_history {
                        add(combined.entry(key.clone()).or_default());
                    }
                    add(groups.entry(key).or_default());
                }
            }
            let mut models = model_rows(groups);
            if !need_history {
                models.truncate(4);
            }

            if visible {
                totals.running_agents += usize::from(running);
                totals.processes += processes;
                totals.sessions += sessions;
                totals.today.add(&today);
                totals.hour.add(&hour);
                totals.all.add(&all);
                output_60_total += minute.output;
            }
            let mut series = agent_trends.remove(&kind).unwrap_or_default();
            for (bucket, total) in series.iter_mut().zip(&mut trend) {
                bucket.throughput = bucket.output_tokens as f64 / 60.0;
                if visible {
                    total.output_tokens += bucket.output_tokens;
                    total.sessions += bucket.sessions;
                    total.throughput = total.output_tokens as f64 / 60.0;
                }
            }
            agents.push(AgentSnapshot {
                minute,
                samples: samples
                    .remove(&kind)
                    .unwrap_or_default()
                    .into_values()
                    .collect(),
                trend: if need_live { series } else { Vec::new() },
                id: kind.id().to_string(),
                name: kind.name().to_string(),
                parser: kind.has_usage_parser(),
                running,
                processes,
                process_details,
                sessions,
                throughput,
                last_activity,
                today,
                hour,
                all,
                models,
                alerts,
            });
        }
        performance.retain(|row| self.requests.includes(&row.agent));
        totals.throughput = output_60_total as f64 / ACTIVE_SECS as f64;
        totals.cache_hit_rate = totals.today.cache_hit_rate();

        let models = model_rows(combined);

        let mut sessions: Vec<_> = self
            .sessions
            .values()
            .filter(|s| {
                s.last_activity
                    > if need_sessions {
                        hour_cutoff
                    } else {
                        active_cutoff
                    }
                    && self.requests.includes(s.agent.id())
            })
            .collect();
        sessions.sort_by(|a, b| {
            b.last_activity
                .cmp(&a.last_activity)
                .then_with(|| b.last_event_ms.cmp(&a.last_event_ms))
                .then_with(|| a.id.cmp(&b.id))
                .then_with(|| a.agent.id().cmp(b.agent.id()))
        });
        let mut active_sessions = Vec::new();
        let mut inactive_sessions = Vec::new();
        for session in sessions {
            let active = session.last_activity > active_cutoff;
            let activity = match session.activity {
                Activity::Working | Activity::Tool
                    if now - session.last_event_ms / 1000 >= 120
                        && !(active && session.pending.is_some()) =>
                {
                    Activity::Quiet
                }
                Activity::Active if !active => Activity::Idle,
                other => other,
            };
            let pid = self.session_pid(
                session,
                need_sessions
                    && (active
                        || matches!(
                            activity,
                            Activity::Waiting
                                | Activity::Quiet
                                | Activity::Tool
                                | Activity::Working
                        )),
            );
            let key = (session.agent, session.id.as_str());
            let minute = session_usage.remove(&key).unwrap_or_default();
            let context = self.session_context(session);
            let list = if active {
                &mut active_sessions
            } else {
                &mut inactive_sessions
            };
            list.push(SessionSnapshot {
                stream: streams.get(&key).copied(),
                response_ms: latest.get(&key).map(|(stamp, _)| *stamp),
                has_requests: self.requests.has_session(session.agent, &session.id),
                id: session.id.clone(),
                agent: session.agent.id().to_string(),
                model: session.model.clone(),
                project: session.project.clone(),
                last_activity: session.last_activity,
                today: session.today.clone(),
                activity,
                provider: session.provider.clone(),
                pid,
                first_activity: session.first_activity,
                throughput: minute.output as f64 / ACTIVE_SECS as f64,
                minute,
                last_request: latest.get(&key).map(|(_, request)| (*request).clone()),
                context,
                latency_ms: session.latency_ms,
                first_token_ms: session.first_token_ms,
                turn_ms: session.turn_ms,
            });
        }

        let mut warnings = Vec::new();
        let mut bad: Vec<(String, u64)> = self
            .files
            .iter()
            .filter(|(_, state)| state.parse.errors > 0)
            .map(|(path, state)| (files::file_stem(path), state.parse.errors))
            .collect();
        bad.sort_by_key(|row| std::cmp::Reverse(row.1));
        for (name, count) in bad.into_iter().take(6) {
            warnings.push(format!("{name}: {count} 行无法解析"));
        }
        warnings.extend(self.sqlite_warnings.iter().cloned());
        if self.files.is_empty() && self.backfill_total == 0 && self.agents.is_empty() {
            warnings.push("未找到会话日志目录".to_string());
        }

        Snapshot {
            now,
            totals,
            agents,
            models,
            active_sessions,
            inactive_sessions,
            performance,
            requests: if full {
                self.requests.latest()
            } else {
                Vec::new()
            },
            model_hints: if self.backfill_finished
                && (need_history || matches!(view, "requests" | "dashboard"))
            {
                self.requests.model_hints()
            } else {
                HashMap::new()
            },
            history_count: self.requests.len(),
            history_revision: self.requests.revision,
            daily: if need_history {
                self.requests.daily()
            } else {
                Vec::new()
            },
            trend: if need_live { trend } else { Vec::new() },
            warnings,
            backfill: BackfillInfo {
                done: self.backfill_finished && self.code_summaries.is_empty(),
                total: self.backfill_total,
                remaining: self.backfill_total.saturating_sub(self.backfill_done),
            },
        }
    }
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

fn minute_key(ts: i64) -> i64 {
    ts - ts.rem_euclid(60)
}

fn local_date(ts: i64) -> chrono::NaiveDate {
    chrono::DateTime::from_timestamp(ts, 0)
        .unwrap_or(chrono::DateTime::UNIX_EPOCH)
        .with_timezone(&chrono::Local)
        .date_naive()
}

/// 按该日期午夜的实际偏移取整，避免换季日与看板相差一小时。
fn local_day_start(now: i64) -> i64 {
    crate::commands::period::local_midnight(local_date(now)).timestamp()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tide-monitor-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn set_mtime(path: &std::path::Path, ts: i64) {
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(ts as u64))
            .unwrap();
    }

    fn write_jsonl(path: &std::path::Path, lines: &[String], mtime: i64) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut file = fs::File::create(path).unwrap();
        for line in lines {
            writeln!(file, "{line}").unwrap();
        }
        file.flush().unwrap();
        set_mtime(path, mtime);
    }

    fn iso(ts: i64) -> String {
        time::OffsetDateTime::from_unix_timestamp(ts)
            .unwrap()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap()
    }

    fn test_monitor(roots: Roots) -> Monitor {
        let mut monitor = Monitor::with_roots(roots);
        monitor.process_scan = false;
        monitor
    }

    fn roots(claude: &std::path::Path, codex: &std::path::Path, pi: &std::path::Path) -> Roots {
        let mut roots = Roots::default();
        roots.entries.clear();
        roots.push(AgentKind::ClaudeCode, claude);
        roots.push(AgentKind::Codex, codex);
        roots.push(AgentKind::Pi, pi);
        roots
    }

    #[test]
    fn aggregates_three_agents_with_dedupe_windows_and_cost() {
        let root = temp_root("agg");
        let claude_dir = root.join("claude");
        let codex_dir = root.join("codex");
        let pi_dir = root.join("pi");
        let now = 1_800_000_000i64;
        let day_start = local_day_start(now);
        let old_ts = day_start - 7200;

        let claude_line = |id: &str, ts: &str, output: u64| {
            format!(
                r#"{{"type":"assistant","sessionId":"s-claude","cwd":"C:\\sample-project","timestamp":"{ts}","message":{{"id":"{id}","model":"claude-sonnet-4-5","usage":{{"input_tokens":100,"output_tokens":{output},"cache_read_input_tokens":50,"cache_creation_input_tokens":10,"output_tokens_details":{{"thinking_tokens":5}}}}}}}}"#
            )
        };
        let recent_iso = iso(now - 30);
        let old_iso = iso(old_ts);
        write_jsonl(
            &claude_dir.join("project/s-claude.jsonl"),
            &[
                claude_line("m1", &recent_iso, 20),
                claude_line("m1", &recent_iso, 20), // 重复行，按 message.id 去重
                claude_line("m-old", &old_iso, 7),
                r#"{"type":"assistant","message":{"id":"syn","model":"<synthetic>","usage":{"input_tokens":1}}}"#.to_string(),
            ],
            now - 5,
        );

        write_jsonl(
            &codex_dir.join("2027/01/15/rollout-1.jsonl"),
            &[
                format!(
                    r#"{{"type":"session_meta","timestamp":"{}","payload":{{"id":"s-codex","cwd":"C:\\work\\codexproj"}}}}"#,
                    iso(now - 20)
                ),
                format!(
                    r#"{{"type":"token_usage_record","ordinal":1,"timestamp":"{}","payload":{{"model":"gpt-6.3-astra","response_id":"r1","session_id":"s-codex","usage":{{"input_tokens":1000,"cached_input_tokens":400,"cache_write_input_tokens":0,"output_tokens":100,"reasoning_output_tokens":30}},"turn_token_usage":{{"input_tokens":99999}},"thread_token_usage":{{"input_tokens":99999}}}}}}"#,
                    iso(now - 20)
                ),
            ],
            now - 5,
        );

        write_jsonl(
            &pi_dir.join("proj/2027-01-15_session.jsonl"),
            &[
                format!(
                    r#"{{"type":"session","id":"s-pi","cwd":"C:\\work\\piproject","timestamp":"{}"}}"#,
                    iso(now - 15)
                ),
                format!(
                    r#"{{"type":"message","id":"m-pi","timestamp":"{}","message":{{"role":"assistant","model":"stepfun-cn/deepseek-v4.1-flash","usage":{{"input":54,"output":44,"cacheRead":3456,"cacheWrite":0,"reasoning":23,"totalTokens":3554,"cost":0.0012}},"durationMs":8185,"stopReason":"toolUse","responseId":"rp1"}}}}"#,
                    iso(now - 10)
                ),
            ],
            now - 5,
        );

        let mut monitor = test_monitor(roots(&claude_dir, &codex_dir, &pi_dir));
        let snapshot = monitor.snapshot_at(now).unwrap();

        // 同一批本地事件经原生图表、项目分组和请求明细汇总，不能重复或丢掉缓存。
        let period = || {
            crate::commands::period::resolve_period_bounds_at(
                "day",
                0,
                chrono::DateTime::from_timestamp(now, 0).unwrap().into(),
            )
            .unwrap()
        };
        let chart = crate::usage::parser::aggregate_period(
            monitor.records(),
            "all",
            "day",
            period(),
            false,
            true,
        );
        assert_eq!(chart.total_tokens, snapshot.totals.today.total_tokens());
        assert_eq!(chart.cache_read_tokens, snapshot.totals.today.cache_read);
        assert_eq!(
            chart.cache_write_5m_tokens,
            snapshot.totals.today.cache_write
        );
        assert_eq!(chart.session_count, 3);
        assert_eq!(chart.project_stats.unwrap().len(), 3);
        assert!(chart.project_available);
        assert_eq!(chart.agent_chart_buckets.len(), chart.chart_buckets.len());
        for (agents, models) in chart.agent_chart_buckets.iter().zip(&chart.chart_buckets) {
            assert_eq!(agents.sort_key, models.sort_key);
            assert_eq!(agents.total, models.total);
            assert_eq!(
                agents.segments.iter().map(|r| r.tokens).sum::<u64>(),
                models.segments.iter().map(|r| r.tokens).sum::<u64>()
            );
        }
        let compact = crate::usage::parser::aggregate_period(
            monitor.records(),
            "all",
            "day",
            period(),
            false,
            false,
        );
        assert!(compact.project_available && compact.project_stats.is_none());
        assert_eq!(chart.total_tokens, compact.total_tokens);
        assert!(chart.has_earlier_data);
        let filtered = crate::usage::parser::aggregate_period(
            monitor.records(),
            "codex",
            "day",
            period(),
            false,
            true,
        );
        assert_eq!(filtered.total_tokens, 1100);
        assert_eq!(filtered.session_count, 1);
        assert!(filtered.agent_chart_buckets.is_empty());

        assert_eq!(snapshot.totals.running_agents, 3);
        assert_eq!(snapshot.totals.sessions, 3);
        assert!((snapshot.totals.throughput - (20.0 + 100.0 + 44.0) / 60.0).abs() < 1e-9);

        let claude = snapshot
            .agents
            .iter()
            .find(|a| a.id == "claude-code")
            .unwrap();
        assert!(claude.running);
        // 今日：只算 recent（100/20/50/10），旧事件只进 all。
        assert_eq!(claude.minute.total_tokens(), 180);
        assert_eq!(claude.samples.len(), 1);
        assert_eq!(claude.samples[0].input_total, 160);
        assert_eq!(claude.samples[0].cache_read, 50);
        assert_eq!(claude.today.input, 100);
        assert_eq!(claude.today.output, 20);
        assert_eq!(claude.today.cache_read, 50);
        assert_eq!(claude.today.cache_write, 10);
        assert_eq!(claude.today.reasoning, 5);
        assert_eq!(claude.today.messages, 1);
        assert_eq!(claude.all.output, 27);
        assert!((claude.today.cache_hit_rate().unwrap() - 50.0 / 160.0).abs() < 1e-9);
        assert!(claude.today.cost.is_some());

        let codex = snapshot.agents.iter().find(|a| a.id == "codex").unwrap();
        assert_eq!(codex.today.input, 600);
        assert_eq!(codex.today.cache_read, 400);
        assert_eq!(codex.today.output, 100);
        assert_eq!(codex.today.reasoning, 30);
        assert!((codex.today.cost.unwrap() - 0.00896).abs() < 1e-9);

        let pi = snapshot.agents.iter().find(|a| a.id == "pi").unwrap();
        assert_eq!(pi.today.input, 54);
        assert_eq!(pi.today.cache_read, 3456);
        assert_eq!(pi.today.reasoning, 23);
        // 渠道写入的估价不参与官方计费。该记录为周五 UTC 07:59，按高峰价。
        let official = (54.0 * 0.30 + 44.0 * 1.20 + 3456.0 * 0.006) / 1_000_000.0;
        assert!((pi.today.cost.unwrap() - official).abs() < 1e-12);

        // 模型聚合
        let claude_model = snapshot
            .models
            .iter()
            .find(|m| m.model == "claude-sonnet-4-5")
            .unwrap();
        assert_eq!(claude_model.today.messages, 1);
        assert_eq!(claude_model.all.messages, 2);
        assert_eq!(claude_model.agents, vec!["claude-code"]);

        // 活跃会话
        assert_eq!(snapshot.active_sessions.len(), 3);
        let session = snapshot
            .active_sessions
            .iter()
            .find(|s| s.id == "s-claude")
            .unwrap();
        assert_eq!(session.project.as_deref(), Some("sample-project"));
        assert_eq!(session.model.as_deref(), Some("claude-sonnet-4-5"));

        // 趋势：包含 recent 事件的分钟桶
        let bucket = snapshot
            .trend
            .iter()
            .find(|b| b.minute == minute_key(now - 30))
            .unwrap();
        assert_eq!(bucket.output_tokens, 20 + 100 + 44);
        assert_eq!(bucket.sessions, 3);
        assert_eq!(
            codex.trend.iter().map(|b| b.output_tokens).sum::<u64>(),
            100
        );
        assert_eq!(codex.trend.iter().map(|b| b.sessions).sum::<usize>(), 1);
        assert_eq!(snapshot.trend.len(), 60);

        // 自选范围同时约束汇总、图表与明细，恢复后仍可查看隐藏时的历史。
        assert!(monitor
            .select_agents(Some(vec!["pi".into(), "codex".into()]))
            .unwrap());
        let scoped = monitor.build(now, false);
        assert_eq!(
            scoped.totals.today.total_tokens(),
            codex.today.total_tokens() + pi.today.total_tokens()
        );
        assert_eq!(scoped.totals.sessions, 2);
        assert_eq!(scoped.active_sessions.len(), 2);
        assert_eq!(
            scoped.trend.iter().map(|b| b.output_tokens).sum::<u64>(),
            144
        );
        assert!((scoped.totals.throughput - 144.0 / 60.0).abs() < 1e-9);
        assert!(scoped
            .models
            .iter()
            .all(|m| !m.agents.iter().any(|id| id == "claude-code")));
        assert!(scoped.daily.iter().all(|r| r.agent != "claude-code"));
        let chart = crate::usage::parser::aggregate_period(
            monitor.records(),
            "all",
            "day",
            period(),
            false,
            true,
        );
        assert_eq!(chart.total_tokens, scoped.totals.today.total_tokens());
        let history = monitor.history(0, scoped.history_count);
        assert_eq!(history.len(), 2);
        assert!(history
            .iter()
            .enumerate()
            .all(|(i, r)| r.index == i && r.agent != "claude-code"));
        assert!(scoped
            .requests
            .iter()
            .all(|r| history[r.index].session == r.session));
        assert!(!monitor
            .select_agents(Some(vec!["codex".into(), "pi".into()]))
            .unwrap());
        assert!(monitor.select_agents(Some(vec![])).is_err());
        assert!(monitor.select_agents(None).unwrap());
        let restored = monitor.build(now, false);
        assert_eq!(restored.history_count, snapshot.history_count);
        assert_eq!(
            restored.totals.all.total_tokens(),
            snapshot.totals.all.total_tokens()
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn model_groups_preserve_sessions_prices_and_totals() {
        let now = 1_800_000_000;
        let mut monitor = test_monitor(Roots::default());
        monitor.ensure_today(now);
        for (i, (model, provider)) in [
            ("one/Claude-Sonnet-5[1m]", None),
            ("claude-sonnet-5", Some(" ONE ")),
            ("proxy/claude-sonnet-5", Some("two")),
            ("claude-sonnet-5", None),
            ("claude-sonnet-private", None),
        ]
        .into_iter()
        .enumerate()
        {
            let row = serde_json::json!({
                "type": "assistant", "sessionId": "shared", "cwd": "T:/work", "timestamp": iso(now-2),
                "message": { "id": i.to_string(), "model": model, "provider": provider,
                    "usage": {"input_tokens": 30, "output_tokens": 8, "cache_read_input_tokens": 60,
                    "cache_creation": {"ephemeral_5m_input_tokens": 5, "ephemeral_1h_input_tokens": 7}}}
            });
            let event = parsers::parse_value(
                AgentKind::ClaudeCode,
                &row,
                &mut Default::default(),
                "shared",
                now,
            )
            .unwrap();
            monitor.apply_event(event, now);
        }
        let merged = monitor.build(now, false);
        let split = monitor.build(now, true);
        assert_eq!((merged.models.len(), split.models.len()), (2, 4));
        assert_eq!((merged.performance.len(), split.performance.len()), (2, 4));
        let one = split
            .models
            .iter()
            .find(|m| m.provider.as_deref() == Some("one"))
            .unwrap();
        assert_eq!(
            (one.hour.messages, one.today.messages, one.all.messages),
            (2, 2, 2)
        );
        assert!(split
            .models
            .iter()
            .any(|m| m.provider.as_deref() == Some("未知供应商")));
        let chart = |split| {
            crate::usage::parser::aggregate_period(
                monitor.records(),
                "all",
                "day",
                crate::commands::period::resolve_period_bounds_at(
                    "day",
                    0,
                    chrono::DateTime::from_timestamp(now, 0).unwrap().into(),
                )
                .unwrap(),
                split,
                true,
            )
        };
        let all = chart(false);
        let by_source = chart(true);
        assert_eq!(
            (all.model_breakdown.len(), by_source.model_breakdown.len()),
            (2, 4)
        );
        assert_eq!(
            by_source
                .chart_buckets
                .iter()
                .map(|b| b.segments.len())
                .sum::<usize>(),
            4
        );
        assert_eq!(
            by_source
                .model_breakdown
                .iter()
                .filter(|m| !m.pricing_available)
                .count(),
            0
        );
        assert_eq!((all.session_count, by_source.session_count), (1, 1));
        assert_eq!(
            (
                by_source.cache_write_5m_tokens,
                by_source.cache_write_1h_tokens
            ),
            (25, 35)
        );
        let rates = all.model_breakdown.iter().flat_map(|row| &row.rates);
        assert_eq!(
            rates.clone().map(|r| r.tokens).sum::<u64>(),
            all.total_tokens
        );
        assert_eq!(rates.clone().map(|r| r.count).sum::<u64>(), 5);
        assert!((rates.map(|r| r.cost).sum::<f64>() - all.total_cost).abs() < 1e-12);
        assert_eq!(by_source.total_tokens, 550);
        assert_eq!(by_source.unpriced_tokens, 0);
        assert_eq!(by_source.reference_tokens, 110);
        assert!(by_source.reference_cost > 0.0);
        assert_eq!(by_source.reference_cost, all.reference_cost);
        assert_eq!(by_source.unpriced_tokens, all.unpriced_tokens);
        assert!(all
            .model_breakdown
            .iter()
            .any(|m| m.display_name == "claude-sonnet-private"));
        assert_eq!(all.total_tokens, by_source.total_tokens);
        assert_eq!(all.total_cost, by_source.total_cost);
        assert_eq!(all.total_cost, split.totals.all.cost.unwrap());
        assert!(
            (by_source.total_cost
                - by_source.reference_cost
                - 4.0 * (60.0 + 80.0 + 12.0 + 12.5 + 28.0) / 1_000_000.0)
                .abs()
                < 1e-12
        );
        assert_eq!(
            by_source.project_stats.unwrap()[0].cost,
            by_source.total_cost
        );
    }

    #[test]
    fn local_requests_pair_codex_records_and_recover_legacy_deltas() {
        let root = temp_root("local-requests");
        let now = 1_800_000_000;
        let path = root.join("rollout.jsonl");
        let line = |ts, kind: &str, data: serde_json::Value| {
            serde_json::json!({"timestamp": iso(ts), "type": kind, "payload": data}).to_string()
        };
        let usage =
            serde_json::json!({"input_tokens":100,"cached_input_tokens":40,"output_tokens":30});
        write_jsonl(
            &path,
            &[
                line(
                    now - 20,
                    "session_meta",
                    serde_json::json!({"id":"a","model_provider":"local"}),
                ),
                line(
                    now - 19,
                    "turn_context",
                    serde_json::json!({"model":"requested","effort":"high"}),
                ),
                line(
                    now - 15,
                    "event_msg",
                    serde_json::json!({"type":"item_completed","item":{"type":"Reasoning"},"started_at_ms":(now-17)*1000}),
                ),
                line(
                    now - 13,
                    "token_usage_record",
                    serde_json::json!({"response_id":"one","model":"requested","usage":usage}),
                ),
            ],
            now - 13,
        );
        let mut roots = Roots::default();
        roots.push(AgentKind::Codex, &root);
        let mut monitor = test_monitor(roots);
        let first = monitor.snapshot_at(now).unwrap();
        let row = &first.requests[0];
        assert_eq!(row.duration_ms, Some(6000));
        assert_eq!(row.first_ms, Some(2000));
        assert_eq!(row.effort.as_deref(), Some("high"));
        assert_eq!(row.speed, Some(7.5));
        assert!(row.estimated && row.status.is_none() && row.actual.is_none());
        let mut f = fs::OpenOptions::new().append(true).open(&path).unwrap();
        let confirm = line(
            now - 12,
            "event_msg",
            serde_json::json!({"type":"token_count","info":{"total_token_usage":usage,"last_token_usage":usage,"model_context_window":2000}}),
        );
        writeln!(f, "{confirm}").unwrap();
        writeln!(f, "{confirm}").unwrap();
        writeln!(f,"{}",line(now-7,"event_msg",serde_json::json!({"type":"token_count","info":{"total_token_usage":{"input_tokens":130,"output_tokens":42,"cached_input_tokens":50}}}))).unwrap();
        drop(f);
        let second = monitor.snapshot_at(now).unwrap();
        assert_eq!(second.requests.len(), 2);
        assert_eq!(second.requests[0].usage.input, 20);
        assert_eq!(second.totals.today.output, 42);
        let session = &second.active_sessions[0];
        let context = session.context.unwrap();
        assert_eq!((context.used, context.limit), (130, 2000));
        assert_eq!(monitor.ball_at(now).context_rate, Some(130.0 / 2000.0));
        assert_eq!(session.minute.messages, 2);
        assert_eq!(session.last_request.as_ref().unwrap().usage.input, 20);
        assert_eq!(monitor.snapshot_at(now + 1).unwrap().requests.len(), 2);
        // 新会话没有上报窗口时，不能沿用 Codex 的百分比。
        let desktop = parsers::parse_value(
            AgentKind::ClaudeCode,
            &serde_json::json!({"type":"user","entrypoint":"claude-desktop","timestamp":iso(now+2)}),
            &mut parsers::ParseState::default(), "desktop", now+2,
        ).unwrap();
        monitor.apply_event(desktop, now + 2);
        let ball = monitor.ball_at(now + 2);
        assert_eq!(ball.agent, Some("claude-desktop"));
        assert_eq!(ball.active_agents, ["claude-desktop", "codex"]);
        assert_eq!(ball.session, None);
        assert_eq!(ball.context_rate, None);
        assert_eq!(ball.cache_hit_rate, None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn same_second_replay_keeps_distinct_usage_and_newest_session_state() {
        let root = tempfile::tempdir().unwrap();
        let now = 1_800_000_000;
        let mut roots = Roots::default();
        roots.push(AgentKind::Codex, root.path());
        let mut monitor = test_monitor(roots);
        let line = |ms, model: &str, output| {
            serde_json::json!({
                "type":"token_usage_record",
                "timestamp":iso(now).replace('Z',&format!(".{ms}Z")),
                "payload":{"model":model,"session_id":"room",
                    "usage":{"input_tokens":100,"cached_input_tokens":75,"output_tokens":output}}
            })
            .to_string()
        };
        let path = root.path().join("session.jsonl");
        let recent = line(930, "current", 25);
        let late = line(110, "previous", 35);
        let same = line(820, "current", 15);
        write_jsonl(&path, &[recent.clone(), late.clone(), same, late], now);
        let s = monitor.snapshot_at(now).unwrap();
        assert_eq!(s.history_count, 3);
        assert_eq!(s.active_sessions[0].model.as_deref(), Some("current"));
        assert_eq!(
            s.active_sessions[0]
                .last_request
                .as_ref()
                .unwrap()
                .usage
                .output,
            25
        );
        let ball = monitor.ball_update(now, false).unwrap();
        assert_eq!(ball.session.as_deref(), Some("room"));
        assert!(monitor.ball_update(now, true).is_none());
        assert_eq!(monitor.ball_update(now + 5, true).unwrap().throughput, 0.0);
        assert_eq!((ball.throughput, ball.cache_hit_rate), (15.0, Some(0.75)));
        assert_eq!(s.totals.throughput, 1.25);
        set_mtime(&path, now + ACTIVE_SECS);
        let end = monitor.snapshot_at(now + ACTIVE_SECS).unwrap();
        assert_eq!(end.totals.sessions, 0);
        assert_eq!(end.totals.throughput, 0.0);
        assert!(end.performance.iter().all(|p| p.throughput == 0.0));
        assert_eq!(end.history_count, 3);
        let idle = monitor.ball_at(now + ACTIVE_SECS);
        assert!(idle.agent.is_none());
        assert!(idle.active_agents.is_empty());
    }

    #[test]
    fn codex_client_metadata_matches_thread_turn_and_request_window() {
        let root = temp_root("client-log");
        let now = 1_800_000_000;
        let db = root.join("logs_2.sqlite");
        let mut roots = Roots::default();
        roots.push(AgentKind::Codex, &root);
        roots.push_sqlite(AgentKind::Codex, &db);
        let mut monitor = test_monitor(roots);
        let context = serde_json::json!({"type":"turn_context","timestamp":iso(now - 9),"payload":{"turn_id":"a","model":"requested"}});
        let record = serde_json::json!({"type":"token_usage_record","timestamp":iso(now - 1),"payload":{"response_id":"r","usage":{"output_tokens":120}}});
        write_jsonl(
            &root.join("s.jsonl"),
            &[context.to_string(), record.to_string()],
            now,
        );
        assert!(monitor.snapshot_at(now).unwrap().requests[0]
            .status
            .is_none());
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(r#"CREATE TABLE logs(id INTEGER PRIMARY KEY, thread_id TEXT, ts INTEGER, ts_nanos INTEGER, target TEXT, feedback_log_body TEXT);
            INSERT INTO logs(thread_id,ts,ts_nanos,target,feedback_log_body) VALUES
            ('s',1799999992,0,'codex_http_client::client','turn_id=ab model=wrong wire_api=responses path="/responses" method=POST status=200'),
            ('s',1799999993,0,'codex_http_client::client','turn_id=a model=sent wire_api=responses path="/responses" method=POST status=201 headers=private'),
            ('another',1799999994,0,'codex_core::stream_events_utils','turn_id=a item_type="message"'),
            ('s',1799999995,123000000,'codex_core::stream_events_utils','turn_id=a item_type="custom_tool_call"'),
            ('s',1799999999,200000000,'codex_http_client::client','turn_id=a model=wrong wire_api=responses path="/responses" method=POST status=200');"#).unwrap();
        drop(conn);
        let snapshot = monitor.snapshot_at(now + 1).unwrap();
        let row = &snapshot.requests[0];
        assert_eq!(row.status, Some(201));
        assert_eq!(row.sent.as_deref(), Some("sent"));
        assert_eq!(row.first_ms, Some(4123));
        assert_eq!(snapshot.performance[0].success_rate, Some(1.0));
        assert_eq!(snapshot.performance[0].first_token.estimated, 1);
        assert_eq!(snapshot.totals.all.messages, 1);
        assert!(!serde_json::to_string(row).unwrap().contains("private"));
        // 补写窗口结束后旧行不再依赖客户端日志，即使表轮换也不重复查询。
        monitor.snapshot_at(now + 32).unwrap();
        rusqlite::Connection::open(&db)
            .unwrap()
            .execute("DROP TABLE logs", [])
            .unwrap();
        let settled = monitor.snapshot_at(now + 33).unwrap();
        assert!(settled.warnings.is_empty());
        assert_eq!(settled.requests[0].status, Some(201));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tray_sampling_reads_new_files_without_polling_processes() {
        let root = tempfile::tempdir().unwrap();
        let now = now_secs();
        let mut roots = Roots::default();
        roots.push(AgentKind::ClaudeCode, root.path());
        let mut monitor = Monitor::with_roots(roots);
        assert_eq!(
            monitor.ball_summary(false).unwrap().unwrap().today_tokens,
            0
        );
        let reply = serde_json::json!({"type":"assistant","sessionId":"s","timestamp":iso(now),
            "message":{"id":"m","model":"m","usage":{"input_tokens":23,"output_tokens":18}}});
        write_jsonl(&root.path().join("s.jsonl"), &[reply.to_string()], now);
        monitor.last_scan = None;
        assert_eq!(
            monitor.ball_summary(false).unwrap().unwrap().today_tokens,
            41
        );
        monitor.last_scan = None;
        assert_eq!(
            monitor.ball_summary(false).unwrap().unwrap().today_tokens,
            41
        );
        assert!(monitor.last_process_scan.is_none());
        assert_eq!(monitor.snapshot().unwrap().history_count, 1);
        assert!(monitor.last_process_scan.is_some());
    }

    #[test]
    fn streaming_log_stays_hot_even_when_the_writer_holds_the_old_mtime() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("active.jsonl");
        let now = now_secs();
        let reply = |id: &str| {
            serde_json::json!({"type":"token_usage_record","timestamp":iso(now),
            "payload":{"response_id":id,"model":"m","usage":{"output_tokens":20}}})
            .to_string()
        };
        write_jsonl(&path, &[reply("one")], now - 1800);
        let mut monitor = test_monitor(Roots::default());
        monitor.ensure_today(now);
        assert!(monitor.read_file(AgentKind::Codex, &path, now));
        assert!(monitor.read_file(AgentKind::Codex, &path, now + 1));
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(file, "{}", reply("two")).unwrap();
        drop(file);
        set_mtime(&path, now - 1800);
        monitor.hot_files.push((AgentKind::Codex, path));
        monitor.read_hot_files(now + 2);
        assert_eq!(monitor.ball_at(now + 2).throughput, 8.0);
    }

    #[test]
    fn desktop_tail_updates_ball_before_next_directory_scan() {
        let root = temp_root("desktop-live");
        let path = root.join("s.jsonl");
        let now = now_secs();
        let mut roots = Roots::default();
        roots.push(AgentKind::ClaudeCode, &root);
        let request = serde_json::json!({"type":"api-request","sessionId":"s","entrypoint":"claude-desktop-3p","id":"r","timestamp":iso(now-2)});
        write_jsonl(&path, &[request.to_string()], now);
        let mut monitor = test_monitor(roots);
        let snapshot = monitor.snapshot_at(now).unwrap();
        assert_eq!(snapshot.active_sessions.len(), 1);
        assert_eq!(snapshot.active_sessions[0].agent, "claude-desktop");
        assert_eq!(snapshot.active_sessions[0].activity, Activity::Working);
        assert_eq!(snapshot.history_count, 0);
        assert!(monitor.ball_update(now, true).unwrap().session.is_none());
        let scan = monitor.last_scan;
        let reply = serde_json::json!({"type":"assistant","sessionId":"s","requestRef":"r","timestamp":iso(now),
            "message":{"id":"m","model":"m","usage":{"input_tokens":20,"cache_read_input_tokens":80,"output_tokens":125}}});
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(file, "{reply}").unwrap();
        drop(file);
        set_mtime(&path, now);
        let ball = monitor.ball_summary(true).unwrap().unwrap();
        assert_eq!(monitor.last_scan, scan);
        assert_eq!(ball.agent, Some("claude-desktop"));
        assert_eq!(ball.session.as_deref(), Some("s"));
        assert_eq!(ball.model.as_deref(), Some("m"));
        assert_eq!(ball.today_tokens, 225);
        assert_eq!(ball.recent_tokens, 225);
        assert_eq!(ball.throughput, 25.0);
        assert_eq!(ball.cache_hit_rate, Some(0.8));
        assert_eq!(ball.last_input, Some(100));
        assert_eq!(ball.context_rate, None);
        assert_eq!(monitor.ball_at(now + 5).throughput, 0.0);
        assert_eq!(monitor.ball_at(now + 61).cache_hit_rate, None);
        monitor
            .select_agents(Some(vec!["claude-code".into()]))
            .unwrap();
        let hidden = monitor.ball_update(now, true).unwrap();
        assert_eq!(hidden.agent, None);
        assert!(hidden.active_agents.is_empty());
        assert_eq!(hidden.session, None);
        assert_eq!(hidden.today_tokens, 0);
        assert_eq!(hidden.throughput, 0.0);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn claude_late_block_updates_time_without_charging_twice() {
        let root = temp_root("late-block");
        let path = root.join("s.jsonl");
        let now = 1_800_000_000;
        let mut roots = Roots::default();
        roots.push(AgentKind::ClaudeCode, &root);
        let mut monitor = test_monitor(roots);
        let request = serde_json::json!({"type":"api-request","id":"r","params":{"model":"sent"},"timestamp":iso(now-10)});
        let mut block = serde_json::json!({"type":"assistant","timestamp":iso(now-5),"requestRef":"r","message":{"id":"m","model":"actual","usage":{"output_tokens":123}}});
        write_jsonl(&path, &[request.to_string(), block.to_string()], now);
        assert_eq!(
            monitor.snapshot_at(now).unwrap().requests[0].duration_ms,
            Some(5000)
        );
        block["apiBlockIndex"] = 1.into();
        block["timestamp"] = iso(now).into();
        writeln!(
            fs::OpenOptions::new().append(true).open(&path).unwrap(),
            "{block}"
        )
        .unwrap();
        let snapshot = monitor.snapshot_at(now + 1).unwrap();
        assert_eq!(snapshot.requests[0].duration_ms, Some(10000));
        assert_eq!(snapshot.totals.all.output, 123);
        assert_eq!(snapshot.performance[0].latency.mean_ms, Some(10000.0));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tracks_session_activity_without_cross_agent_usage_or_stale_performance() {
        let root = temp_root("activity");
        let now = 1_800_000_000;
        let codex = root.join("codex");
        let pi = root.join("pi");
        let line = |ts, kind: &str, data: serde_json::Value| {
            serde_json::json!({"timestamp": iso(ts), "type": kind, "payload": data}).to_string()
        };
        let path = codex.join("session.jsonl");
        write_jsonl(
            &path,
            &[
                line(
                    now - 10,
                    "session_meta",
                    serde_json::json!({"id":"same","model_provider":"local"}),
                ),
                line(
                    now - 9,
                    "turn_context",
                    serde_json::json!({"model":"shared"}),
                ),
                line(
                    now - 8,
                    "event_msg",
                    serde_json::json!({"type":"task_complete","turn_id":"a","duration_ms":7000,"time_to_first_token_ms":830}),
                ),
                line(
                    now - 2,
                    "response_item",
                    serde_json::json!({"type":"function_call"}),
                ),
                line(
                    now - 1,
                    "token_usage_record",
                    serde_json::json!({"model":"shared","response_id":"r1","usage":{"output_tokens":120}}),
                ),
                line(
                    now - 18,
                    "event_msg",
                    serde_json::json!({"type":"turn_aborted"}),
                ),
            ],
            now - 2,
        );
        write_jsonl(&pi.join("session.jsonl"), &[
            serde_json::json!({"type":"session", "id":"same"}).to_string(),
            serde_json::json!({"timestamp":iso(now-5), "type":"message", "message":{"role":"assistant","model":"shared","stopReason":"stop","usage":{"output":60},"durationMs":214}}).to_string(),
        ],now-5);
        let mut monitor = test_monitor(roots(&root.join("claude"), &codex, &pi));
        let snapshot = monitor.snapshot_at(now).unwrap();
        assert_eq!(snapshot.totals.sessions, 2);
        assert_eq!(snapshot.models[0].today.output, 180);
        let codex = snapshot.agents.iter().find(|a| a.id == "codex").unwrap();
        assert_eq!(codex.models[0].today.output, 120);
        let session = &snapshot.active_sessions[0];
        assert_eq!(session.activity, Activity::Tool);
        assert_eq!(session.throughput, 2.0);
        assert_eq!(session.stream, Some(codex.samples[0].stream));
        assert_ne!(session.stream, snapshot.active_sessions[1].stream);
        assert_eq!(session.response_ms.unwrap() / 1000, codex.samples[0].ts);
        assert_eq!(session.provider.as_deref(), Some("local"));
        assert_eq!(session.pid, None);
        assert_eq!(session.first_token_ms, Some(830));
        assert_eq!(snapshot.performance[0].turn.mean_ms, Some(7000.0));
        assert_eq!(snapshot.performance[0].success_rate, None);
        assert_eq!(snapshot.performance[1].success_rate, Some(1.0));
        assert_eq!(snapshot.performance[1].latency.mean_ms, Some(214.0));
        let expired = monitor.snapshot_at(now + 59).unwrap();
        let agent = expired.agents.iter().find(|a| a.id == "codex").unwrap();
        assert_eq!(agent.minute.messages, 0);
        assert_eq!(agent.samples[0].output, 120);
        let later = monitor.snapshot_at(now + 121).unwrap();
        assert!(later.active_sessions.is_empty());
        assert_eq!(later.inactive_sessions[0].activity, Activity::Quiet);
        assert_eq!(later.inactive_sessions[0].throughput, 0.0);
        assert!(monitor
            .snapshot_at(now + 601)
            .unwrap()
            .performance
            .is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reports_errors_but_only_counts_slow_calls() {
        let root = temp_root("alerts");
        let claude_dir = root.join("claude");
        let codex_dir = root.join("codex");
        let pi_dir = root.join("pi");
        let now = 1_800_000_000i64;

        write_jsonl(
            &claude_dir.join("p/s.jsonl"),
            &[format!(
                r#"{{"type":"assistant","sessionId":"s","timestamp":"{}","isApiErrorMessage":true,"message":{{"id":"e1","model":"claude-sonnet-4-5"}}}}"#,
                iso(now - 20)
            )],
            now - 5,
        );
        write_jsonl(
            &pi_dir.join("p/s.jsonl"),
            &[
                format!(
                    r#"{{"type":"session","id":"sp","cwd":"C:\\work\\p","timestamp":"{}"}}"#,
                    iso(now - 20)
                ),
                format!(
                    r#"{{"type":"message","id":"mp","timestamp":"{}","message":{{"role":"assistant","model":"stepfun-cn/deepseek-v4.1-flash","usage":{{"input":1,"output":2,"cacheRead":0,"cacheWrite":0,"reasoning":0,"cost":0.0}},"durationMs":45000,"stopReason":"error","responseId":"rp"}}}}"#,
                    iso(now - 19)
                ),
            ],
            now - 5,
        );
        write_jsonl(&codex_dir.join("x.jsonl"), &[], now - 5);

        let mut monitor = test_monitor(roots(&claude_dir, &codex_dir, &pi_dir));
        let snapshot = monitor.snapshot_at(now).unwrap();
        let claude = snapshot
            .agents
            .iter()
            .find(|a| a.id == "claude-code")
            .unwrap();
        assert!(claude
            .alerts
            .iter()
            .any(|a| matches!(a, performance::AgentAlert::Performance { errors: 1.., .. })));
        let pi = snapshot.agents.iter().find(|a| a.id == "pi").unwrap();
        assert!(pi
            .alerts
            .iter()
            .any(|a| matches!(a, performance::AgentAlert::Performance { errors: 1.., .. })));
        assert_eq!(pi.alerts.len(), 1);
        assert!(snapshot
            .performance
            .iter()
            .any(|row| row.agent == "pi" && row.errors == 1 && row.slow == 1));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn backfills_old_files_in_background() {
        let root = temp_root("backfill");
        let claude_dir = root.join("claude");
        let codex_dir = root.join("codex");
        let pi_dir = root.join("pi");
        let now = 1_800_000_000i64;
        let old_mtime = local_day_start(now) - 7200;
        let old_iso = iso(old_mtime - 60);
        write_jsonl(
            &claude_dir.join("p/old.jsonl"),
            &[format!(
                r#"{{"type":"assistant","sessionId":"s-old","timestamp":"{old_iso}","message":{{"id":"old-1","model":"claude-sonnet-4-5","usage":{{"input_tokens":11,"output_tokens":22}}}}}}"#
            )],
            old_mtime,
        );
        fs::create_dir_all(&codex_dir).unwrap();
        fs::create_dir_all(&pi_dir).unwrap();

        let mut monitor = test_monitor(roots(&claude_dir, &codex_dir, &pi_dir));
        let mut snapshot = monitor.snapshot_at(now).unwrap();
        assert_eq!(snapshot.backfill.total, 1);
        for _ in 0..200 {
            if snapshot.backfill.done {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
            snapshot = monitor.snapshot_at(now).unwrap();
        }
        assert!(snapshot.backfill.done);
        assert_eq!(snapshot.backfill.remaining, 0);
        let claude = snapshot
            .agents
            .iter()
            .find(|a| a.id == "claude-code")
            .unwrap();
        assert_eq!(claude.today.output, 0);
        assert_eq!(claude.all.output, 22);
        assert!(snapshot.active_sessions.is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn ambiguous_aliases_never_replace_a_desktop_summary() {
        let now = 1_800_000_000;
        let mut monitor = test_monitor(Roots::default());
        let mut state = parsers::ParseState::default();
        let turn = serde_json::json!({"origin":"turn","surface":"cowork","sessionId":"old",
            "models":{"local-alias[1m]":{"inputTokens":350000}}});
        let row =
            parsers::parse_value(AgentKind::ClaudeDesktop, &turn, &mut state, "old", now).unwrap();
        monitor.record_event(row, now);
        let mut response = |id, model| {
            let reply = serde_json::json!({"type":"assistant","entrypoint":"claude-desktop","requestedModel":"local-alias[1m]",
                "message":{"id":id,"model":model,"usage":{"input_tokens":500}}});
            parsers::parse_value(AgentKind::ClaudeCode, &reply, &mut state, "active", now).unwrap()
        };
        monitor.record_event(response("1", "gpt-6.2-sol"), now);
        monitor.record_event(response("2", "gpt-6.2-sol"), now);
        assert_eq!(monitor.requests.model_hints()["local-alias"], "gpt-6.2-sol");
        let original = monitor.history(0, 1).remove(0);
        assert!(original.actual.is_none() && original.usage.cost.is_some());
        assert_eq!(
            original.rate.unwrap().reference,
            Some(pricing::Reference::Baseline)
        );
        let mut second = turn.clone();
        second["sessionId"] = "another".into();
        let row = parsers::parse_value(
            AgentKind::ClaudeDesktop,
            &second,
            &mut parsers::ParseState::default(),
            "another",
            now,
        )
        .unwrap();
        monitor.record_event(row, now);
        let matched = monitor.history(3, 4).remove(0);
        assert_eq!(matched.reference_model.as_deref(), Some("gpt-6.2-sol"));
        assert_eq!(
            matched.rate.unwrap().reference,
            Some(pricing::Reference::Alias)
        );
        assert!(matched.actual.is_none());
        assert_eq!(matched.usage.cost, Some(0.7));
        monitor.record_event(response("3", "gpt-6.3-astra"), now);
        assert!(monitor.requests.model_hints().is_empty());
    }

    #[test]
    fn history_merges_archives_and_uses_only_missing_desktop_turns() {
        let root = temp_root("history");
        let now = 1_800_000_000;
        let mut roots = Roots::default();
        roots.entries.clear();
        roots.sqlite.clear();
        let codex = root.join("codex");
        let claude = root.join("claude");
        let desktop = root.join("desktop");
        roots.push(AgentKind::Codex, &codex);
        roots.push(AgentKind::ClaudeCode, &claude);
        roots.push(AgentKind::ClaudeDesktop, &desktop);
        let midnight = local_day_start(now);
        let records: Vec<_> = (0..502).map(|n| serde_json::json!({
            "type":"token_usage_record", "timestamp":iso(midnight - 1 + n),
            "payload":{"session_id":"a","model":"m","response_id":n.to_string(),"usage":{"input_tokens":1}}
        }).to_string()).collect();
        write_jsonl(&codex.join("current.jsonl"), &records[..1], now);
        let archive = codex.join("old.jsonl.zst");
        fs::write(
            &archive,
            zstd::encode_all(records.join("\n").as_bytes(), 1).unwrap(),
        )
        .unwrap();
        set_mtime(&archive, now);
        let mapping = root.join("claude-code-sessions/a/b/local_a.json");
        fs::create_dir_all(mapping.parent().unwrap()).unwrap();
        fs::write(mapping, r#"{"sessionId":"local_a","cliSessionId":"cli"}"#).unwrap();
        write_jsonl(&claude.join("cli.jsonl"), &[r#"{"type":"assistant","sessionId":"cli","message":{"id":"m1","model":"m","usage":{"input_tokens":2}}}"#.into()], now);
        let turns = ["local_a", "local_b", "local_b"].iter().enumerate().map(|(i,id)| serde_json::json!({
            "ts":now*1000+i as i64,"origin":"turn","surface":"code","sessionId":id,"models":{"m":{"inputTokens":3}}
        }).to_string()).collect::<Vec<_>>();
        write_jsonl(&desktop.join("usage-ledger/day.ndjson"), &turns, now);
        let mut monitor = test_monitor(roots);
        let snapshot = monitor.snapshot_at(now).unwrap();
        assert_eq!(snapshot.requests.len(), 500);
        assert_eq!(monitor.history(500, snapshot.history_count).len(), 5);
        assert_eq!(snapshot.totals.all.total_tokens(), 510);
        assert_eq!(
            snapshot
                .agents
                .iter()
                .find(|a| a.id == "claude-desktop")
                .unwrap()
                .all
                .input,
            8
        );
        assert!(snapshot
            .active_sessions
            .iter()
            .all(|s| s.agent != "claude-code"));
        assert_eq!(
            snapshot
                .daily
                .iter()
                .map(|d| d.usage.total_tokens())
                .sum::<u64>(),
            510
        );
        assert_eq!(snapshot.daily[0].usage.total_tokens(), 1);
        assert_eq!(monitor.snapshot_at(now + 1).unwrap().history_count, 505);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn adapts_new_sources_and_dedupes_jsonl_with_sqlite() {
        let root = temp_root("all-sources");
        let now = 1_800_000_000i64;
        let mut roots = Roots::default();
        roots.entries.clear();
        roots.sqlite.clear();

        // DeepSeek Harness：zstd 压缩 JSONL
        let dsh_dir = root.join("dsh");
        let dsh_path = dsh_dir.join("session-x/session.v4.jsonl.zstd");
        fs::create_dir_all(dsh_path.parent().unwrap()).unwrap();
        let dsh_lines = [
            format!(
                r#"{{"type":"session","id":"session-x","cwd":"C:\\work\\demo","createdAt":{}}}"#,
                (now - 30) * 1000
            ),
            format!(
                r#"{{"type":"assistant/message","seq":1,"time":{},"data":{{"turn":1,"step":1,"message":{{"id":"m1","source":{{"model":"stepfun-cn/deepseek-v4.1-flash"}}}},"usage":{{"inputTokens":15,"outputTokens":25,"cacheReadTokens":35}}}}}}"#,
                (now - 10) * 1000
            ),
        ];
        let mut dsh_bytes = Vec::new();
        for line in &dsh_lines {
            dsh_bytes.extend(zstd::encode_all(format!("{line}\n").as_bytes(), 1).unwrap());
        }
        fs::write(&dsh_path, dsh_bytes).unwrap();
        set_mtime(&dsh_path, now - 5);
        roots.push(AgentKind::Dsh, &dsh_dir);

        // Antigravity：brain/<conversation-id>/.system_generated/logs/transcript.jsonl
        let ag_dir = root.join("antigravity");
        let ag_path = ag_dir.join("conv-1/.system_generated/logs/transcript.jsonl");
        write_jsonl(
            &ag_path,
            &[format!(
                r#"{{"type":"MODEL_RESPONSE","step_index":1,"created_at":"{}","model":"gemini-3-pro","input_tokens":100,"output_tokens":40,"cache_read_tokens":60}}"#,
                iso(now - 15)
            )],
            now - 5,
        );
        roots.push(AgentKind::Antigravity, &ag_dir);

        // Claude Desktop：Cowork 直接计入，Code 只回填缺失的会话。
        let cd_dir = root.join("claude-desktop");
        write_jsonl(
            &cd_dir.join("usage-ledger/2027-01-15.ndjson"),
            &[
                format!(
                    r#"{{"origin":"turn","surface":"cowork","ts":"{}","sessionId":"s-cd","models":{{"claude-opus-4-6":{{"inputTokens":11,"outputTokens":22,"cacheReadTokens":33,"cacheWrite5mTokens":4}}}}}}"#,
                    iso(now - 25)
                ),
                format!(
                    r#"{{"origin":"turn","surface":"code","ts":"{}","sessionId":"local_archived","models":{{"claude-opus-4-6":{{"inputTokens":999,"outputTokens":999}}}}}}"#,
                    iso(now - 86400)
                ),
            ],
            now - 5,
        );
        roots.push(AgentKind::ClaudeDesktop, &cd_dir);

        // Copilot CLI：events.jsonl
        let cp_dir = root.join("copilot");
        write_jsonl(
            &cp_dir.join("s-cp/events.jsonl"),
            &[
                format!(
                    r#"{{"type":"session.start","timestamp":"{}","data":{{"sessionId":"s-cp","selectedModel":"gpt-5.2","context":{{"cwd":"C:\\work\\cp"}}}}}}"#,
                    iso(now - 20)
                ),
                format!(
                    r#"{{"type":"session.usage_record","timestamp":"{}","data":{{"usage":{{"model":"gpt-5.2","inputTokens":50,"outputTokens":60,"cacheReadTokens":5,"cacheWriteTokens":0,"reasoningTokens":3,"duration":1500,"accounting":{{"sourceSessionId":"s-cp","sequence":1}}}}}}}}"#,
                    iso(now - 18)
                ),
            ],
            now - 5,
        );
        roots.push(AgentKind::Copilot, &cp_dir);

        // Pi Desktop：JSONL 与 SQLite 共享 operationId，只应计一次
        let pd_dir = root.join("pi-desktop");
        write_jsonl(
            &pd_dir.join("sessions/proj/s.jsonl"),
            &[
                r#"{"type":"session","sessionId":"pd-1"}"#.to_string(),
                format!(
                    r#"{{"type":"message","id":"m-jsonl","role":"assistant","createdAt":"{}","meta":{{"modelStreamDurationMs":1000,"usage":{{"operationId":"op-jsonl","modelId":"m-pd","inputTokens":10,"outputTokens":20,"cacheReadTokens":0,"cacheWriteTokens":0,"reasoningTokens":0,"costStatus":"unknown"}}}}}}"#,
                    iso(now - 22)
                ),
            ],
            now - 5,
        );
        roots.push(AgentKind::PiDesktop, &pd_dir);
        let pd_db = root.join("pi.sqlite");
        {
            let conn = rusqlite::Connection::open(&pd_db).unwrap();
            let usage_json = r#"{"operations":[{"operationId":"op-jsonl","modelId":"m-pd","inputTokens":10,"outputTokens":20},{"operationId":"op-sql","modelId":"m-pd","inputTokens":7,"outputTokens":8}]}"#;
            conn.execute_batch(
                "CREATE TABLE projects (id INTEGER PRIMARY KEY, path TEXT);
                 CREATE TABLE sessions (id TEXT PRIMARY KEY, project_id INTEGER, updated_at INTEGER, deleted_at INTEGER);
                 CREATE TABLE turns (session_id TEXT, status TEXT, usage_json TEXT, started_at INTEGER, ended_at INTEGER);",
            )
            .unwrap();
            conn.execute("INSERT INTO projects VALUES (1, 'C:\\work\\pdproj')", [])
                .unwrap();
            conn.execute(
                "INSERT INTO sessions VALUES ('pd-1', 1, ?1, NULL)",
                [(now * 1000)],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO turns VALUES ('pd-1', 'completed', ?1, ?2, ?3)",
                rusqlite::params![usage_json, (now - 30) * 1000, (now - 12) * 1000],
            )
            .unwrap();
        }
        roots.push_sqlite(AgentKind::PiDesktop, &pd_db);

        // MiniMax Code：SQLite 账本 + 活跃会话
        let mm_db = root.join("minimax.sqlite");
        {
            let conn = rusqlite::Connection::open(&mm_db).unwrap();
            conn.execute_batch(
                "CREATE TABLE local_runtime_sessions (session_id TEXT, workspace_dir TEXT, is_default_workspace INTEGER, updated_at_ms INTEGER);
                 CREATE TABLE local_runtime_token_usage (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT, model TEXT, ts INTEGER, input_tokens INTEGER, output_tokens INTEGER, reasoning_tokens INTEGER, cache_read_tokens INTEGER, cache_write_tokens INTEGER);",
            )
            .unwrap();
            conn.execute(
                "INSERT INTO local_runtime_sessions VALUES ('s-mm', 'C:\\work\\mm', 0, ?1)",
                [(now - 5) * 1000],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO local_runtime_token_usage (session_id, model, ts, input_tokens, output_tokens, reasoning_tokens, cache_read_tokens, cache_write_tokens) VALUES ('s-mm', 'custom_provider:magpie/stepfun-cn~deepseek-v4.1-flash', ?1, 7, 8, 0, 0, 0)",
                [(now - 5) * 1000],
            )
            .unwrap();
        }
        roots.push_sqlite(AgentKind::MiniMax, &mm_db);

        let mut monitor = test_monitor(roots);
        let snapshot = monitor.snapshot_at(now).unwrap();

        let agent = |id: &str| snapshot.agents.iter().find(|a| a.id == id).unwrap();

        let dsh = agent("dsh");
        assert_eq!(
            (dsh.today.input, dsh.today.output, dsh.today.cache_read),
            (15, 25, 35)
        );
        assert_eq!(dsh.today.messages, 1);
        let ag = agent("antigravity");
        assert_eq!(
            (ag.today.input, ag.today.output, ag.today.cache_read),
            (100, 40, 60)
        );
        let cd = agent("claude-desktop");
        assert_eq!(
            (
                cd.today.input,
                cd.today.output,
                cd.today.cache_read,
                cd.today.cache_write
            ),
            (11, 22, 33, 4)
        );
        assert_eq!(cd.today.messages, 1);
        assert_eq!(cd.all.total_tokens(), 2068);
        assert_eq!(agent("claude-code").all.total_tokens(), 0);
        let cp = agent("copilot");
        assert_eq!(
            (
                cp.today.input,
                cp.today.output,
                cp.today.cache_read,
                cp.today.reasoning
            ),
            (50, 60, 5, 3)
        );
        let pd = agent("pi-desktop");
        // op-jsonl 同时出现在 JSONL 与 SQLite，只计一次；op-sql 补上。
        assert_eq!((pd.today.input, pd.today.output), (17, 28));
        assert_eq!(pd.today.messages, 2);
        let mm = agent("minimax");
        assert_eq!((mm.today.input, mm.today.output), (7, 8));
        assert_eq!(mm.today.messages, 1);
        assert!(mm.models.iter().any(|m| m.model == "deepseek-v4.1-flash"));

        // 仅进程识别的 Agent 标记 parser=false
        assert!(agent("qoder-cn").parser);
        assert!(!agent("t3").parser);
        assert!(agent("claude-code").parser);

        // 6 个来源都产生活跃会话，项目名正确
        let ids: Vec<_> = snapshot
            .active_sessions
            .iter()
            .map(|s| format!("{}:{}", s.agent, s.id))
            .collect();
        assert_eq!(snapshot.totals.sessions, 6, "active sessions: {ids:?}");
        let session = |id: &str| {
            snapshot
                .active_sessions
                .iter()
                .find(|s| s.id == id)
                .unwrap()
        };
        assert_eq!(session("session-x").project.as_deref(), Some("demo"));
        assert_eq!(session("conv-1").agent, "antigravity");
        assert_eq!(session("s-cd").agent, "claude-desktop");
        assert_eq!(session("s-cp").project.as_deref(), Some("cp"));
        assert_eq!(session("pd-1").project.as_deref(), Some("pdproj"));
        assert_eq!(session("s-mm").project.as_deref(), Some("mm"));
        assert!(snapshot.warnings.is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn antigravity_prefers_extension_db_over_transcript() {
        let root = temp_root("antigravity-db");
        let now = 1_800_000_000i64;
        let brain = root.join("brain");
        let conversations = root.join("conversations");
        fs::create_dir_all(&conversations).unwrap();

        // conv-1 同时有 transcript 和扩展数据库：只应计数据库里的 1 条。
        write_jsonl(
            &brain.join("conv-1/.system_generated/logs/transcript.jsonl"),
            &[format!(
                r#"{{"type":"PLANNER_RESPONSE","step_index":1,"created_at":"{}","model":"gemini-4-neon-high","input_tokens":1,"output_tokens":2}}"#,
                iso(now - 20)
            )],
            now - 5,
        );
        // conv-2 只有 transcript：仍从 transcript 读取。
        write_jsonl(
            &brain.join("conv-2/.system_generated/logs/transcript.jsonl"),
            &[format!(
                r#"{{"type":"PLANNER_RESPONSE","step_index":1,"created_at":"{}","model":"gemini-4-neon-high","input_tokens":3,"output_tokens":4}}"#,
                iso(now - 15)
            )],
            now - 5,
        );

        fn varint(out: &mut Vec<u8>, mut value: u64) {
            loop {
                let byte = (value & 0x7f) as u8;
                value >>= 7;
                if value == 0 {
                    out.push(byte);
                    break;
                }
                out.push(byte | 0x80);
            }
        }
        fn pb_uint(out: &mut Vec<u8>, field: u32, value: u64) {
            varint(out, u64::from(field << 3));
            varint(out, value);
        }
        fn pb_bytes(out: &mut Vec<u8>, field: u32, bytes: &[u8]) {
            varint(out, u64::from((field << 3) | 2));
            varint(out, bytes.len() as u64);
            out.extend_from_slice(bytes);
        }
        {
            let conn = rusqlite::Connection::open(conversations.join("conv-1.db")).unwrap();
            conn.execute_batch(
                "CREATE TABLE steps (idx INTEGER PRIMARY KEY, step_type INTEGER, status INTEGER, metadata BLOB);
                 CREATE TABLE trajectory_metadata_blob (id TEXT PRIMARY KEY, data BLOB);",
            )
            .unwrap();
            let mut folder = Vec::new();
            pb_bytes(&mut folder, 1, b"file:///c:/work/notes");
            let mut traj = Vec::new();
            pb_bytes(&mut traj, 1, &folder);
            let mut created = Vec::new();
            pb_uint(&mut created, 1, (now - 100) as u64);
            pb_bytes(&mut traj, 2, &created);
            conn.execute(
                "INSERT INTO trajectory_metadata_blob VALUES ('main', ?1)",
                [traj],
            )
            .unwrap();

            let mut usage = Vec::new();
            pb_uint(&mut usage, 1, 1532);
            pb_uint(&mut usage, 2, 10);
            pb_uint(&mut usage, 3, 20);
            pb_uint(&mut usage, 9, 12);
            pb_uint(&mut usage, 10, 8);
            pb_bytes(&mut usage, 11, b"resp-1");
            let mut ts = Vec::new();
            pb_uint(&mut ts, 1, (now - 25) as u64);
            let mut step = Vec::new();
            pb_bytes(&mut step, 1, &ts);
            pb_bytes(&mut step, 9, &usage);
            pb_uint(&mut step, 11, 1532);
            pb_bytes(&mut step, 35, b"resp-1");
            conn.execute("INSERT INTO steps VALUES (1, 15, 3, ?1)", [step])
                .unwrap();
        }

        let mut roots = Roots::default();
        roots.entries.clear();
        roots.sqlite.clear();
        roots.push(AgentKind::Antigravity, &brain);
        roots.push_sqlite(AgentKind::Antigravity, &conversations);
        let mut monitor = test_monitor(roots);
        let snapshot = monitor.snapshot_at(now).unwrap();

        let ag = snapshot
            .agents
            .iter()
            .find(|a| a.id == "antigravity")
            .unwrap();
        assert_eq!(ag.today.messages, 2);
        assert_eq!(ag.today.input, 10 + 3);
        assert_eq!(ag.today.output, 20 + 4);
        assert_eq!(ag.today.reasoning, 12);
        let session = snapshot
            .active_sessions
            .iter()
            .find(|s| s.id == "conv-1")
            .unwrap();
        assert_eq!(session.project.as_deref(), Some("notes"));
        assert!(snapshot.active_sessions.iter().any(|s| s.id == "conv-2"));
        assert!(snapshot.warnings.is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn empty_roots_report_no_logs_warning() {
        let root = temp_root("empty");
        let mut roots = Roots::default();
        roots.entries.clear();
        roots.push(AgentKind::ClaudeCode, root.join("missing"));
        let mut monitor = test_monitor(roots);
        let snapshot = monitor.snapshot_at(1_800_000_000).unwrap();
        assert_eq!(snapshot.totals.running_agents, 0);
        assert!(snapshot
            .warnings
            .iter()
            .any(|w| w.contains("未找到会话日志目录")));
        let _ = fs::remove_dir_all(&root);
    }
}
