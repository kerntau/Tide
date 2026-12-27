//! 会话文件发现与增量读取。
//!
//! 只读新增的字节：每个文件记住 offset（总是指向未处理的那一行开头）、
//! size 与 mtime；文件被截断或重写时从 0 重读（已见消息 id 仍在，不会重复计数）。
//! 末尾没有换行符的半行不处理，等下次写入完整后再读。
//! DSH 和 Codex 的压缩日志 是 zstd 多帧拼接：先解压再按行处理，用 `decoded_offset` 记进度。

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::monitor::parsers::{self, AgentKind, Event, ParseState};

#[derive(Debug, Clone, Default)]
pub struct Roots {
    /// JSONL / zstd JSONL 会话目录。
    pub entries: Vec<(AgentKind, PathBuf)>,
    /// SQLite 数据源（会话用量与客户端计时）。
    pub sqlite: Vec<(AgentKind, PathBuf)>,
}

impl Roots {
    /// 按本机各 Agent 的会话目录发现数据。
    pub fn defaults() -> Self {
        crate::paths::monitor_roots()
    }

    pub fn push(&mut self, kind: AgentKind, root: impl Into<PathBuf>) {
        self.entries.push((kind, root.into()));
    }

    pub fn push_sqlite(&mut self, kind: AgentKind, path: impl Into<PathBuf>) {
        self.sqlite.push((kind, path.into()));
    }
}

/// 每个文件需要记住的读取状态。
#[derive(Debug, Default)]
pub struct FileState {
    /// 普通 JSONL：已消费的字节偏移；zstd：已消费的解压后字节偏移。
    pub offset: u64,
    /// zstd 解压后的消费进度。
    pub decoded_offset: u64,
    pub size: u64,
    pub mtime: i64,
    /// 长时间持有的日志可能延迟刷新文件时间，直接用已解析事件延续跟踪。
    pub(super) last_event: i64,
    modified: Option<SystemTime>,
    // 只保存已消费末行的短指纹，检查两次采样间的覆盖写入。
    tail: Option<(usize, u64)>,
    pub parse: ParseState,
}

fn file_name(path: &Path) -> &str {
    path.file_name().and_then(|s| s.to_str()).unwrap_or("")
}

fn is_session_file(kind: AgentKind, path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match kind {
        // Antigravity：只要 .system_generated/logs/transcript.jsonl（跳过 transcript_full 与 chunks 切片）
        AgentKind::Antigravity => {
            file_name(path).eq_ignore_ascii_case("transcript.jsonl")
                && path
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains(".system_generated")
        }
        // Claude Desktop：usage-ledger 目录下的日账本 .ndjson
        AgentKind::ClaudeDesktop => {
            ext == "ndjson"
                && path
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str())
                    .map(|name| name.eq_ignore_ascii_case("usage-ledger"))
                    .unwrap_or(false)
        }
        // Copilot：session-state/<uuid>/events.jsonl
        AgentKind::Copilot => {
            ext == "jsonl" && file_name(path).eq_ignore_ascii_case("events.jsonl")
        }
        AgentKind::Kimi => file_name(path) == "wire.jsonl",
        AgentKind::Cursor => {
            ext == "json"
                && path
                    .parent()
                    .and_then(Path::file_name)
                    .is_some_and(|v| v == "chatSessions")
        }
        AgentKind::Gemini => {
            matches!(ext.as_str(), "json" | "jsonl")
                && file_name(path).starts_with("session-")
                && path
                    .parent()
                    .and_then(Path::file_name)
                    .is_some_and(|v| v == "chats")
        }
        AgentKind::Codex if ext == "jsonl" => true,
        AgentKind::Dsh | AgentKind::Codex => {
            matches!(ext.as_str(), "zst" | "zstd")
                && path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_ascii_lowercase().ends_with(".jsonl"))
                    .unwrap_or(false)
        }
        _ => ext == "jsonl",
    }
}

/// 递归列出目录下的会话文件（按 Agent 过滤文件类型，避免把副本/切片/布局文件读进来）。
pub fn discover(kind: AgentKind, root: &Path) -> Vec<PathBuf> {
    if kind == AgentKind::Antigravity {
        return discover_antigravity(root);
    }
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                stack.push(path);
            } else if file_type.is_file() && is_session_file(kind, &path) {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// Antigravity 只取 `brain/<conversation-id>/.system_generated/logs/transcript.jsonl`，
/// 不递归整个 brain 目录（每个会话下还有大量步骤与产物文件，递归遍历会很慢）。
fn discover_antigravity(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry
            .path()
            .join(".system_generated")
            .join("logs")
            .join("transcript.jsonl");
        if path.is_file() {
            out.push(path);
        }
    }
    out.sort();
    out
}

pub fn mtime_secs(path: &Path) -> Option<i64> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    modified
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs() as i64)
}

pub fn file_stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("session")
        .to_string()
}

/// 该 Antigravity 会话是否已有扩展 / CLI 的 SQLite 数据库；有则跳过 transcript，避免重复计数。
pub fn has_antigravity_db(roots: &Roots, conversation: &str) -> bool {
    roots.sqlite.iter().any(|(kind, dir)| {
        *kind == AgentKind::Antigravity && dir.join(format!("{conversation}.db")).is_file()
    })
}

pub(crate) fn session_fallback(kind: AgentKind, path: &Path) -> String {
    match kind {
        // 目录名就是 session-<uuid>
        AgentKind::Dsh | AgentKind::Copilot | AgentKind::Kimi => path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| file_stem(path)),
        // .../brain/<conversation-id>/.system_generated/logs/transcript.jsonl
        AgentKind::Antigravity => path
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| file_stem(path)),
        AgentKind::ClaudeDesktop => "claude-desktop".to_string(),
        _ => file_stem(path),
    }
}

fn file_meta(path: &Path, now: i64) -> Option<(u64, i64, Option<SystemTime>)> {
    let meta = std::fs::metadata(path).ok()?;
    let size = meta.len();
    let modified = meta.modified().ok();
    let mtime = modified
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(now);
    let mtime = if mtime > now + 300 { now } else { mtime };
    Some((size, mtime, modified))
}

/// 读取文件自上次进度以来的完整新行，解析成事件。
///
/// `now` 用作没有时间戳时的兜底（以及 mtime 异常时）。
pub fn read_events(kind: AgentKind, path: &Path, state: &mut FileState, now: i64) -> Vec<Event> {
    if matches!(
        kind,
        AgentKind::Cursor | AgentKind::Kimi | AgentKind::Gemini
    ) {
        return read_session(kind, path, state, now);
    }
    if kind == AgentKind::Dsh
        || (kind == AgentKind::Codex && !file_name(path).to_ascii_lowercase().ends_with(".jsonl"))
    {
        return read_zstd_events(kind, path, state, now);
    }
    read_jsonl_events(kind, path, state, now)
}

// 整份改写的会话由 TokenMonitor 的原生解析器读取。按记录标识或会话内
// 顺序去重，文件追加时旧记录不会再次计入热力图与实时窗口。
fn read_session(kind: AgentKind, path: &Path, state: &mut FileState, now: i64) -> Vec<Event> {
    use crate::usage::{cursor_parser, gemini_parser, kimi_parser};
    let Some((size, mtime, modified)) = file_meta(path, now) else {
        return Vec::new();
    };
    if (state.size, state.modified) == (size, modified) {
        return Vec::new();
    }
    let (entries, _, _, opened) = match kind {
        AgentKind::Cursor => cursor_parser::parse_cursor_session_file(path),
        AgentKind::Gemini => gemini_parser::parse_gemini_session_file(path),
        AgentKind::Kimi => kimi_parser::parse_kimi_session_file(path),
        _ => return Vec::new(),
    };
    if !opened {
        return Vec::new();
    }
    state.size = size;
    state.mtime = mtime;
    state.modified = modified;
    let session_id = session_fallback(kind, path);
    state.parse.session_id = Some(session_id.clone());
    entries
        .into_iter()
        .enumerate()
        .map(|(i, entry)| {
            let key = match entry.unique_hash.as_deref() {
                Some(id) => parsers::hash_id(&format!("{session_id}:id:{id}")),
                None => parsers::hash_id(&format!("{session_id}:row:{i}")),
            };
            Event {
                ts: entry.timestamp.timestamp(),
                agent: kind,
                session_id: session_id.clone(),
                model: entry.model.to_string(),
                project: None,
                usage: crate::monitor::Usage {
                    input: entry.input_tokens,
                    output: entry.output_tokens,
                    cache_read: entry.cache_read_tokens,
                    cache_write: entry.cache_creation_5m_tokens + entry.cache_creation_1h_tokens,
                    messages: 1,
                    ..Default::default()
                },
                telemetry: parsers::Telemetry {
                    activity: parsers::Activity::Completed,
                    long_write: entry.cache_creation_1h_tokens,
                    ..Default::default()
                },
                error: false,
                latency_ms: None,
                key: Some(key),
            }
        })
        .collect()
}

fn tail_hash(data: &[u8]) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut hasher = DefaultHasher::new();
    hasher.write(data);
    hasher.finish()
}

fn read_jsonl_events(kind: AgentKind, path: &Path, state: &mut FileState, now: i64) -> Vec<Event> {
    let Some((size, mtime, modified)) = file_meta(path, now) else {
        return Vec::new();
    };
    if size == state.size && modified == state.modified {
        return Vec::new();
    }
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let mut rewritten = size <= state.offset;
    // 日志被截断并立即重建时，新文件可能更长。先核对旧偏移之前的少量字节。
    if let Some((count, hash)) = state.tail.filter(|_| !rewritten) {
        let mut tail = [0_u8; 64];
        if file
            .seek(SeekFrom::Start(state.offset - count as u64))
            .is_err()
            || file.read_exact(&mut tail[..count]).is_err()
        {
            return Vec::new();
        }
        rewritten = tail_hash(&tail[..count]) != hash;
    }
    if rewritten {
        state.offset = 0;
        state.tail = None;
        let seen = std::mem::take(&mut state.parse.seen);
        state.parse = ParseState::default();
        state.parse.seen = seen;
    }
    if file.stream_position().ok() != Some(state.offset)
        && file.seek(SeekFrom::Start(state.offset)).is_err()
    {
        return Vec::new();
    }
    let fallback = session_fallback(kind, path);
    let mut events = Vec::new();
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) => break,
            Ok(n) if line.ends_with(b"\n") => {
                process_line(kind, &line, &mut state.parse, &fallback, mtime, &mut events);
                state.offset += n as u64;
                let tail = &line[n.saturating_sub(64)..];
                state.tail = Some((tail.len(), tail_hash(tail)));
            }
            Ok(_) => break,
            // 完整行已提交，未完成的行从上个偏移重试，不吞掉本批已读事件。
            Err(_) => {
                state.parse.errors += 1;
                return events;
            }
        }
    }
    state.size = size;
    state.mtime = mtime;
    state.modified = modified;
    events
}

/// 逐行读取 Codex 归档和 DSH 追加的多帧压缩日志。
fn read_zstd_events(kind: AgentKind, path: &Path, state: &mut FileState, now: i64) -> Vec<Event> {
    let Some((size, mtime, modified)) = file_meta(path, now) else {
        return Vec::new();
    };
    if size == state.size && modified == state.modified {
        return Vec::new();
    }
    let Ok(decoder) = File::open(path).and_then(zstd::stream::read::Decoder::new) else {
        return Vec::new();
    };
    if size <= state.size || kind == AgentKind::Codex {
        state.decoded_offset = 0;
        state.parse.codex = Default::default();
        state.parse.context = None;
    }
    let fallback = if kind == AgentKind::Codex {
        file_stem(&path.with_extension(""))
    } else {
        session_fallback(kind, path)
    };
    let mut reader = BufReader::new(decoder);
    let mut line = Vec::new();
    let mut events = Vec::new();
    let mut offset = 0;
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) => break,
            Ok(n) => offset += n as u64,
            Err(_) => {
                if kind == AgentKind::Codex {
                    state.parse.errors += 1;
                }
                break;
            }
        }
        if offset <= state.decoded_offset || (kind == AgentKind::Dsh && !line.ends_with(b"\n")) {
            continue;
        }
        process_line(kind, &line, &mut state.parse, &fallback, mtime, &mut events);
        state.decoded_offset = offset;
    }
    state.size = size;
    state.mtime = mtime;
    state.modified = modified;
    events
}

/// Claude 桌面端的本地会话编号与 CLI 编号可能不同。只从会话索引读取这两个字段。
pub(crate) fn claude_session_links(roots: &Roots) -> std::collections::HashMap<String, String> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Link {
        session_id: String,
        cli_session_id: String,
    }
    let mut links = std::collections::HashMap::new();
    for (kind, root) in &roots.entries {
        if *kind != AgentKind::ClaudeDesktop {
            continue;
        }
        let mut stack = vec![(root.with_file_name("claude-code-sessions"), 0)];
        while let Some((path, depth)) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(path) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(ty) = entry.file_type() else { continue };
                let path = entry.path();
                if ty.is_dir() && depth < 2 {
                    stack.push((path, depth + 1));
                } else if ty.is_file()
                    && path.extension().is_some_and(|ext| ext == "json")
                    && file_name(&path).starts_with("local_")
                {
                    let Some(link) = std::fs::read(path)
                        .ok()
                        .and_then(|data| serde_json::from_slice::<Link>(&data).ok())
                    else {
                        continue;
                    };
                    links.insert(link.session_id, link.cli_session_id);
                }
            }
        }
    }
    links
}

// 大段工具输出、附件和对话正文不参与计时。只对已知的非计费行读取必要字段，
// 其余格式仍交给完整解析器，避免新版本的用量字段被丢弃。
fn compact_codex_event(line: &str) -> Option<serde_json::Value> {
    #[derive(serde::Deserialize)]
    struct Envelope<'a> {
        timestamp: &'a str,
        #[serde(rename = "type")]
        kind: &'a str,
        #[serde(borrow)]
        payload: Header<'a>,
    }

    #[derive(serde::Deserialize)]
    struct Header<'a> {
        #[serde(rename = "type")]
        kind: &'a str,
        role: Option<&'a str>,
        name: Option<&'a str>,
        started_at_ms: Option<i64>,
        #[serde(borrow)]
        item: Option<Item<'a>>,
    }

    #[derive(serde::Deserialize)]
    struct Item<'a> {
        #[serde(rename = "type")]
        kind: &'a str,
    }

    let row: Envelope<'_> = serde_json::from_str(line).ok()?;
    let p = row.payload;
    match (row.kind, p.kind) {
        (
            "response_item",
            "message"
            | "reasoning"
            | "function_call"
            | "custom_tool_call"
            | "function_call_output"
            | "custom_tool_call_output",
        )
        | (
            "event_msg",
            "item_completed" | "exec_command_end" | "mcp_tool_call_end" | "agent_message"
            | "agent_reasoning" | "user_message",
        ) => {}
        _ => return None,
    }
    Some(
        serde_json::json!({"type":row.kind,"timestamp":row.timestamp,"payload":{
            "type":p.kind, "role":p.role, "name":p.name,
            "started_at_ms":p.started_at_ms, "item":{"type":p.item.map(|i|i.kind)}
        }}),
    )
}

fn process_line(
    kind: AgentKind,
    raw: &[u8],
    state: &mut ParseState,
    fallback: &str,
    fallback_ts: i64,
    out: &mut Vec<Event>,
) {
    let line = String::from_utf8_lossy(raw);
    let line = line.trim();
    if line.is_empty() {
        return;
    }
    if !parsers::interested(kind, line) {
        return;
    }
    let compact = if kind == AgentKind::Codex && line.len() >= 2048 {
        compact_codex_event(line)
    } else {
        None
    };
    match compact.map_or_else(|| serde_json::from_str::<serde_json::Value>(line), Ok) {
        Ok(value) => {
            let mut events = parsers::parse_events(kind, &value, state, fallback, fallback_ts);
            // 同一 Claude 消息分块写入，用最后一块修正结束时间，Token 仍只算一次。
            if events.is_empty()
                && matches!(kind, AgentKind::ClaudeCode | AgentKind::QoderCn)
                && value["type"] == "assistant"
                && value["apiBlockIndex"].as_u64().is_some_and(|i| i > 0)
            {
                if let (Some(id), Some(end)) = (
                    value["message"]["id"].as_str(),
                    crate::monitor::requests::millis(&value["timestamp"]),
                ) {
                    let session = state.session_id.as_deref().unwrap_or(fallback);
                    let key = parsers::hash_id(&format!("claude:{session}:{id}"));
                    if let Some(last) = out.last_mut().filter(|e| e.key == Some(key)) {
                        last.telemetry.request.end = last.telemetry.request.end.max(Some(end));
                    } else {
                        state.claude_updates.push((key, end));
                    }
                }
            }
            for event in &mut events {
                if event.usage.messages == 0 && !event.error {
                    if matches!(
                        kind,
                        AgentKind::ClaudeCode | AgentKind::Codex | AgentKind::QoderCn
                    ) {
                        event.telemetry.request.end =
                            crate::monitor::requests::millis(&value["timestamp"]);
                    }
                    continue;
                }
                let request = &mut event.telemetry.request;
                request.end = request
                    .end
                    .or_else(|| crate::monitor::requests::millis(&value["timestamp"]));
                request.status = request.status.or_else(|| {
                    value["statusCode"]
                        .as_u64()
                        .or_else(|| value["error"]["status"].as_u64())
                        .and_then(|code| u16::try_from(code).ok())
                });
            }
            out.extend(events);
        }
        Err(_) => state.errors += 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tide-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_incrementally_and_waits_for_newline() {
        let dir = temp_dir("inc");
        let path = dir.join("session.jsonl");
        let mut file = File::create(&path).unwrap();
        let first = r#"{"type":"assistant","timestamp":"2026-12-24T10:00:00Z","message":{"id":"m1","model":"claude-sonnet-4-5","usage":{"input_tokens":1,"output_tokens":2}}}"#;
        // 先写半行，不带换行
        write!(file, "{}", &first[..20]).unwrap();
        file.flush().unwrap();
        let mut state = FileState::default();
        assert!(read_events(AgentKind::ClaudeCode, &path, &mut state, 1_800_000_000).is_empty());
        // 补全整行
        writeln!(file, "{}", &first[20..]).unwrap();
        file.flush().unwrap();
        let events = read_events(AgentKind::ClaudeCode, &path, &mut state, 1_800_000_000);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].usage.output, 2);
        // 再读没有新内容
        assert!(read_events(AgentKind::ClaudeCode, &path, &mut state, 1_800_000_000).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn counts_bad_lines_and_recovers_after_truncate() {
        let dir = temp_dir("bad");
        let path = dir.join("session.jsonl");
        std::fs::write(
            &path,
            "{\"type\":\"assistant\", bad json}\n{\"type\":\"assistant\",\"message\":{\"id\":\"m1\",\"model\":\"m\",\"usage\":{\"input_tokens\":5}}}\n",
        )
        .unwrap();
        let mut state = FileState::default();
        let events = read_events(AgentKind::ClaudeCode, &path, &mut state, 1_800_000_000);
        assert_eq!(events.len(), 1);
        assert_eq!(state.parse.errors, 1);
        // 截断重写后从头读，但同一条消息不会重复计数
        std::fs::write(
            &path,
            "{\"type\":\"assistant\",\"message\":{\"id\":\"m1\",\"model\":\"m\",\"usage\":{\"input_tokens\":5}}}\n",
        )
        .unwrap();
        let events = read_events(AgentKind::ClaudeCode, &path, &mut state, 1_800_000_000);
        assert!(events.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_replacement_even_when_it_grows_past_the_old_offset() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.jsonl");
        let record = |id: &str| {
            serde_json::json!({
            "type":"token_usage_record", "timestamp":"2026-12-24T10:00:00Z",
            "payload":{"response_id":id,"model":"m","session_id":"s","usage":{"input_tokens":100}}
        }).to_string()
        };
        let mut state = FileState::default();
        let first = record("one");
        std::fs::write(&path, format!("{first}\n")).unwrap();
        assert_eq!(
            read_events(AgentKind::Codex, &path, &mut state, 1_800_000_000).len(),
            1
        );
        let output = serde_json::json!({"type":"response_item","timestamp":"2026-12-24T10:00:01Z",
            "payload":{"type":"function_call_output","output":"字".repeat(5000)}});
        let mirror = serde_json::json!({"type":"event_msg","payload":{"type":"token_count",
            "info":{"last_token_usage":{"input_tokens":100}}}});
        std::fs::write(
            &path,
            format!("{output}\n{first}\n{mirror}\n{}\n", record("two")),
        )
        .unwrap();
        let rows = read_events(AgentKind::Codex, &path, &mut state, 1_800_000_000);
        assert_eq!(rows.iter().filter(|r| r.usage.messages > 0).count(), 1);
        assert_eq!(rows[0].telemetry.activity, parsers::Activity::Working);
        assert_eq!(state.parse.errors, 0);
    }

    #[test]
    fn discovers_jsonl_recursively() {
        let dir = temp_dir("walk");
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        std::fs::write(dir.join("a/b/x.jsonl"), "").unwrap();
        std::fs::write(dir.join("a/y.txt"), "").unwrap();
        std::fs::write(dir.join("a/z.jsonl.zstd"), "").unwrap();
        let files = discover(AgentKind::ClaudeCode, &dir);
        assert_eq!(files.len(), 1);
        assert!(files[0].ends_with("x.jsonl"));
        let dsh = discover(AgentKind::Dsh, &dir);
        assert_eq!(dsh.len(), 1);
        assert!(dsh[0].ends_with("z.jsonl.zstd"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_multi_frame_zstd_for_dsh() {
        let dir = temp_dir("dsh");
        let path = dir.join("session-x").join("session.v4.jsonl.zstd");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let line1 = r#"{"type":"session","id":"session-x","cwd":"C:\\work\\demo","createdAt":1798054122220}"#;
        let line2 = r#"{"type":"assistant/message","seq":1,"time":1798054129087,"data":{"turn":1,"step":1,"message":{"id":"m1","source":{"model":"stepfun-cn/deepseek-v4.1-flash"}},"usage":{"inputTokens":10,"outputTokens":20,"cacheReadTokens":30}}}"#;
        // 每行单独压成一帧，模拟追加写。
        let mut bytes = Vec::new();
        bytes.extend(zstd::encode_all(format!("{line1}\n").as_bytes(), 1).unwrap());
        bytes.extend(zstd::encode_all(format!("{line2}\n").as_bytes(), 1).unwrap());
        std::fs::write(&path, &bytes).unwrap();

        let mut state = FileState::default();
        let events = read_events(AgentKind::Dsh, &path, &mut state, 1_800_000_000);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].session_id, "session-x");
        assert_eq!(events[0].project.as_deref(), Some("demo"));
        assert_eq!(events[0].usage.input, 10);
        assert_eq!(events[0].usage.output, 20);
        assert_eq!(events[0].usage.cache_read, 30);

        // 追加第三帧，只消费新增行。
        let line3 = r#"{"type":"assistant/message","seq":2,"time":1798054130000,"data":{"turn":1,"step":2,"message":{"id":"m2","source":{"model":"stepfun-cn/deepseek-v4.1-flash"}},"usage":{"inputTokens":1,"outputTokens":2}}}"#;
        let mut more = bytes.clone();
        more.extend(zstd::encode_all(format!("{line3}\n").as_bytes(), 1).unwrap());
        std::fs::write(&path, &more).unwrap();
        let events = read_events(AgentKind::Dsh, &path, &mut state, 1_800_000_000);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].usage.input, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
