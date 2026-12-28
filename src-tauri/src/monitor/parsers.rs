//! 各 Agent 会话日志的解析器。
//!
//! 只读元数据（model / usage / timestamp / sessionId / cwd），不保存消息正文。
//! 字段口径按本机真实日志核对：
//! - Claude Code：`type:"assistant"` 的 `message.usage`，按 `message.id` 去重；
//! - Codex：顶层 `type:"token_usage_record"` 的 `payload.usage` 按响应去重，旧版从 token_count 提取单次值或累计差值；
//! - Pi CLI：`type:"message"` 且 `role:"assistant"` 的 `message.usage`，按 `responseId` 去重；
//! - Pi Desktop：`type:"message"` 的 `meta.usage`（及 `type:"compaction"` 的 `usage.desktopUsage`），按 `operationId` 去重；
//! - DSH：zstd 压缩 JSONL 里的 `type:"assistant/message"`，`data.usage`，按 `(turn, step)` 去重；
//! - MiniMax Code：SQLite 行由 `sqlite.rs` 解析，这里只保留进程识别。

use std::collections::hash_map::DefaultHasher;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};

use serde_json::Value;

use crate::monitor::pricing::{PriceIssue, Service};
use crate::monitor::requests::{label, millis, CodexState, Metadata};
use crate::monitor::Usage;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentKind {
    ClaudeCode,
    ClaudeDesktop,
    Codex,
    Cursor,
    Kimi,
    Gemini,
    Pi,
    PiDesktop,
    MiniMax,
    Dsh,
    Antigravity,
    Copilot,
    QoderCn,
    T3,
    XiaomiMiMo,
}

impl AgentKind {
    pub const ALL: [AgentKind; 15] = [
        AgentKind::ClaudeCode,
        AgentKind::ClaudeDesktop,
        AgentKind::Codex,
        AgentKind::Cursor,
        AgentKind::Kimi,
        AgentKind::Gemini,
        AgentKind::Pi,
        AgentKind::PiDesktop,
        AgentKind::MiniMax,
        AgentKind::Dsh,
        AgentKind::Antigravity,
        AgentKind::Copilot,
        AgentKind::QoderCn,
        AgentKind::T3,
        AgentKind::XiaomiMiMo,
    ];

    pub fn id(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "claude-code",
            AgentKind::ClaudeDesktop => "claude-desktop",
            AgentKind::Codex => "codex",
            AgentKind::Cursor => "cursor",
            AgentKind::Kimi => "kimi",
            AgentKind::Gemini => "gemini",
            AgentKind::Pi => "pi",
            AgentKind::PiDesktop => "pi-desktop",
            AgentKind::MiniMax => "minimax",
            AgentKind::Dsh => "dsh",
            AgentKind::Antigravity => "antigravity",
            AgentKind::Copilot => "copilot",
            AgentKind::QoderCn => "qoder-cn",
            AgentKind::T3 => "t3",
            AgentKind::XiaomiMiMo => "mimocode",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "Claude Code",
            AgentKind::ClaudeDesktop => "Claude Desktop",
            AgentKind::Codex => "Codex",
            AgentKind::Cursor => "Cursor",
            AgentKind::Kimi => "Kimi Code",
            AgentKind::Gemini => "Gemini CLI",
            AgentKind::Pi => "Pi",
            AgentKind::PiDesktop => "Pi Desktop",
            AgentKind::MiniMax => "MiniMax Code",
            AgentKind::Dsh => "DeepSeek Harness",
            AgentKind::Antigravity => "Antigravity",
            AgentKind::Copilot => "GitHub Copilot",
            AgentKind::QoderCn => "Qoder CN",
            AgentKind::T3 => "T3 Code",
            AgentKind::XiaomiMiMo => "Xiaomi MiMo",
        }
    }

    /// 进程名（已小写、不带 `.exe`）。
    pub fn process_names(self) -> &'static [&'static str] {
        match self {
            AgentKind::ClaudeCode => &["claude"],
            AgentKind::ClaudeDesktop => &["claude-desktop"],
            AgentKind::Codex => &["codex"],
            AgentKind::Cursor => &["cursor"],
            AgentKind::Kimi => &["kimi", "kimi-code"],
            AgentKind::Gemini => &["gemini"],
            AgentKind::Pi => &["pi"],
            AgentKind::PiDesktop => &["pi-desktop", "pi-desktop-host-core"],
            AgentKind::MiniMax => &["minimax code"],
            AgentKind::Dsh => &["deepseek harness"],
            AgentKind::Antigravity => &[
                "antigravity",
                "agy",
                "agy-desktop-helper",
                "agy-desktop-rtc",
                "language_server",
            ],
            AgentKind::Copilot => &["copilot", "copilot-runtime", "github copilot"],
            AgentKind::QoderCn => &["qoder cn", "qodercli"],
            AgentKind::T3 => &["t3 code", "t3 code (beta)", "t3code"],
            AgentKind::XiaomiMiMo => &["xiaomi mimo"],
        }
    }

    /// Electron 应用会有多个同名子进程，进程数按 1 个实例计。
    pub fn electron(self) -> bool {
        matches!(
            self,
            AgentKind::ClaudeDesktop
                | AgentKind::PiDesktop
                | AgentKind::MiniMax
                | AgentKind::Antigravity
                | AgentKind::Cursor
                | AgentKind::QoderCn
                | AgentKind::T3
                | AgentKind::XiaomiMiMo
        )
    }

    /// 是否有 token 用量解析器（T3 / Xiaomi MiMo 目前只有进程识别）。
    pub fn has_usage_parser(self) -> bool {
        !matches!(self, AgentKind::T3 | AgentKind::XiaomiMiMo)
    }

    /// 结合进程名、可执行文件名与完整路径匹配；同名进程（Claude Desktop 与 Claude Code
    /// 都叫 `claude.exe`、Antigravity 的 `language_server.exe`）靠路径区分。
    pub fn matches_process(
        self,
        name: &str,
        exe_stem: Option<&str>,
        exe_path: Option<&str>,
    ) -> bool {
        let hit = |n: &str| name == n || exe_stem == Some(n);
        let path = exe_path.unwrap_or("").to_ascii_lowercase();
        match self {
            AgentKind::ClaudeCode | AgentKind::ClaudeDesktop => {
                if !hit("claude") && !hit("claude-desktop") {
                    return false;
                }
                let path = path.replace('\\', "/");
                let desktop = hit("claude-desktop")
                    || path.contains("/windowsapps/")
                    || path.contains("/anthropicclaude/app-")
                    || path.contains("/claude/app-")
                    || path.ends_with("/claude.app/contents/macos/claude");
                desktop == (self == AgentKind::ClaudeDesktop)
            }
            AgentKind::Antigravity => {
                hit("antigravity")
                    || hit("agy")
                    || hit("agy-desktop-helper")
                    || hit("agy-desktop-rtc")
                    || (hit("language_server") && path.contains("antigravity"))
            }
            AgentKind::Copilot => hit("copilot") || hit("copilot-runtime") || hit("github copilot"),
            _ => self.process_names().iter().any(|n| hit(n)),
        }
    }
}

/// 最近一次可观察到的会话活动，由日志事件驱动。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Activity {
    #[default]
    Active,
    Working,
    Tool,
    Waiting,
    Completed,
    Interrupted,
    Retry,
    Limited,
    Timeout,
    Error,
    Quiet,
    Idle,
}

/// 日志直接报告的性能和状态，缺失时保留空值。
#[derive(Debug, Default, Clone)]
pub struct Telemetry {
    pub(crate) turn_summary: bool,
    pub(crate) code_summary: bool,
    /// 长时写入是总写入量中的一部分，Claude 为 1 小时，OpenAI 为 12 小时。
    pub(crate) long_write: u64,
    pub(crate) service: Service,
    pub(crate) price_issue: Option<PriceIssue>,
    pub(crate) reference_model: Option<String>,
    pub(crate) rate: Option<super::pricing::Rate>,
    pub(crate) request: Metadata,
    /// 客户端提供的可读名称（含推理档位）和本次请求的上下文估计。
    pub(crate) display_model: Option<String>,
    pub(crate) context: Option<crate::monitor::ContextUsage>,
    pub activity: Activity,
    pub provider: Option<String>,
    pub first_token_ms: Option<u64>,
    pub turn_ms: Option<u64>,
    pub success: Option<bool>,
}

/// 一条解析出来的用量、状态或错误事件。
#[derive(Debug, Clone)]
pub struct Event {
    pub ts: i64,
    pub agent: AgentKind,
    pub session_id: String,
    pub model: String,
    pub project: Option<String>,
    pub usage: Usage,
    pub telemetry: Telemetry,
    pub error: bool,
    pub latency_ms: Option<u64>,
    /// 全局去重键（同一事件可能来自多个文件或 JSONL + SQLite 两个来源）。
    pub key: Option<u64>,
}

/// 一个文件在解析过程中需要记住的跨行状态。
#[derive(Debug, Default)]
pub struct ParseState {
    pub(crate) codex: CodexState,
    codex_service: Service,
    context_at_ms: i64,
    pub(crate) context: Option<crate::monitor::ContextUsage>,
    // Desktop 的 Code 模式与命令行共用项目日志，只有部分行带入口标记。
    pub(crate) claude_source: Option<AgentKind>,
    pub(crate) claude_updates: Vec<(u64, i64)>,
    pub(crate) claude_request: Option<(String, i64, Option<String>)>,
    pub seen: HashSet<u64>,
    pub project: Option<String>,
    pub model_hint: Option<String>,
    pub provider: Option<String>,
    pub session_id: Option<String>,
    pub errors: u64,
}

/// 快速预筛：明显不含目标类型的行不交给 JSON 解析。
pub fn interested(kind: AgentKind, line: &str) -> bool {
    match kind {
        AgentKind::ClaudeCode | AgentKind::QoderCn => {
            line.contains("\"assistant\"")
                || line.contains("\"system\"")
                || line.contains("\"user\"")
                || line.contains("\"call-started\"")
                || line.contains("\"api-request-route\"")
                || line.contains("\"api-request\"")
                || line.contains("\"entrypoint\"")
        }
        AgentKind::Codex => {
            line.contains("token_usage_record")
                || line.contains("event_msg")
                || line.contains("response_item")
                || line.contains("turn_context")
                || line.contains("session_meta")
        }
        AgentKind::Pi => {
            line.contains("\"message\"")
                || line.contains("\"session\"")
                || line.contains("model_change")
        }
        AgentKind::PiDesktop => {
            line.contains("\"sessionId\"")
                || line.contains("\"compaction\"")
                || line.contains("\"role\":\"assistant\"")
                || line.contains("\"usage\"")
        }
        AgentKind::Dsh => {
            line.contains("assistant/message")
                || line.contains("request/header")
                || line.contains("model/selection")
                || line.contains("\"type\":\"session\"")
        }
        AgentKind::ClaudeDesktop => line.contains("\"origin\""),
        AgentKind::Antigravity => {
            line.contains("\"input_tokens\"")
                || line.contains("\"output_tokens\"")
                || line.contains("\"type\":\"ERROR_MESSAGE\"")
        }
        AgentKind::Copilot => {
            line.contains("session.")
                || line.contains("subagent.")
                || line.contains("tool.execution_")
                || line.contains("permission.")
        }
        AgentKind::Cursor
        | AgentKind::Kimi
        | AgentKind::Gemini
        | AgentKind::MiniMax
        | AgentKind::T3
        | AgentKind::XiaomiMiMo => false,
    }
}

pub fn parse_value(
    kind: AgentKind,
    value: &Value,
    state: &mut ParseState,
    session_fallback: &str,
    fallback_ts: i64,
) -> Option<Event> {
    parse_events(kind, value, state, session_fallback, fallback_ts)
        .into_iter()
        .next()
}

/// 一行 JSON 可能产出多条事件（例如 Claude Desktop 的一条记录里含多个模型）。
pub fn parse_events(
    kind: AgentKind,
    value: &Value,
    state: &mut ParseState,
    session_fallback: &str,
    fallback_ts: i64,
) -> Vec<Event> {
    match kind {
        AgentKind::ClaudeCode | AgentKind::QoderCn => {
            if kind == AgentKind::ClaudeCode {
                if let Some(entry) = value["entrypoint"].as_str().filter(|v| !v.is_empty()) {
                    state.claude_source = Some(
                        if entry == "claude-desktop" || entry.starts_with("claude-desktop-") {
                            AgentKind::ClaudeDesktop
                        } else {
                            AgentKind::ClaudeCode
                        },
                    );
                }
            }
            // Qoder CN 的 JSONL 与 Claude 兼容；仅计入公开了用量的响应。
            let Some(mut row) = parse_claude(value, state, session_fallback, fallback_ts) else {
                return vec![];
            };
            row.agent = state.claude_source.unwrap_or(kind);
            if kind == AgentKind::QoderCn && row.usage.messages > 0 && row.usage.total_tokens() == 0
            {
                return vec![];
            }
            vec![row]
        }
        AgentKind::ClaudeDesktop => {
            parse_claude_desktop(value, state, session_fallback, fallback_ts)
        }
        AgentKind::Codex => parse_codex(value, state, session_fallback, fallback_ts)
            .into_iter()
            .collect(),
        AgentKind::Pi => parse_pi(value, state, session_fallback, fallback_ts)
            .into_iter()
            .collect(),
        AgentKind::PiDesktop => parse_pi_desktop(value, state, session_fallback, fallback_ts)
            .into_iter()
            .collect(),
        AgentKind::Dsh => parse_dsh(value, state, session_fallback, fallback_ts)
            .into_iter()
            .collect(),
        AgentKind::Antigravity => parse_antigravity(value, state, session_fallback, fallback_ts)
            .into_iter()
            .collect(),
        AgentKind::Copilot => parse_copilot(value, state, session_fallback, fallback_ts)
            .into_iter()
            .collect(),
        AgentKind::Cursor
        | AgentKind::Kimi
        | AgentKind::Gemini
        | AgentKind::MiniMax
        | AgentKind::T3
        | AgentKind::XiaomiMiMo => Vec::new(),
    }
}

pub(crate) fn hash_id(id: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish()
}

fn session_of(state: &ParseState, fallback: &str) -> String {
    state
        .session_id
        .clone()
        .unwrap_or_else(|| fallback.to_string())
}

fn parse_ts(value: Option<&Value>) -> Option<i64> {
    let text = value?.as_str()?;
    time::OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339)
        .ok()
        .map(|t| t.unix_timestamp())
}

/// 解析毫秒/秒整数时间戳或 RFC3339 字符串。
fn parse_time_value(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    if let Some(number) = value.as_i64() {
        return Some(if number > 1_000_000_000_000 {
            number / 1000
        } else {
            number
        });
    }
    parse_ts(Some(value))
}

pub(crate) fn basename(path: &str) -> Option<String> {
    let trimmed = path.trim_end_matches(['/', '\\']);
    let name = trimmed.rsplit(['/', '\\']).next()?.trim();
    (!name.is_empty()).then(|| name.to_string())
}

fn u64_at(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or(0)
}

fn event(
    ts: i64,
    agent: AgentKind,
    state: &ParseState,
    session_fallback: &str,
    model: &str,
    usage: Usage,
    error: bool,
) -> Event {
    Event {
        ts,
        agent,
        session_id: session_of(state, session_fallback),
        model: model.to_string(),
        project: state.project.clone(),
        usage,
        telemetry: Telemetry {
            activity: if error {
                Activity::Error
            } else {
                Activity::Active
            },
            provider: state.provider.clone(),
            success: error.then_some(false),
            ..Default::default()
        },
        error,
        latency_ms: None,
        key: None,
    }
}

// 只接受渠道标识符，避免将 URL、查询参数或凭据带入快照。
fn provider(value: Option<&Value>) -> Option<String> {
    provider_id(value?.as_str()?)
}

fn provider_id(name: &str) -> Option<String> {
    let name = name.trim();
    (!name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-./".contains(&b)))
    .then(|| name.to_ascii_lowercase())
}

impl Event {
    /// 从响应模型和本地路由字段确定计费身份。显式渠道优先，缺失时才用模型路径前缀。
    pub(super) fn prepare_usage(&mut self) {
        let meta = &mut self.telemetry;
        let raw = meta.request.actual.as_deref().unwrap_or(&self.model).trim();
        // 反重力同一 Gemini Neon 档位偶有内部响应后缀。保留原始返回值给明细，
        // 只有客户端型号和返回标识同时匹配时才归入对应的公开计费型号。
        let mut model = match (self.agent, self.model.as_str(), raw) {
            (AgentKind::Antigravity, "gemini-4-neon-medium", "gemini-4-neon-h") => "gemini-4-neon",
            _ => raw,
        };
        meta.provider = meta.provider.as_deref().and_then(provider_id);
        if let Some((prefix, name)) = raw.rsplit_once('/') {
            if let Some(source) = provider_id(prefix).filter(|_| !name.is_empty()) {
                meta.provider.get_or_insert(source);
                model = name;
            }
        }
        self.model = super::pricing::model_id(model);
        if self.usage.messages > 0 {
            meta.long_write = meta.long_write.min(self.usage.cache_write);
            let quote = super::pricing::quote(
                &self.model,
                &self.usage,
                self.ts,
                meta.service,
                meta.turn_summary,
            );
            meta.rate = quote.ok();
            meta.price_issue = quote.err();
            self.usage.cost = meta
                .rate
                .map(|rate| rate.cost(&self.usage, meta.long_write));
        }
    }
}

// 优先响应内的服务档位，其次读取用量明细和请求记录。缺失字段不跨轮次继承。
fn service_tier(values: &[&Value], fallback: Service) -> Service {
    values
        .iter()
        .find_map(|v| {
            v.as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("auto"))
        })
        .map(Service::from_log)
        .unwrap_or(fallback)
}

fn activity_event(
    agent: AgentKind,
    state: &ParseState,
    fallback: &str,
    ts: i64,
    activity: Activity,
) -> Event {
    let error = matches!(
        activity,
        Activity::Timeout | Activity::Limited | Activity::Retry | Activity::Error
    );
    let mut record = event(
        ts,
        agent,
        state,
        fallback,
        state.model_hint.as_deref().unwrap_or(""),
        Usage::default(),
        error,
    );
    record.telemetry.activity = activity;
    record.telemetry.success = None;
    record
}

fn parse_claude(
    value: &Value,
    state: &mut ParseState,
    session_fallback: &str,
    fallback_ts: i64,
) -> Option<Event> {
    if let Some(cwd) = value.get("cwd").and_then(Value::as_str) {
        state.project = basename(cwd);
    }
    if let Some(session) = value.get("sessionId").and_then(Value::as_str) {
        state.session_id = Some(session.to_string());
    }
    let ts = parse_ts(value.get("timestamp")).unwrap_or(fallback_ts);
    match value.get("type").and_then(Value::as_str).unwrap_or("") {
        "api-request" => {
            state.claude_request = label(&value["id"])
                .zip(millis(&value["timestamp"]))
                .map(|(id, ts)| (id, ts, label(&value["params"]["model"])));
            Some(activity_event(
                AgentKind::ClaudeCode,
                state,
                session_fallback,
                ts,
                Activity::Working,
            ))
        }
        "api-request-route" => {
            state.provider = provider(value.get("provider"));
            None
        }
        "call-started" => {
            let activity = match value.get("name").and_then(Value::as_str) {
                Some("AskUserQuestion" | "ExitPlanMode") => Activity::Waiting,
                _ => Activity::Tool,
            };
            Some(activity_event(
                AgentKind::ClaudeCode,
                state,
                session_fallback,
                ts,
                activity,
            ))
        }
        "user" => Some(activity_event(
            AgentKind::ClaudeCode,
            state,
            session_fallback,
            ts,
            Activity::Working,
        )),
        "assistant" => {
            let message = value.get("message")?;
            let model = message.get("model").and_then(Value::as_str).unwrap_or("");
            let is_error = value
                .get("isApiErrorMessage")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if is_error {
                let mut out = event(
                    ts,
                    AgentKind::ClaudeCode,
                    state,
                    session_fallback,
                    model,
                    Usage::default(),
                    true,
                );
                out.telemetry.request.requested = label(&value["requestedModel"]);
                if let Some(id) = value["uuid"].as_str() {
                    out.key = Some(hash_id(&format!("claude-error:{}:{id}", out.session_id)));
                }
                return Some(out);
            }
            // <synthetic> 是 Claude Code 自己生成的占位消息，不算模型用量。
            if model.is_empty() || model == "<synthetic>" {
                return None;
            }
            state.model_hint = Some(model.to_owned());
            let id = message
                .get("id")
                .and_then(Value::as_str)
                .or_else(|| value.get("uuid").and_then(Value::as_str))?;
            let usage_value = message.get("usage")?;
            if !state.seen.insert(hash_id(id)) {
                return None;
            }
            let creation = &usage_value["cache_creation"];
            let long_write = u64_at(creation, "ephemeral_1h_input_tokens");
            let short_write = u64_at(creation, "ephemeral_5m_input_tokens");
            let usage = Usage {
                input: u64_at(usage_value, "input_tokens"),
                output: u64_at(usage_value, "output_tokens"),
                cache_read: u64_at(usage_value, "cache_read_input_tokens"),
                cache_write: u64_at(usage_value, "cache_creation_input_tokens")
                    .max(short_write.saturating_add(long_write)),
                reasoning: usage_value
                    .pointer("/output_tokens_details/thinking_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                messages: 1,
                cost: None,
            };
            let sid = session_of(state, session_fallback);
            let mut out = event(
                ts,
                AgentKind::ClaudeCode,
                state,
                session_fallback,
                model,
                usage,
                false,
            );
            out.telemetry.long_write = long_write;
            out.telemetry.service = service_tier(
                &[&usage_value["speed"], &usage_value["service_tier"]],
                Service::Standard,
            );
            if let Some(source) =
                provider(message.get("provider")).or_else(|| provider(value.get("provider")))
            {
                out.telemetry.provider = Some(source);
            }
            out.telemetry.activity = match message.get("stop_reason").and_then(Value::as_str) {
                Some("tool_use") => Activity::Tool,
                Some("end_turn") => Activity::Completed,
                _ => Activity::Active,
            };
            let request = &mut out.telemetry.request;
            request.requested = label(&value["requestedModel"]);
            request.actual = label(&message["model"]);
            request.effort = label(&value["message"]["output_config"]["effort"])
                .or_else(|| label(&value["effort"]))
                .or_else(|| label(&value["perTurnEffort"]))
                .or_else(|| label(&value["output_config"]["effort"]));
            request.end = millis(&value["timestamp"]);
            if let Some((_, start, sent)) = state
                .claude_request
                .as_ref()
                .filter(|(id, _, _)| value["requestRef"].as_str() == Some(id.as_str()))
            {
                request.start = Some(*start);
                request.sent = sent.clone();
                let streaming = match message["content"][0]["type"].as_str() {
                    Some("thinking") => value["thinkingDurationMs"].as_i64(),
                    Some("tool_use") => value["toolInputStreamMs"].as_i64(),
                    _ => None,
                }
                .filter(|ms| *ms > 0);
                request.first = request
                    .end
                    .zip(streaming)
                    .and_then(|(end, ms)| end.checked_sub(ms));
            }
            out.telemetry.success = Some(true);
            out.latency_ms = value.get("durationMs").and_then(Value::as_u64);
            out.key = Some(hash_id(&format!("claude:{sid}:{id}")));
            Some(out)
        }
        "system" => {
            let retry_errors = value
                .get("retryErrors")
                .and_then(Value::as_array)
                .map(|items| !items.is_empty())
                .unwrap_or(false);
            let level_error = value.get("level").and_then(Value::as_str) == Some("error");
            let activity = match value.get("subtype").and_then(Value::as_str) {
                Some("turn_duration") => Activity::Completed,
                Some("permission_request") => Activity::Waiting,
                _ if value.pointer("/error/status").and_then(Value::as_u64) == Some(429) => {
                    Activity::Limited
                }
                Some("api_error") if value.get("retryInMs").is_some() => Activity::Retry,
                _ if retry_errors => Activity::Retry,
                _ if level_error => Activity::Error,
                _ => return None,
            };
            let mut out =
                activity_event(AgentKind::ClaudeCode, state, session_fallback, ts, activity);
            if activity == Activity::Completed {
                out.telemetry.turn_ms = value.get("durationMs").and_then(Value::as_u64);
            }
            Some(out)
        }
        _ => None,
    }
}

fn parse_codex(
    value: &Value,
    state: &mut ParseState,
    session_fallback: &str,
    fallback_ts: i64,
) -> Option<Event> {
    let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
    let payload = value.get("payload");
    state.codex.observe(value);
    let ts = parse_ts(value.get("timestamp")).unwrap_or(fallback_ts);
    match kind {
        "session_meta" => {
            state.codex_service = Service::Standard;
            state.provider = provider(payload.and_then(|p| p.get("model_provider")));
            if let Some(cwd) = payload.and_then(|p| p.get("cwd")).and_then(Value::as_str) {
                state.project = basename(cwd);
            }
            if let Some(id) = payload.and_then(|p| p.get("id")).and_then(Value::as_str) {
                if state.session_id.as_deref() != Some(id) {
                    state.context = None;
                    state.context_at_ms = 0;
                }
                state.session_id = Some(id.to_string());
            }
            None
        }
        "turn_context" => {
            state.codex_service =
                service_tier(&[&value["payload"]["service_tier"]], Service::Standard);
            if let Some(cwd) = payload.and_then(|p| p.get("cwd")).and_then(Value::as_str) {
                state.project = basename(cwd);
            }
            if let Some(model) = payload.and_then(|p| p.get("model")).and_then(Value::as_str) {
                if state.model_hint.as_deref().is_some_and(|old| old != model) {
                    state.context = None;
                }
                state.model_hint = Some(model.to_string());
            }
            if let Some(source) = provider(value["payload"].get("model_provider")) {
                state.provider = Some(source);
            }
            None
        }
        "token_usage_record" => {
            let payload = payload?;
            if let Some(session) = payload.get("session_id").and_then(Value::as_str) {
                if state
                    .session_id
                    .as_deref()
                    .is_some_and(|current| current != session)
                {
                    state.context = None;
                    state.context_at_ms = 0;
                    state.model_hint = None;
                    state.codex_service = Service::Standard;
                    state.codex = Default::default();
                }
                state.session_id = Some(session.to_string());
            }
            let model = label(&payload["response"]["model"])
                .or_else(|| label(&payload["actual_model"]))
                .or_else(|| label(&payload["model"]))
                .or_else(|| label(&payload["sent_model"]))
                .or_else(|| state.model_hint.clone())
                .unwrap_or_else(|| "未知模型".to_owned());
            let response_id = payload
                .get("response_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let usage_value = payload.get("usage")?;
            let (usage, long_write) = CodexState::response_usage(usage_value);
            let sid = session_of(state, session_fallback);
            let dedupe = if !response_id.is_empty() {
                response_id.to_string()
            } else if let Some(ordinal) = value.get("ordinal").and_then(Value::as_u64) {
                format!("ordinal:{ordinal}")
            } else {
                // 无响应 ID 时不能只用秒和型号，同秒可能有多次不同的响应。
                let at =
                    super::requests::millis(&value["timestamp"]).unwrap_or(ts.saturating_mul(1000));
                format!(
                    "{at}:{model}:{}:{}:{}:{}:{}:{}",
                    payload["turn_id"],
                    usage.input,
                    usage.output,
                    usage.cache_read,
                    usage.cache_write,
                    usage.reasoning
                )
            };
            let key = hash_id(&format!("codex:{sid}:{dedupe}"));
            if !state.seen.insert(key) {
                // 重放旧行时仍须配对紧随其后的 token_count，避免把镜像记录算成新响应。
                state.codex.confirm_record();
                return None;
            }
            let mut out = event(
                ts,
                AgentKind::Codex,
                state,
                session_fallback,
                &model,
                usage,
                false,
            );
            out.telemetry.request = state.codex.finish(value, true);
            out.telemetry.long_write = long_write;
            out.telemetry.service = service_tier(
                &[
                    &payload["response"]["service_tier"],
                    &usage_value["speed"],
                    &usage_value["service_tier"],
                    &payload["service_tier"],
                ],
                state.codex_service,
            );
            let request = &mut out.telemetry.request;
            request.requested = label(&payload["requested_model"])
                .or_else(|| request.requested.take())
                .or_else(|| label(&payload["model"]));
            if let Some(source) = provider(payload["response"].get("model_provider"))
                .or_else(|| provider(payload.get("model_provider")))
            {
                out.telemetry.provider = Some(source);
            }
            out.latency_ms = payload["duration_ms"].as_u64();
            out.telemetry.first_token_ms = payload["time_to_first_token_ms"].as_u64();
            state.model_hint = Some(model);
            out.key = Some(key);
            Some(out)
        }
        "event_msg" | "response_item" => {
            let data = payload?;
            if data["type"] == "context_compacted" {
                let stamp =
                    super::requests::millis(&value["timestamp"]).unwrap_or(ts.saturating_mul(1000));
                if stamp >= state.context_at_ms {
                    state.context = None;
                    state.context_at_ms = stamp;
                }
                return None;
            }
            if data["type"] == "token_count" {
                // 新版在用量记录后另写上下文窗口。即使本次用量已去重，也要读取窗口。
                let info = &data["info"];
                let last = &info["last_token_usage"];
                let stamp =
                    super::requests::millis(&value["timestamp"]).unwrap_or(ts.saturating_mul(1000));
                if last.is_object() && stamp >= state.context_at_ms {
                    state.context_at_ms = stamp;
                    let used = last["total_tokens"].as_u64().unwrap_or_else(|| {
                        u64_at(last, "input_tokens").saturating_add(u64_at(last, "output_tokens"))
                    });
                    let limit = u64_at(info, "model_context_window");
                    state.context = (limit > 0 && used > 0)
                        .then_some(crate::monitor::ContextUsage { used, limit });
                }
                let (usage, long_write, mut meta) = state.codex.legacy(value)?;
                meta.actual = meta
                    .actual
                    .or_else(|| label(&info["actual_model"]))
                    .or_else(|| label(&info["response"]["model"]))
                    .or_else(|| label(&last["model"]));
                meta.sent = meta.sent.or_else(|| label(&info["sent_model"]));
                let model = meta
                    .actual
                    .as_deref()
                    .or_else(|| info["model"].as_str().filter(|s| !s.is_empty()))
                    .or(meta.sent.as_deref())
                    .or(state.model_hint.as_deref())
                    .unwrap_or("未知模型");
                let mut out = event(
                    ts,
                    AgentKind::Codex,
                    state,
                    session_fallback,
                    model,
                    usage,
                    false,
                );
                out.key = Some(hash_id(&format!(
                    "codex-count:{}:{}:{}:{}:{}:{}:{}",
                    out.session_id,
                    value["timestamp"],
                    out.usage.input,
                    out.usage.output,
                    out.usage.cache_read,
                    out.usage.cache_write,
                    info["total_token_usage"]["total_tokens"]
                )));
                out.telemetry.request = meta;
                out.telemetry.long_write = long_write;
                out.telemetry.service = service_tier(
                    &[
                        &info["response"]["service_tier"],
                        &last["speed"],
                        &last["service_tier"],
                        &info["service_tier"],
                        &data["service_tier"],
                    ],
                    state.codex_service,
                );
                if let Some(source) = provider(info.get("model_provider"))
                    .or_else(|| provider(data.get("model_provider")))
                {
                    out.telemetry.provider = Some(source);
                }
                return Some(out);
            }
            let activity = match data.get("type")?.as_str()? {
                "task_started"
                | "turn_started"
                | "function_call_output"
                | "custom_tool_call_output"
                | "exec_command_end"
                | "mcp_tool_call_end" => Activity::Working,
                "function_call"
                    if data.get("name").and_then(Value::as_str) == Some("request_user_input") =>
                {
                    Activity::Waiting
                }
                "function_call"
                | "custom_tool_call"
                | "exec_command_begin"
                | "mcp_tool_call_begin" => Activity::Tool,
                "request_user_input" | "exec_approval_request" | "apply_patch_approval_request" => {
                    Activity::Waiting
                }
                "task_complete" | "turn_complete" => Activity::Completed,
                "turn_aborted" => Activity::Interrupted,
                "stream_error" => Activity::Retry,
                "error" => match data.get("code").and_then(Value::as_str) {
                    Some("rate_limit_exceeded" | "429") => Activity::Limited,
                    Some("timeout" | "request_timeout") => Activity::Timeout,
                    _ => Activity::Error,
                },
                name if name.contains("error") => Activity::Error,
                _ => return None,
            };
            let mut out = activity_event(AgentKind::Codex, state, session_fallback, ts, activity);
            if out.error {
                if matches!(data["type"].as_str(), Some("stream_error" | "error")) {
                    out.telemetry.request = state.codex.failure(value);
                    out.key = Some(hash_id(&format!(
                        "codex-error:{}:{}:{}",
                        out.session_id, value["timestamp"], data["type"]
                    )));
                }
                out.telemetry.request.status = data["status_code"]
                    .as_u64()
                    .or_else(|| data["code"].as_str()?.parse().ok())
                    .filter(|status| (400..=599).contains(status))
                    .map(|status| status as u16);
            }
            if activity == Activity::Completed {
                out.telemetry.first_token_ms =
                    data.get("time_to_first_token_ms").and_then(Value::as_u64);
                out.telemetry.turn_ms = data.get("duration_ms").and_then(Value::as_u64);
                if let Some(id) = data.get("turn_id").and_then(Value::as_str) {
                    out.key = Some(hash_id(&format!("codex-turn:{}:{id}", out.session_id)));
                }
            }
            Some(out)
        }
        _ => None,
    }
}

fn parse_pi(
    value: &Value,
    state: &mut ParseState,
    session_fallback: &str,
    fallback_ts: i64,
) -> Option<Event> {
    let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "session" => {
            if let Some(cwd) = value.get("cwd").and_then(Value::as_str) {
                state.project = basename(cwd);
            }
            if let Some(id) = value.get("id").and_then(Value::as_str) {
                state.session_id = Some(id.to_string());
            }
            None
        }
        "model_change" => {
            if let Some(model) = value.get("modelId").and_then(Value::as_str) {
                state.model_hint = Some(model.to_string());
            }
            None
        }
        "message" => {
            let message = value.get("message")?;
            if message.get("role").and_then(Value::as_str) != Some("assistant") {
                return None;
            }
            let usage_value = message.get("usage")?;
            if usage_value
                .as_object()
                .map(|o| o.is_empty())
                .unwrap_or(true)
            {
                return None;
            }
            let ts = parse_ts(value.get("timestamp"))
                .or_else(|| parse_time_value(message.get("timestamp")))
                .unwrap_or(fallback_ts);
            let model = message
                .get("model")
                .and_then(Value::as_str)
                .or(state.model_hint.as_deref())
                .unwrap_or("");
            if model.is_empty() {
                return None;
            }
            let response_id = message
                .get("responseId")
                .and_then(Value::as_str)
                .or_else(|| value.get("id").and_then(Value::as_str));
            let dedupe = match response_id {
                Some(id) if !id.is_empty() => id.to_string(),
                _ => format!("{ts}:{model}:{}", u64_at(usage_value, "totalTokens")),
            };
            if !state.seen.insert(hash_id(&dedupe)) {
                return None;
            }
            let stop = message
                .get("stopReason")
                .and_then(Value::as_str)
                .unwrap_or("");
            let is_error = matches!(stop, "error" | "timeout" | "rate_limit");
            let usage = Usage {
                input: u64_at(usage_value, "input"),
                output: u64_at(usage_value, "output"),
                cache_read: u64_at(usage_value, "cacheRead"),
                cache_write: u64_at(usage_value, "cacheWrite"),
                reasoning: u64_at(usage_value, "reasoning"),
                messages: 1,
                cost: None,
            };
            let latency_ms = message.get("durationMs").and_then(Value::as_u64);
            let sid = session_of(state, session_fallback);
            let mut out = event(
                ts,
                AgentKind::Pi,
                state,
                session_fallback,
                model,
                usage,
                is_error,
            );
            out.latency_ms = latency_ms;
            out.telemetry.provider = provider(message.get("provider"));
            out.telemetry.request.effort = label(&message["thinkingLevel"])
                .or_else(|| label(&message["reasoning_effort"]))
                .or_else(|| label(&message["reasoning"]["effort"]));
            out.telemetry.service = service_tier(
                &[
                    &message["usage"]["service_tier"],
                    &message["serviceTier"],
                    &message["service_tier"],
                ],
                Service::Standard,
            );
            out.telemetry.request.actual = label(&message["model"]);
            out.telemetry.request.requested = state.model_hint.clone();
            out.telemetry.first_token_ms = message["timeToFirstTokenMs"].as_u64();
            out.telemetry.activity = match stop {
                "toolUse" => Activity::Tool,
                "stop" => Activity::Completed,
                "aborted" => Activity::Interrupted,
                "timeout" => Activity::Timeout,
                "rate_limit" => Activity::Limited,
                _ if is_error => Activity::Error,
                _ => Activity::Active,
            };
            out.telemetry.success =
                (is_error || matches!(stop, "stop" | "toolUse")).then_some(!is_error);
            out.key = Some(hash_id(&format!("pi:{sid}:{dedupe}")));
            Some(out)
        }
        _ => None,
    }
}

pub(crate) fn desktop_telemetry(usage: &Value, stop: &str, error: bool) -> Telemetry {
    let activity = match stop {
        _ if error => Activity::Error,
        "toolUse" => Activity::Tool,
        "stop" => Activity::Completed,
        "aborted" => Activity::Interrupted,
        _ => Activity::Active,
    };
    Telemetry {
        turn_summary: false,
        activity,
        request: Metadata {
            effort: label(&usage["modelCall"]["thinkingLevel"])
                .or_else(|| label(&usage["thinkingLevel"]))
                .or_else(|| label(&usage["reasoningEffort"])),
            sent: label(&usage["modelId"]),
            actual: label(&usage["modelCall"]["modelId"]),
            ..Default::default()
        },
        service: service_tier(
            &[
                &usage["modelCall"]["serviceTier"],
                &usage["serviceTier"],
                &usage["service_tier"],
            ],
            Service::Standard,
        ),
        provider: provider(usage.get("providerId")),
        first_token_ms: usage
            .pointer("/modelCall/timeToFirstTokenMs")
            .and_then(Value::as_u64),
        success: (error || matches!(stop, "toolUse" | "stop")).then_some(!error),
        ..Default::default()
    }
}

fn parse_pi_desktop(
    value: &Value,
    state: &mut ParseState,
    session_fallback: &str,
    fallback_ts: i64,
) -> Option<Event> {
    let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "session" => {
            if let Some(id) = value.get("sessionId").and_then(Value::as_str) {
                state.session_id = Some(id.to_string());
            }
            None
        }
        "message" => {
            if value.get("role").and_then(Value::as_str) != Some("assistant") {
                return None;
            }
            let meta = value.get("meta")?;
            let usage_value = meta.get("usage")?;
            if usage_value
                .as_object()
                .map(|o| o.is_empty())
                .unwrap_or(true)
            {
                return None;
            }
            let sid = session_of(state, session_fallback);
            let operation_id = usage_value
                .get("operationId")
                .and_then(Value::as_str)
                .unwrap_or("");
            let message_id = value.get("id").and_then(Value::as_str).unwrap_or("");
            let dedupe = if !operation_id.is_empty() {
                format!("pi-desktop:{operation_id}")
            } else {
                format!("pi-desktop:{sid}:{message_id}")
            };
            if !state.seen.insert(hash_id(&dedupe)) {
                return None;
            }
            let model = usage_value
                .get("modelId")
                .and_then(Value::as_str)
                .or_else(|| meta.get("modelId").and_then(Value::as_str))
                .unwrap_or("");
            if model.is_empty() {
                return None;
            }
            // Desktop 的 createdAt 是流开始时刻，加上流式耗时得到完成时刻。
            let mut ts = parse_ts(value.get("createdAt")).unwrap_or(fallback_ts);
            let stream_ms = meta
                .get("modelStreamDurationMs")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            if stream_ms > 0 {
                ts += (stream_ms / 1000) as i64;
            }
            let usage = Usage {
                input: u64_at(usage_value, "inputTokens"),
                output: u64_at(usage_value, "outputTokens"),
                cache_read: u64_at(usage_value, "cacheReadTokens"),
                cache_write: u64_at(usage_value, "cacheWriteTokens"),
                reasoning: u64_at(usage_value, "reasoningTokens"),
                messages: 1,
                cost: None,
            };
            let stop = usage_value
                .pointer("/modelCall/stopReason")
                .and_then(Value::as_str)
                .unwrap_or("");
            let status = meta
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("complete");
            let is_error = matches!(status, "failed" | "error") || stop == "error";
            let latency_ms = usage_value
                .pointer("/modelCall/durationMs")
                .and_then(Value::as_u64)
                .or_else(|| meta.get("responseDurationMs").and_then(Value::as_u64));
            let mut out = event(
                ts,
                AgentKind::PiDesktop,
                state,
                session_fallback,
                model,
                usage,
                is_error,
            );
            out.latency_ms = latency_ms;
            out.telemetry = desktop_telemetry(usage_value, stop, is_error);
            out.key = Some(hash_id(&dedupe));
            Some(out)
        }
        "compaction" => {
            let desktop_usage = value.pointer("/usage/desktopUsage")?;
            let sid = session_of(state, session_fallback);
            let operation_id = desktop_usage
                .get("operationId")
                .and_then(Value::as_str)
                .unwrap_or("");
            let dedupe = if !operation_id.is_empty() {
                format!("pi-desktop:{operation_id}")
            } else {
                format!(
                    "pi-desktop:{sid}:compaction:{}",
                    value.get("createdAt").and_then(Value::as_str).unwrap_or("")
                )
            };
            if !state.seen.insert(hash_id(&dedupe)) {
                return None;
            }
            let model = desktop_usage
                .get("modelId")
                .and_then(Value::as_str)
                .or_else(|| value.get("modelId").and_then(Value::as_str))
                .unwrap_or("");
            if model.is_empty() {
                return None;
            }
            let ts = parse_ts(value.get("createdAt")).unwrap_or(fallback_ts);
            let usage = Usage {
                input: u64_at(desktop_usage, "inputTokens"),
                output: u64_at(desktop_usage, "outputTokens"),
                cache_read: u64_at(desktop_usage, "cacheReadTokens"),
                cache_write: u64_at(desktop_usage, "cacheWriteTokens"),
                reasoning: u64_at(desktop_usage, "reasoningTokens"),
                messages: 1,
                cost: None,
            };
            let mut out = event(
                ts,
                AgentKind::PiDesktop,
                state,
                session_fallback,
                model,
                usage,
                false,
            );
            out.key = Some(hash_id(&dedupe));
            Some(out)
        }
        _ => None,
    }
}

fn parse_dsh(
    value: &Value,
    state: &mut ParseState,
    session_fallback: &str,
    fallback_ts: i64,
) -> Option<Event> {
    let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "session" => {
            if let Some(id) = value.get("id").and_then(Value::as_str) {
                state.session_id = Some(id.to_string());
            }
            if let Some(cwd) = value.get("cwd").and_then(Value::as_str) {
                state.project = basename(cwd);
            }
            None
        }
        "request/header" => {
            if let Some(model) = value
                .pointer("/data/header/config/model")
                .and_then(Value::as_str)
            {
                state.model_hint = Some(model.to_string());
            }
            None
        }
        "model/selection" => {
            if let Some(model) = value.pointer("/data/model").and_then(Value::as_str) {
                state.model_hint = Some(model.to_string());
            }
            None
        }
        "assistant/message" => {
            let usage_value = value.pointer("/data/usage")?;
            let model = value
                .pointer("/data/message/source/model")
                .and_then(Value::as_str)
                .or(state.model_hint.as_deref())
                .unwrap_or("");
            if model.is_empty() {
                return None;
            }
            let sid = session_of(state, session_fallback);
            let turn = value.pointer("/data/turn").and_then(Value::as_i64);
            let step = value.pointer("/data/step").and_then(Value::as_i64);
            let message_id = value
                .pointer("/data/message/id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let dedupe = match (turn, step) {
                (Some(turn), Some(step)) => format!("dsh:{sid}:{turn}:{step}"),
                _ if !message_id.is_empty() => format!("dsh:{sid}:{message_id}"),
                _ => format!(
                    "dsh:{sid}:seq:{}",
                    value.get("seq").and_then(Value::as_i64).unwrap_or(-1)
                ),
            };
            if !state.seen.insert(hash_id(&dedupe)) {
                return None;
            }
            let ts = parse_time_value(value.get("time")).unwrap_or(fallback_ts);
            let usage = Usage {
                input: u64_at(usage_value, "inputTokens"),
                output: u64_at(usage_value, "outputTokens"),
                cache_read: u64_at(usage_value, "cacheReadTokens"),
                cache_write: u64_at(usage_value, "cacheWriteTokens"),
                reasoning: 0,
                messages: 1,
                cost: None,
            };
            let mut out = event(
                ts,
                AgentKind::Dsh,
                state,
                session_fallback,
                model,
                usage,
                false,
            );
            out.telemetry.request.requested = state.model_hint.clone();
            out.telemetry.request.actual = label(&value["data"]["message"]["source"]["model"]);
            out.key = Some(hash_id(&dedupe));
            Some(out)
        }
        _ => None,
    }
}

/// Claude Desktop 的轮次可能包含多个模型。Code 汇总待 CLI 明细回填后再决定是否采用。
fn parse_claude_desktop(
    value: &Value,
    state: &mut ParseState,
    session_fallback: &str,
    fallback_ts: i64,
) -> Vec<Event> {
    let origin = value.get("origin").and_then(Value::as_str).unwrap_or("");
    let surface = value.get("surface").and_then(Value::as_str).unwrap_or("");
    if origin != "turn" || !matches!(surface, "cowork" | "code") {
        return Vec::new();
    }
    let ts = parse_time_value(value.get("ts")).unwrap_or(fallback_ts);
    let session_id = value
        .get("sessionId")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| session_of(state, session_fallback));
    // 记到跨行状态里，文件级活跃会话（mtime 触达）也能落到真实会话 id。
    state.session_id = Some(session_id.clone());
    let is_error = value
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let Some(models) = value.get("models").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (model, usage_value) in models {
        let cache_write_direct = u64_at(usage_value, "cacheWriteTokens");
        let cache_write = if cache_write_direct > 0 {
            cache_write_direct
        } else {
            u64_at(usage_value, "cacheWrite5mTokens") + u64_at(usage_value, "cacheWrite1hTokens")
        };
        let usage = Usage {
            input: u64_at(usage_value, "inputTokens"),
            output: u64_at(usage_value, "outputTokens"),
            cache_read: u64_at(usage_value, "cacheReadTokens"),
            cache_write,
            reasoning: 0,
            messages: 1,
            cost: None,
        };
        if usage.total_tokens() == 0 {
            continue;
        }
        let stamp = &value["ts"];
        let dedupe = format!("claude-desktop:{surface}:{stamp}:{session_id}:{model}");
        if !state.seen.insert(hash_id(&dedupe)) {
            continue;
        }
        let mut ev = event(
            ts,
            AgentKind::ClaudeDesktop,
            state,
            session_fallback,
            model,
            usage,
            is_error,
        );
        ev.session_id = session_id.clone();
        ev.telemetry.turn_summary = true;
        ev.telemetry.long_write = u64_at(usage_value, "cacheWrite1hTokens");
        ev.telemetry.service = service_tier(
            &[&usage_value["speed"], &usage_value["service_tier"]],
            Service::Standard,
        );
        ev.telemetry.request.requested = Some(model.clone());
        ev.telemetry.request.actual =
            label(&usage_value["actualModel"]).or_else(|| label(&usage_value["responseModel"]));
        ev.telemetry.provider =
            provider(usage_value.get("provider")).or_else(|| provider(value.get("provider")));
        ev.telemetry.code_summary = surface == "code";
        ev.key = Some(hash_id(&dedupe));
        out.push(ev);
    }
    out
}

/// Antigravity：`~/.gemini/antigravity/brain/<conversation-id>/.system_generated/logs/transcript.jsonl`。
/// 每条带 `input_tokens`/`output_tokens` 的记录是一条模型调用；按
/// `(conversation_id, step_index, created_at, type)` 去重（同 step_index 的重试 created_at 不同，都保留）。
fn parse_antigravity(
    value: &Value,
    state: &mut ParseState,
    session_fallback: &str,
    fallback_ts: i64,
) -> Option<Event> {
    let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
    let model_field = value.get("model").and_then(Value::as_str).unwrap_or("");
    if !model_field.is_empty() {
        state.model_hint = Some(model_field.to_string());
    }
    let input = value.get("input_tokens").and_then(Value::as_u64);
    let output = value.get("output_tokens").and_then(Value::as_u64);
    if input.is_none() && output.is_none() {
        if kind == "ERROR_MESSAGE" || value.get("error").is_some() {
            let ts = parse_ts(value.get("created_at")).unwrap_or(fallback_ts);
            return Some(event(
                ts,
                AgentKind::Antigravity,
                state,
                session_fallback,
                "",
                Usage::default(),
                true,
            ));
        }
        return None;
    }
    let cache_read = value
        .get("cache_read_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let input = input.unwrap_or(0);
    let output = output.unwrap_or(0);
    if input == 0 && output == 0 && cache_read == 0 {
        return None;
    }
    let model = if model_field.is_empty() {
        state.model_hint.as_deref().unwrap_or("unknown")
    } else {
        model_field
    };
    let ts = parse_ts(value.get("created_at")).unwrap_or(fallback_ts);
    let step_index = value
        .get("step_index")
        .and_then(Value::as_i64)
        .unwrap_or(-1);
    let created = value
        .get("created_at")
        .and_then(Value::as_str)
        .unwrap_or("");
    let sid = session_of(state, session_fallback);
    let dedupe = format!("antigravity:{sid}:{step_index}:{created}:{kind}");
    if !state.seen.insert(hash_id(&dedupe)) {
        return None;
    }
    let usage = Usage {
        input,
        output,
        cache_read,
        cache_write: 0,
        reasoning: 0,
        messages: 1,
        cost: None,
    };
    let mut out = event(
        ts,
        AgentKind::Antigravity,
        state,
        session_fallback,
        model,
        usage,
        false,
    );
    out.key = Some(hash_id(&dedupe));
    Some(out)
}

/// GitHub Copilot CLI / SDK：`~/.copilot/session-state/<uuid>/events.jsonl`。
/// 主用量事件是 `session.usage_record`（按 `accounting.sourceSessionId:sequence` 或事件 id 去重）；
/// `session.shutdown` / `session.usage_checkpoint` 是聚合，不与 usage_record 相加。
fn parse_copilot(
    value: &Value,
    state: &mut ParseState,
    session_fallback: &str,
    fallback_ts: i64,
) -> Option<Event> {
    let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
    let ts = parse_ts(value.get("timestamp")).unwrap_or(fallback_ts);
    match kind {
        "session.start" => {
            if let Some(data) = value.get("data") {
                if let Some(sid) = data.get("sessionId").and_then(Value::as_str) {
                    state.session_id = Some(sid.to_string());
                }
                if let Some(cwd) = data.pointer("/context/cwd").and_then(Value::as_str) {
                    state.project = basename(cwd);
                }
                if let Some(model) = data.get("selectedModel").and_then(Value::as_str) {
                    state.model_hint = Some(model.to_string());
                }
            }
            None
        }
        "session.resume" => {
            if let Some(data) = value.get("data") {
                if let Some(cwd) = data.pointer("/context/cwd").and_then(Value::as_str) {
                    state.project = basename(cwd);
                }
                if let Some(model) = data.get("selectedModel").and_then(Value::as_str) {
                    state.model_hint = Some(model.to_string());
                }
            }
            None
        }
        "session.context_changed" => {
            if let Some(cwd) = value.pointer("/data/cwd").and_then(Value::as_str) {
                state.project = basename(cwd);
            }
            None
        }
        "session.model_change" => {
            if let Some(model) = value.pointer("/data/newModel").and_then(Value::as_str) {
                state.model_hint = Some(model.to_string());
            }
            None
        }
        "tool.execution_start"
        | "tool.execution_complete"
        | "permission.requested"
        | "permission.completed"
        | "session.idle" => {
            let activity = match kind {
                "tool.execution_start" => Activity::Tool,
                "permission.requested" => Activity::Waiting,
                "session.idle" => Activity::Completed,
                _ => Activity::Working,
            };
            Some(activity_event(
                AgentKind::Copilot,
                state,
                session_fallback,
                ts,
                activity,
            ))
        }
        "session.usage_record" => {
            let usage_value = value.pointer("/data/usage")?;
            let model = usage_value
                .get("model")
                .and_then(Value::as_str)
                .or(state.model_hint.as_deref())
                .unwrap_or("");
            if model.is_empty() {
                return None;
            }
            let sid = session_of(state, session_fallback);
            let accounting = usage_value.get("accounting");
            let dedupe = if let Some(accounting) = accounting {
                format!(
                    "copilot:{sid}:{}:{}",
                    accounting
                        .get("sourceSessionId")
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                    accounting
                        .get("sequence")
                        .and_then(Value::as_i64)
                        .unwrap_or(0)
                )
            } else if let Some(id) = value.get("id").and_then(Value::as_str) {
                format!("copilot:{sid}:{id}")
            } else {
                format!("copilot:{sid}:{ts}:{model}")
            };
            if !state.seen.insert(hash_id(&dedupe)) {
                return None;
            }
            let usage = Usage {
                input: u64_at(usage_value, "inputTokens"),
                output: u64_at(usage_value, "outputTokens"),
                cache_read: u64_at(usage_value, "cacheReadTokens"),
                cache_write: u64_at(usage_value, "cacheWriteTokens"),
                reasoning: u64_at(usage_value, "reasoningTokens"),
                messages: 1,
                cost: None,
            };
            let latency_ms = usage_value.get("duration").and_then(Value::as_u64);
            let mut out = event(
                ts,
                AgentKind::Copilot,
                state,
                session_fallback,
                model,
                usage,
                false,
            );
            out.latency_ms = latency_ms;
            out.key = Some(hash_id(&dedupe));
            Some(out)
        }
        "session.error" | "subagent.failed" => Some(event(
            ts,
            AgentKind::Copilot,
            state,
            session_fallback,
            "",
            Usage::default(),
            true,
        )),
        "session.shutdown" => {
            if value.pointer("/data/shutdownType").and_then(Value::as_str) == Some("error") {
                Some(event(
                    ts,
                    AgentKind::Copilot,
                    state,
                    session_fallback,
                    "",
                    Usage::default(),
                    true,
                ))
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn codex_prices_each_returned_model_independently() {
        let mut state = ParseState::default();
        let mut parse = |row| parse_value(AgentKind::Codex, &row, &mut state, "s", 1);
        parse(
            json!({"type":"turn_context","payload":{"model":"alias","service_tier":"priority",
                "collaboration_mode":{"settings":{"reasoning_effort":"persistent"}}
            }}),
        );
        let mut first = parse(json!({"type":"token_usage_record","payload":{
            "response_id":"a","response":{"model":"gpt-6.3-astra","model_provider":"one","reasoning":{"effort":"high"}},
            "usage":{"input_tokens":300000,"cached_input_tokens":200000}
        }}))
        .unwrap();
        first.prepare_usage();
        assert_eq!(first.model, "gpt-6.3-astra");
        assert_eq!(first.telemetry.request.requested.as_deref(), Some("alias"));
        assert_eq!(first.telemetry.request.effort.as_deref(), Some("high"));
        assert_eq!(first.telemetry.provider.as_deref(), Some("one"));
        assert_eq!(first.usage.cost, Some(3.52));
        let mut next = parse(json!({"type":"token_usage_record","payload":{
            "response_id":"b","model":"alias","actual_model":"gpt-6.2-sol","service_tier":"default",
            "usage":{"input_tokens":100000}
        }}))
        .unwrap();
        next.prepare_usage();
        assert_eq!(next.model, "gpt-6.2-sol");
        assert_eq!(next.telemetry.request.effort.as_deref(), Some("persistent"));
        assert_eq!(next.usage.cost, Some(0.2));
        parse(json!({"type":"turn_context","payload":{"model":"other"}}));
        let mut unknown = parse(json!({"type":"token_usage_record","payload":{
            "response_id":"c","model":"gpt-6.3-astra","response":{"model":"private-model"},
            "usage":{"input_tokens":123}
        }}))
        .unwrap();
        unknown.prepare_usage();
        assert_eq!(unknown.telemetry.request.effort, None);
        assert_eq!(unknown.usage.cost, None);
    }

    #[test]
    fn claude_dedupes_by_message_id_and_reads_usage() {
        let mut state = ParseState::default();
        let line = json!({
            "type": "assistant",
            "sessionId": "s1",
            "timestamp": "2026-12-24T10:00:00.000Z",
            "cwd": "C:\\sample-project",
            "message": {
                "id": "chatcmpl-1",
                "model": "claude-sonnet-4-5",
                "usage": {
                    "input_tokens": 10, "output_tokens": 20,
                    "cache_read_input_tokens": 30, "cache_creation_input_tokens": 40,
                    "output_tokens_details": {"thinking_tokens": 5}
                }
            }
        });
        let first = parse_value(AgentKind::ClaudeCode, &line, &mut state, "file1", 0).unwrap();
        assert_eq!(first.model, "claude-sonnet-4-5");
        assert_eq!(first.session_id, "s1");
        assert_eq!(first.project.as_deref(), Some("sample-project"));
        assert_eq!(first.usage.input, 10);
        assert_eq!(first.usage.output, 20);
        assert_eq!(first.usage.cache_read, 30);
        assert_eq!(first.usage.cache_write, 40);
        assert_eq!(first.usage.reasoning, 5);
        assert_eq!(first.usage.messages, 1);
        assert!(first.key.is_some());
        // 同一个 message.id 的第二行（流式重复）不再计入。
        assert!(parse_value(AgentKind::ClaudeCode, &line, &mut state, "file1", 0).is_none());
    }

    #[test]
    fn claude_skips_synthetic_and_flags_errors() {
        let mut state = ParseState::default();
        let synthetic = json!({
            "type": "assistant",
            "message": {"id": "m-syn", "model": "<synthetic>", "usage": {"input_tokens": 1}}
        });
        assert!(parse_value(AgentKind::ClaudeCode, &synthetic, &mut state, "f", 0).is_none());

        let err = json!({
            "type": "assistant",
            "isApiErrorMessage": true,
            "message": {"id": "m-err", "model": "claude-sonnet-4-5", "usage": {"input_tokens": 1}}
        });
        let e = parse_value(AgentKind::ClaudeCode, &err, &mut state, "f", 0).unwrap();
        assert!(e.error);

        let retry = json!({
            "type": "system",
            "retryErrors": [{"error": "overloaded"}],
            "timestamp": "2026-12-24T10:00:01Z"
        });
        let e = parse_value(AgentKind::ClaudeCode, &retry, &mut state, "f", 0).unwrap();
        assert!(e.error);
    }

    #[test]
    fn codex_uses_single_response_usage_not_cumulative() {
        let mut state = ParseState::default();
        let record = json!({
            "type": "token_usage_record",
            "ordinal": 14,
            "timestamp": "2026-12-21T11:59:55.486Z",
            "payload": {
                "model": "gpt-6.3-astra",
                "response_id": "resp-1",
                "session_id": "sess-1",
                "usage": {
                    "input_tokens": 1000, "cached_input_tokens": 400,
                    "cache_write_input_tokens": 50,
                    "output_tokens": 100, "reasoning_output_tokens": 30
                },
                "turn_token_usage": {"input_tokens": 9999},
                "thread_token_usage": {"input_tokens": 99999}
            }
        });
        let e = parse_value(AgentKind::Codex, &record, &mut state, "file", 0).unwrap();
        assert_eq!(e.usage.input, 550);
        assert_eq!(e.usage.total_tokens(), 1100);
        assert_eq!(e.usage.cache_read, 400);
        assert_eq!(e.usage.cache_write, 50);
        assert_eq!(e.usage.output, 100);
        assert_eq!(e.usage.reasoning, 30);
        assert_eq!(e.session_id, "sess-1");
        assert!(parse_value(AgentKind::Codex, &record, &mut state, "file", 0).is_none());
    }

    #[test]
    fn codex_cache_lifetimes_are_not_extra_input() {
        let usage = json!({"input_tokens": 12000, "input_tokens_details": {
            "cached_tokens": 4000, "cache_write_tokens": 7000, "cache_write_tokens_details": {
                "ttl_30m_tokens": 5000, "ttl_12h_tokens": 2000
            }
        }});
        let (u, long) = CodexState::response_usage(&usage);
        assert_eq!(
            (u.input, u.cache_read, u.cache_write, long),
            (1000, 4000, 7000, 2000)
        );
        assert_eq!(u.total_tokens(), 12000);
        let cost = super::super::pricing::quote("gpt-6.3-astra", &u, 0, Service::Standard, false)
            .unwrap()
            .cost(&u, long);
        assert!((cost - 0.0996).abs() < 1e-12);
    }

    #[test]
    fn pi_ignores_client_cost_and_reads_latency() {
        let mut state = ParseState::default();
        let header = json!({"type": "session", "id": "pi-1", "cwd": "C:\\work\\demo", "timestamp": "2026-12-24T10:00:00Z"});
        assert!(parse_value(AgentKind::Pi, &header, &mut state, "file", 0).is_none());
        let msg = json!({
            "type": "message",
            "id": "msg-1",
            "timestamp": "2026-12-24T10:00:05.000Z",
            "message": {
                "role": "assistant",
                "model": "stepfun-cn/deepseek-v4.1-flash",
                "usage": {"input": 54, "output": 44, "cacheRead": 3456, "cacheWrite": 0, "reasoning": 23, "totalTokens": 3554, "cost": 0.0012},
                "durationMs": 8185,
                "stopReason": "toolUse",
                "responseId": "resp-pi-1"
            }
        });
        let e = parse_value(AgentKind::Pi, &msg, &mut state, "file", 0).unwrap();
        assert_eq!(e.session_id, "pi-1");
        assert_eq!(e.project.as_deref(), Some("demo"));
        assert_eq!(e.usage.input, 54);
        assert_eq!(e.usage.output, 44);
        assert_eq!(e.usage.cache_read, 3456);
        assert_eq!(e.usage.reasoning, 23);
        assert_eq!(e.usage.cost, None);
        assert_eq!(e.latency_ms, Some(8185));
        assert!(!e.error);
        assert!(parse_value(AgentKind::Pi, &msg, &mut state, "file", 0).is_none());
    }

    #[test]
    fn pi_desktop_reads_meta_usage_and_compaction() {
        let mut state = ParseState::default();
        let header = json!({"type": "session", "sessionId": "pd-1", "schema": 2, "createdAt": "2026-12-24T10:00:00.000Z"});
        assert!(parse_value(AgentKind::PiDesktop, &header, &mut state, "file", 0).is_none());
        let msg = json!({
            "type": "message",
            "id": "msg-1",
            "role": "assistant",
            "createdAt": "2026-12-24T10:00:00.000Z",
            "meta": {
                "status": "complete",
                "modelId": "stepfun-cn/deepseek-v4.1-flash",
                "modelStreamDurationMs": 2000,
                "responseDurationMs": 2500,
                "usage": {
                    "operationId": "op-1",
                    "modelId": "stepfun-cn/deepseek-v4.1-flash",
                    "inputTokens": 100, "outputTokens": 50,
                    "cacheReadTokens": 900, "cacheWriteTokens": 0, "reasoningTokens": 10,
                    "costStatus": "estimated", "cost": {"total": 0.0123},
                    "modelCall": {"durationMs": 2500, "stopReason": "toolUse"}
                }
            }
        });
        let e = parse_value(AgentKind::PiDesktop, &msg, &mut state, "file", 0).unwrap();
        assert_eq!(e.session_id, "pd-1");
        assert_eq!(e.ts, 1_798_106_402); // 2026-12-24T10:00:00Z + 2s
        assert_eq!(e.usage.input, 100);
        assert_eq!(e.usage.cache_read, 900);
        assert_eq!(e.usage.cost, None);
        assert_eq!(e.latency_ms, Some(2500));
        assert!(!e.error);
        assert!(parse_value(AgentKind::PiDesktop, &msg, &mut state, "file", 0).is_none());

        let compaction = json!({
            "type": "compaction",
            "createdAt": "2026-12-24T10:01:00.000Z",
            "modelId": "stepfun-cn/deepseek-v4.1-flash",
            "usage": {"desktopUsage": {
                "operationId": "op-2", "modelId": "stepfun-cn/deepseek-v4.1-flash",
                "inputTokens": 7, "outputTokens": 3, "cacheReadTokens": 5, "cacheWriteTokens": 0, "reasoningTokens": 0
            }}
        });
        let e = parse_value(AgentKind::PiDesktop, &compaction, &mut state, "file", 0).unwrap();
        assert_eq!(e.usage.input, 7);
        assert_eq!(e.usage.output, 3);
        assert_eq!(e.usage.cache_read, 5);
    }

    #[test]
    fn dsh_reads_ms_timestamps_and_dedupes_turn_step() {
        let mut state = ParseState::default();
        let header = json!({"type": "session", "id": "session-abc", "cwd": "C:\\Users\\x\\default-workspace", "createdAt": 1_798_054_122_220i64});
        assert!(parse_value(AgentKind::Dsh, &header, &mut state, "fallback", 0).is_none());
        let msg = json!({
            "type": "assistant/message",
            "seq": 37,
            "time": 1_798_054_129_087i64,
            "data": {
                "turn": 1, "step": 2,
                "message": {"id": "m-1", "source": {"provider": "magpie", "model": "stepfun-cn/deepseek-v4.1-flash"}},
                "usage": {"inputTokens": 1324, "outputTokens": 205, "cacheReadTokens": 16512, "totalTokens": 18041}
            }
        });
        let e = parse_value(AgentKind::Dsh, &msg, &mut state, "fallback", 0).unwrap();
        assert_eq!(e.session_id, "session-abc");
        assert_eq!(e.project.as_deref(), Some("default-workspace"));
        assert_eq!(e.ts, 1_798_054_129);
        assert_eq!(e.model, "stepfun-cn/deepseek-v4.1-flash");
        assert_eq!(e.usage.input, 1324);
        assert_eq!(e.usage.output, 205);
        assert_eq!(e.usage.cache_read, 16512);
        assert_eq!(e.usage.cache_write, 0);
        assert!(parse_value(AgentKind::Dsh, &msg, &mut state, "fallback", 0).is_none());
    }
    #[test]
    fn claude_desktop_distinguishes_code_summaries_and_cowork_turns() {
        let mut state = ParseState::default();
        let record = json!({
            "v": 1, "ts": 1796988299792i64, "surface": "cowork", "origin": "turn",
            "sessionId": "local_abc", "isError": false,
            "models": {
                "claude-sonnet-5[1m]": {"inputTokens": 100, "outputTokens": 20, "cacheReadTokens": 30, "cacheWriteTokens": 5},
                "other-model": {"inputTokens": 1, "outputTokens": 2, "cacheReadTokens": 0, "cacheWriteTokens": 0}
            }
        });
        let events = parse_events(AgentKind::ClaudeDesktop, &record, &mut state, "fallback", 0);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].session_id, "local_abc");
        assert_eq!(events[0].ts, 1_796_988_299);
        assert_eq!(events[0].usage.input, 100);
        assert_eq!(events[0].usage.cache_write, 5);
        assert!(events[0].key.is_some());
        // 重复行去重
        assert!(
            parse_events(AgentKind::ClaudeDesktop, &record, &mut state, "fallback", 0).is_empty()
        );
        // Code 汇总由采样器与 Claude Code 原始会话匹配。
        let code = json!({"v": 1, "ts": 1796988299792i64, "surface": "code", "origin": "turn", "sessionId": "local_x", "models": {"m": {"inputTokens": 1, "outputTokens": 2}}});
        let summaries = parse_events(AgentKind::ClaudeDesktop, &code, &mut state, "fallback", 0);
        assert_eq!(summaries[0].agent, AgentKind::ClaudeDesktop);
        assert!(summaries[0].telemetry.code_summary);
        assert!(summaries[0].telemetry.turn_summary);
        let probe = json!({"v": 1, "ts": 1796988299792i64, "surface": "cowork", "origin": "connection_probe", "models": {"m": {"inputTokens": 1, "outputTokens": 2}}});
        assert!(
            parse_events(AgentKind::ClaudeDesktop, &probe, &mut state, "fallback", 0).is_empty()
        );
    }

    #[test]
    fn antigravity_reads_tokens_and_keeps_retries() {
        let mut state = ParseState::default();
        let first = json!({
            "step_index": 1, "type": "PLANNER_RESPONSE", "status": "DONE",
            "created_at": "2026-12-01T08:33:36Z", "model": "gemini-4-neon-high",
            "input_tokens": 18380, "output_tokens": 305, "cache_read_tokens": 0
        });
        let e = parse_value(AgentKind::Antigravity, &first, &mut state, "conv-1", 0).unwrap();
        assert_eq!(e.session_id, "conv-1");
        assert_eq!(e.model, "gemini-4-neon-high");
        assert_eq!(e.usage.input, 18380);
        assert_eq!(e.usage.output, 305);
        // 同 step_index 但 created_at 不同（重试/替代调用）保留
        let retry = json!({
            "step_index": 1, "type": "PLANNER_RESPONSE", "status": "DONE",
            "created_at": "2026-12-01T08:33:40Z", "model": "gemini-4-neon-high",
            "input_tokens": 18380, "output_tokens": 200, "cache_read_tokens": 0
        });
        let e = parse_value(AgentKind::Antigravity, &retry, &mut state, "conv-1", 0).unwrap();
        assert_eq!(e.usage.output, 200);
        // 重复行去重
        assert!(parse_value(AgentKind::Antigravity, &first, &mut state, "conv-1", 0).is_none());
        // CHECKPOINT 没有 model 时沿用最近模型
        let checkpoint = json!({
            "step_index": 9, "type": "CHECKPOINT", "created_at": "2026-12-01T08:40:00Z",
            "model": null, "input_tokens": 10, "output_tokens": 5, "cache_read_tokens": 2
        });
        let e = parse_value(AgentKind::Antigravity, &checkpoint, &mut state, "conv-1", 0).unwrap();
        assert_eq!(e.model, "gemini-4-neon-high");
        assert_eq!(e.usage.cache_read, 2);
    }

    #[test]
    fn copilot_reads_usage_record_and_dedupes_by_accounting() {
        let mut state = ParseState::default();
        let start = json!({"type": "session.start", "timestamp": "2026-11-03T13:14:29.000Z", "data": {"sessionId": "s-cop", "selectedModel": "gpt-5", "context": {"cwd": "C:\\work\\repo"}}});
        assert!(parse_value(AgentKind::Copilot, &start, &mut state, "events", 0).is_none());
        let record = json!({
            "type": "session.usage_record", "id": "evt-1", "timestamp": "2026-11-03T13:15:00.000Z",
            "data": {"usage": {"model": "gpt-5", "inputTokens": 100, "outputTokens": 20, "cacheReadTokens": 30, "reasoningTokens": 5, "duration": 1200,
                "accounting": {"sourceSessionId": "s-cop", "sequence": 7, "usageId": "u1"}}}
        });
        let e = parse_value(AgentKind::Copilot, &record, &mut state, "events", 0).unwrap();
        assert_eq!(e.session_id, "s-cop");
        assert_eq!(e.project.as_deref(), Some("repo"));
        assert_eq!(e.usage.input, 100);
        assert_eq!(e.usage.output, 20);
        assert_eq!(e.usage.cache_read, 30);
        assert_eq!(e.usage.reasoning, 5);
        assert_eq!(e.latency_ms, Some(1200));
        assert!(parse_value(AgentKind::Copilot, &record, &mut state, "events", 0).is_none());
    }
}
