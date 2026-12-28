//! 从 Agent 会话事件生成请求明细。上游算法与许可见 THIRD_PARTY_NOTICES.md。
mod client_log;
mod codex;
mod query;
use crate::monitor::{parsers::Event, Activity, AgentKind, Usage};
pub(crate) use codex::CodexState;
pub(crate) use query::{Page, Query};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

/// 同一会话、日期与模型组合的只读信息。计时、计费、上下文及后补字段仍逐条存储。
#[derive(Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RequestSource {
    #[serde(default)]
    pub(crate) model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) reference_model: Option<String>,
    #[serde(default)]
    pub day: String,
    pub agent: String,
    pub session: String,
    pub project: Option<String>,
    pub requested: Option<String>,
    pub actual: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_model: Option<String>,
    pub provider: Option<String>,
    pub effort: Option<String>,
}

/// 每条记录对应一个去重后的模型响应或独立错误事件。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Request {
    #[serde(flatten)]
    source: Arc<RequestSource>,
    /// 本地记录的秒级用量时间，趋势和日期筛选使用此字段。
    #[serde(default)]
    pub(crate) recorded_at: i64,
    #[serde(default)]
    pub(crate) long_write: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) rate: Option<super::pricing::Rate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) price_issue: Option<super::pricing::PriceIssue>,
    #[serde(skip)]
    end: Option<i64>,
    /// 展示范围内的连续序号。内部关联始终使用原始记录的下标。
    #[serde(default)]
    pub index: usize,
    #[serde(default)]
    pub turn_summary: bool,
    pub time_ms: i64,
    pub protocol: Option<String>,
    pub sent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<super::ContextUsage>,
    pub usage: Usage,
    pub first_ms: Option<u64>,
    pub duration_ms: Option<u64>,
    pub estimated: bool,
    pub speed: Option<f64>,
    pub status: Option<u16>,
    pub activity: Activity,
}

// 保留查询和图表按行读取来源字段的方式，不允许变更已共享的来源。
impl std::ops::Deref for Request {
    type Target = RequestSource;

    fn deref(&self) -> &Self::Target {
        &self.source
    }
}

/// 解析器从本地请求上下文提取的元数据。估计时间只在明细中展示。
#[derive(Default, Clone, Debug)]
pub(crate) struct Metadata {
    pub turn: Option<String>,
    pub requested: Option<String>,
    pub sent: Option<String>,
    pub actual: Option<String>,
    pub effort: Option<String>,
    pub start: Option<i64>,
    pub end: Option<i64>,
    pub first: Option<i64>,
    pub status: Option<u16>,
}

pub(crate) fn millis(value: &Value) -> Option<i64> {
    let date = OffsetDateTime::parse(value.as_str()?, &Rfc3339).ok()?;
    Some((date.unix_timestamp_nanos() / 1_000_000) as i64)
}

pub(crate) fn label(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 180)
        .map(str::to_owned)
}

// 采用 Agent Speed 的时间范围与短窗口保护，避免休眠、乱序或同批落盘导致极值。
fn estimate(start: Option<i64>, end: Option<i64>) -> Option<u64> {
    let delta = end?.checked_sub(start?)?;
    (100..=900_000).contains(&delta).then_some(delta as u64)
}

impl Request {
    fn from_event(e: &Event, index: usize, source: Arc<RequestSource>) -> Self {
        let meta = &e.telemetry.request;
        let duration_ms = e.latency_ms.or_else(|| estimate(meta.start, meta.end));
        let first_ms = e
            .telemetry
            .first_token_ms
            .or_else(|| estimate(meta.start, meta.first))
            .filter(|first| duration_ms.is_none_or(|duration| *first <= duration));
        let estimated = e.latency_ms.is_none() && duration_ms.is_some()
            || e.telemetry.first_token_ms.is_none() && first_ms.is_some();
        let mut row = Self {
            source,
            recorded_at: e.ts,
            long_write: e.telemetry.long_write,
            rate: e.telemetry.rate,
            price_issue: e.telemetry.price_issue,
            end: meta.end,
            index,
            turn_summary: e.telemetry.turn_summary,
            protocol: None,
            time_ms: meta
                .start
                .filter(|_| duration_ms.is_some())
                .or(meta.end)
                .unwrap_or_else(|| e.ts.saturating_mul(1000)),
            sent: meta.sent.clone(),
            context: e.telemetry.context,
            usage: e.usage.clone(),
            first_ms,
            duration_ms,
            estimated,
            status: meta.status,
            activity: match e.telemetry.activity {
                state @ (Activity::Timeout
                | Activity::Retry
                | Activity::Limited
                | Activity::Interrupted) => state,
                _ if e.error || e.telemetry.success == Some(false) => Activity::Error,
                state => state,
            },
            speed: None,
        };
        row.speed = row.output_speed();
        row
    }

    fn output_speed(&self) -> Option<f64> {
        let duration = self.duration_ms?;
        if duration > 900_000
            || self.usage.output == 0
            || self.status.is_some_and(|code| !(200..300).contains(&code))
        {
            return None;
        }
        // 推理用量包含在输出中，估算的可见首字可能晚于推理开始，按整个请求折算。
        let first = self
            .first_ms
            .filter(|_| !self.estimated || self.usage.reasoning == 0);
        let span = duration.checked_sub(first.unwrap_or(0))?;
        if first.is_none() && self.usage.output < 100 && self.estimated {
            return None;
        }
        // 很短的流式片段容易受集中落盘影响，不能用人为延长的窗口计算速度。
        if self.estimated && span < 1000 && self.usage.output < 100 {
            return None;
        }
        let rate = self.usage.output as f64 * 1000.0 / span as f64;
        (span >= 100 && rate <= 10000.0).then_some(rate)
    }
}

/// 按用量写入时间归入本地自然日，跨午夜的请求仍可与今日统计核对。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DailyUsage {
    pub day: String,
    pub agent: String,
    pub usage: Usage,
    pub sessions: usize,
    /// 与请求明细一致，包含未返回 Token 的失败记录。
    pub records: usize,
}

#[derive(Default)]
struct DayTotals {
    usage: Usage,
    sessions: HashSet<String>,
    records: usize,
}

/// 明细按导入顺序追加，单独维护实时窗口，历史补录不会挤掉最新请求。
#[derive(Default)]
pub(crate) struct History {
    rows: Vec<Request>,
    sources: HashSet<Arc<RequestSource>>,
    cached: Option<query::Matches>,
    pub(super) revision: u64,
    // 仅用于展示历史别名的旁证。存在多个返回型号时永久标为歧义。
    claude_routes: HashMap<String, Option<(String, u32)>>,
    unresolved_turns: HashSet<String>,
    pending_codex: Vec<(usize, String)>,
    selected: Option<HashSet<String>>,
    visible: Vec<usize>,
    latest: BTreeSet<(i64, usize)>,
    keys: HashMap<(AgentKind, u64), usize>,
    sessions: HashMap<&'static str, HashSet<String>>,
    days: BTreeMap<(String, &'static str), DayTotals>,
}

impl History {
    pub(super) fn includes(&self, agent: &str) -> bool {
        self.selected.as_ref().is_none_or(|ids| ids.contains(agent))
    }

    // 仅在用户切换展示范围时重建索引。隐藏的记录继续参与去重和耗时更新。
    pub(super) fn select(&mut self, ids: Option<HashSet<String>>) -> bool {
        if self.selected == ids {
            return false;
        }
        self.selected = ids;
        self.cached = None;
        self.revision = self.revision.wrapping_add(1);
        self.visible.clear();
        self.latest.clear();
        for index in 0..self.rows.len() {
            self.index_visible(index);
        }
        true
    }

    fn index_visible(&mut self, index: usize) {
        if !self.includes(&self.rows[index].agent) {
            return;
        }
        let row = &mut self.rows[index];
        row.index = self.visible.len();
        self.visible.push(index);
        self.latest.insert((row.time_ms, index));
        if self.latest.len() > 500 {
            self.latest.pop_first();
        }
    }

    pub(super) fn records(&self) -> impl Iterator<Item = &Request> {
        self.visible.iter().map(|&index| &self.rows[index])
    }

    fn observe_claude_route(&mut self, e: &Event) {
        if e.usage.messages == 0 || e.error {
            return;
        }
        if e.telemetry.turn_summary {
            if e.telemetry.price_issue == Some(super::pricing::PriceIssue::UnknownModel) {
                self.unresolved_turns.insert(e.model.clone());
            }
            return;
        }
        let route = &e.telemetry.request;
        let (Some(requested), Some(_)) = (&route.requested, &route.actual) else {
            return;
        };
        let alias = super::pricing::model_id(requested);
        let observed = self
            .claude_routes
            .entry(alias)
            .or_insert_with(|| Some((e.model.clone(), 0)));
        if let Some((model, count)) = observed {
            if model == &e.model && e.telemetry.price_issue.is_none() && e.telemetry.rate.is_some()
            {
                *count = count.saturating_add(1);
            } else {
                *observed = None;
            }
        }
    }

    /// 同一别名至少两笔返回一致且无冲突，才可用作参考。
    pub(super) fn observed_model(&self, alias: &str) -> Option<&str> {
        let (name, count) = self.claude_routes.get(alias)?.as_ref()?;
        (*count >= 2 && name != alias).then_some(name.as_str())
    }

    /// 仅展示原生会话里实际出现过的路由线索。
    pub(super) fn model_hints(&self) -> HashMap<String, String> {
        if !self.includes(AgentKind::ClaudeDesktop.id()) {
            return HashMap::new();
        }
        self.unresolved_turns
            .iter()
            .filter_map(|alias| {
                self.observed_model(alias)
                    .map(|name| (alias.clone(), name.to_owned()))
            })
            .collect()
    }

    // 只在当前采集器内复用相同来源。完整键比较保证并发、路由变更及跨日记录互不串用。
    fn source(&mut self, e: &Event) -> Arc<RequestSource> {
        let meta = &e.telemetry.request;
        let requested = match e.agent {
            AgentKind::ClaudeCode
            | AgentKind::ClaudeDesktop
            | AgentKind::QoderCn
            | AgentKind::Pi
            | AgentKind::Dsh => meta.requested.clone(),
            _ => meta
                .requested
                .clone()
                .or_else(|| (!e.model.is_empty()).then(|| e.model.clone())),
        };
        let source = RequestSource {
            day: crate::monitor::local_date(e.ts).to_string(),
            agent: e.agent.id().to_owned(),
            session: e.session_id.clone(),
            project: e.project.clone(),
            model: e.model.clone(),
            reference_model: e.telemetry.reference_model.clone(),
            requested,
            actual: meta.actual.clone(),
            display_model: e.telemetry.display_model.clone(),
            provider: e.telemetry.provider.clone(),
            effort: meta.effort.clone(),
        };
        if let Some(existing) = self.sources.get(&source) {
            return Arc::clone(existing);
        }
        let shared = Arc::new(source);
        self.sources.insert(Arc::clone(&shared));
        shared
    }

    /// 以追加时的物理下标关联近期事件，切换展示范围后仍然有效。
    pub(super) fn record(&mut self, e: &Event) -> Option<usize> {
        if e.usage.messages == 0 && !e.error {
            return None;
        }
        if e.agent == AgentKind::ClaudeDesktop {
            self.observe_claude_route(e);
        }
        let index = self.rows.len();
        let row = Request::from_event(e, index, self.source(e));
        // 只有 Claude 的分段响应需要在后续写入时按原始键补齐结束时间。
        if matches!(e.agent, AgentKind::ClaudeCode | AgentKind::ClaudeDesktop) {
            if let Some(key) = e.key {
                self.keys.insert((e.agent, key), index);
            }
        }
        self.sessions
            .entry(e.agent.id())
            .or_default()
            .insert(e.session_id.clone());
        let day = self
            .days
            .entry((row.day.clone(), e.agent.id()))
            .or_default();
        day.records += 1;
        day.sessions.insert(e.session_id.clone());
        if e.usage.messages > 0 {
            day.usage.add(&row.usage);
        }
        // 使用永久下标，只补查仍可能写入客户端日志的 Codex 请求。
        if e.agent == AgentKind::Codex
            && row.duration_ms.is_some()
            && row.end.is_some_and(|end| end > row.time_ms)
        {
            if let Some(turn) = &e.telemetry.request.turn {
                self.pending_codex.push((index, turn.clone()));
            }
        }
        self.rows.push(row);
        self.index_visible(index);
        Some(index)
    }

    pub fn has_session(&self, agent: AgentKind, id: &str) -> bool {
        self.sessions
            .get(agent.id())
            .is_some_and(|sessions| sessions.contains(id))
    }

    pub fn daily(&self) -> Vec<DailyUsage> {
        self.days
            .iter()
            .filter(|((_, agent), _)| self.includes(agent))
            .map(|((day, agent), totals)| DailyUsage {
                day: day.clone(),
                agent: agent.to_string(),
                usage: totals.usage.clone(),
                sessions: totals.sessions.len(),
                records: totals.records,
            })
            .collect()
    }

    pub fn len(&self) -> usize {
        self.visible.len()
    }

    pub fn batch(&self, start: usize, end: usize) -> Vec<Request> {
        let end = end.min(self.len()).min(start.saturating_add(2000));
        self.visible
            .get(start..end)
            .unwrap_or_default()
            .iter()
            .map(|&index| self.rows[index].clone())
            .collect()
    }

    pub fn extend_claude(&mut self, agent: AgentKind, key: u64, end: i64) {
        let Some(&index) = self.keys.get(&(agent, key)) else {
            return;
        };
        let row = &mut self.rows[index];
        if row.estimated && row.end.is_some_and(|old| end > old) {
            if let Some(duration) = estimate(Some(row.time_ms), Some(end)) {
                row.end = Some(end);
                row.duration_ms = Some(duration);
                row.speed = row.output_speed();
                self.cached = None;
                self.revision = self.revision.wrapping_add(1);
            }
        }
    }

    /// 查找已去重的响应，支持没有原生响应标识的本地记录。
    pub(super) fn for_event(&self, event: &super::RecentEvent) -> Option<&Request> {
        self.rows.get(event.request_index?)
    }

    pub fn latest(&self) -> Vec<Request> {
        self.latest
            .iter()
            .rev()
            .map(|&(_, index)| self.rows[index].clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_source_keeps_request_specific_data_and_flat_payload() {
        let mut history = History::default();
        let mut event = Event {
            ts: 1_800_000_000,
            agent: AgentKind::Codex,
            session_id: "one".into(),
            model: "model".into(),
            project: None,
            usage: Usage {
                messages: 1,
                ..Default::default()
            },
            telemetry: Default::default(),
            error: false,
            latency_ms: None,
            key: None,
        };
        history.record(&event);
        event.telemetry.request.sent = Some("routed".into());
        event.usage.output = 17;
        history.record(&event);
        event.telemetry.provider = Some("other".into());
        history.record(&event);
        event.ts += 86_400;
        history.record(&event);
        let rows = &history.rows;
        assert!(Arc::ptr_eq(&rows[0].source, &rows[1].source));
        assert_eq!(rows[0].sent, None);
        assert_eq!(rows[0].usage.output, 0);
        assert_eq!(rows[2].provider.as_deref(), Some("other"));
        assert_ne!(rows[2].day, rows[3].day);
        let json = serde_json::to_value(&rows[1]).unwrap();
        assert_eq!(json["session"], "one");
        assert_eq!(json["model"], "model");
        assert_eq!(json["sent"], "routed");
        assert!(json.get("source").is_none());
        let restored: Request = serde_json::from_value(json).unwrap();
        assert_eq!(restored.usage.output, 17);
        assert_eq!(restored.source, rows[1].source);

        event.error = true;
        event.usage = Usage::default();
        history.record(&event);
        let daily = history.daily();
        assert_eq!(daily[1].records, 2);
        assert_eq!(daily[1].sessions, 1);
        assert_eq!(daily[1].usage.output, 17);
    }
}
