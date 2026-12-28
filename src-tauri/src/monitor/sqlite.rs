//! SQLite 数据源：
//! - MiniMax Code（`~/.minimax/v2/sqlite/runtime-state.sqlite`）：`local_runtime_token_usage` 是完整账本；
//! - Pi Desktop（`~/.pi-desktop/pi.sqlite`）：`turns.usage_json.operations` 是完整账本，用来补全 JSONL 未落盘的操作。
//!
//! 只读打开（WAL 模式下不能用 `immutable=1`，否则会漏掉最新数据），不读取任何正文/提示词列。

mod generation;

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, SystemTime};

use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use crate::monitor::parsers::{basename, hash_id, AgentKind, Event};
use crate::monitor::{requests::Metadata, Activity, Usage};

/// 会话活跃信息（SQLite 里的 updated_at），用于 60 秒活跃会话与趋势。
pub struct SessionTouch {
    pub session_id: String,
    pub project: Option<String>,
    pub ts: i64,
}

pub(crate) fn open(path: &Path) -> Result<Connection, String> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI;
    let conn = Connection::open_with_flags(path, flags)
        .map_err(|e| format!("打开 {} 失败：{e}", path.display()))?;
    let _ = conn.busy_timeout(Duration::from_millis(200));
    let _ = conn.execute_batch("PRAGMA query_only = ON;");
    Ok(conn)
}

fn u64_at(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or(0)
}

fn clamp(value: i64) -> u64 {
    value.max(0) as u64
}

/// MiniMax Code：读取 `local_runtime_token_usage` 中 `id > last_id` 的新行，并返回近 60 秒活跃会话。
pub fn minimax(
    path: &Path,
    last_id: &mut i64,
    now: i64,
) -> Result<(Vec<Event>, Vec<SessionTouch>), String> {
    let conn = open(path)?;
    let now_ms = now * 1000;
    let mut projects: HashMap<String, Option<String>> = HashMap::new();
    let mut touches = Vec::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT session_id, workspace_dir, is_default_workspace, updated_at_ms \
                 FROM local_runtime_sessions",
            )
            .map_err(|e| format!("读取 MiniMax 会话表失败：{e}"))?;
        let rows = stmt
            .query_map([], |row| {
                let session_id: String = row.get(0)?;
                let workspace: Option<String> = row.get(1).ok();
                let is_default: i64 = row.get::<_, Option<i64>>(2)?.unwrap_or(1);
                let updated: Option<i64> = row.get(3).ok();
                Ok((session_id, workspace, is_default, updated))
            })
            .map_err(|e| format!("读取 MiniMax 会话表失败：{e}"))?;
        for row in rows.flatten() {
            let (session_id, workspace, is_default, updated) = row;
            let project = if is_default == 0 {
                workspace.as_deref().and_then(basename)
            } else {
                None
            };
            projects.insert(session_id.clone(), project.clone());
            if let Some(ms) = updated {
                if ms >= now_ms - 60_000 {
                    touches.push(SessionTouch {
                        session_id,
                        project,
                        ts: ms / 1000,
                    });
                }
            }
        }
    }

    let mut events = Vec::new();
    let mut stmt = conn
        .prepare(
            "SELECT id, session_id, model, ts, input_tokens, output_tokens, reasoning_tokens, \
                    cache_read_tokens, cache_write_tokens \
             FROM local_runtime_token_usage WHERE id > ?1 ORDER BY id",
        )
        .map_err(|e| format!("读取 MiniMax 用量表失败：{e}"))?;
    let rows = stmt
        .query_map([*last_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4).unwrap_or(0),
                row.get::<_, i64>(5).unwrap_or(0),
                row.get::<_, i64>(6).unwrap_or(0),
                row.get::<_, i64>(7).unwrap_or(0),
                row.get::<_, i64>(8).unwrap_or(0),
            ))
        })
        .map_err(|e| format!("读取 MiniMax 用量表失败：{e}"))?;
    for row in rows.flatten() {
        let (id, session_id, raw_model, ts, input, output, reasoning, cache_read, cache_write) =
            row;
        if id > *last_id {
            *last_id = id;
        }
        let model = minimax_model(&raw_model);
        if model.is_empty() {
            continue;
        }
        let usage = Usage {
            input: clamp(input),
            output: clamp(output),
            cache_read: clamp(cache_read),
            cache_write: clamp(cache_write),
            reasoning: clamp(reasoning),
            messages: 1,
            // DB 的 cost_usd 恒为 0（不是真的免费），交给价目表估算。
            cost: None,
        };
        events.push(Event {
            ts: ts / 1000,
            agent: AgentKind::MiniMax,
            session_id: session_id.clone(),
            telemetry: crate::monitor::parsers::Telemetry {
                provider: model
                    .split_once('/')
                    .map(|(provider, _)| provider.to_owned()),
                ..Default::default()
            },
            model,
            project: projects.get(&session_id).cloned().flatten(),
            usage,
            error: false,
            latency_ms: None,
            key: Some(hash_id(&format!("minimax:{id}"))),
        });
    }
    Ok((events, touches))
}

/// `custom_provider:magpie/stepfun-cn~deepseek-v4.1-flash` → `stepfun-cn/deepseek-v4.1-flash`。
fn minimax_model(raw: &str) -> String {
    let short = raw.split_once('/').map(|(_, model)| model).unwrap_or(raw);
    match short.split_once('~') {
        Some((provider, model)) if !provider.is_empty() && !model.is_empty() => {
            format!("{provider}/{model}")
        }
        _ => short.to_string(),
    }
}

/// Pi Desktop：读取 `turns.usage_json.operations` 里的全部操作（与 JSONL 共享 `operationId` 去重键）。
pub fn pi_desktop(path: &Path, now: i64) -> Result<(Vec<Event>, Vec<SessionTouch>), String> {
    let conn = open(path)?;
    let now_ms = now * 1000;

    let mut projects: HashMap<i64, Option<String>> = HashMap::new();
    if let Ok(mut stmt) = conn.prepare("SELECT id, path FROM projects") {
        if let Ok(rows) = stmt.query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?))
        }) {
            for (id, path) in rows.flatten() {
                projects.insert(id, path.as_deref().and_then(basename));
            }
        }
    }

    let mut session_projects: HashMap<String, Option<String>> = HashMap::new();
    let mut touches = Vec::new();
    if let Ok(mut stmt) =
        conn.prepare("SELECT id, project_id, updated_at FROM sessions WHERE deleted_at IS NULL")
    {
        if let Ok(rows) = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<i64>>(1)?,
                row.get::<_, Option<i64>>(2)?,
            ))
        }) {
            for (session_id, project_id, updated) in rows.flatten() {
                let project = project_id.and_then(|id| projects.get(&id).cloned().flatten());
                session_projects.insert(session_id.clone(), project.clone());
                if let Some(ms) = updated {
                    if ms >= now_ms - 60_000 {
                        touches.push(SessionTouch {
                            session_id,
                            project,
                            ts: ms / 1000,
                        });
                    }
                }
            }
        }
    }

    let mut events = Vec::new();
    let mut stmt = conn
        .prepare(
            "SELECT session_id, status, usage_json, started_at, ended_at FROM turns \
             WHERE usage_json IS NOT NULL AND usage_json != ''",
        )
        .map_err(|e| format!("读取 Pi Desktop 用量表失败：{e}"))?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<i64>>(3)?,
                row.get::<_, Option<i64>>(4)?,
            ))
        })
        .map_err(|e| format!("读取 Pi Desktop 用量表失败：{e}"))?;
    for (session_id, status, usage_json, started_at, ended_at) in rows.flatten() {
        let Ok(value) = serde_json::from_str::<Value>(&usage_json) else {
            continue;
        };
        let Some(operations) = value.get("operations").and_then(Value::as_array) else {
            continue;
        };
        let ts = ended_at.or(started_at).unwrap_or(now_ms) / 1000;
        let turn_error = matches!(status.as_deref(), Some("failed" | "error"));
        let project = session_projects.get(&session_id).cloned().flatten();
        for operation in operations {
            let operation_id = operation
                .get("operationId")
                .and_then(Value::as_str)
                .unwrap_or("");
            let model = operation
                .get("modelId")
                .and_then(Value::as_str)
                .unwrap_or("");
            if operation_id.is_empty() || model.is_empty() {
                continue;
            }
            let usage = Usage {
                input: u64_at(operation, "inputTokens"),
                output: u64_at(operation, "outputTokens"),
                cache_read: u64_at(operation, "cacheReadTokens"),
                cache_write: u64_at(operation, "cacheWriteTokens"),
                reasoning: u64_at(operation, "reasoningTokens"),
                messages: 1,
                cost: None,
            };
            let stop = operation
                .pointer("/modelCall/stopReason")
                .and_then(Value::as_str)
                .unwrap_or("");
            let latency_ms = operation
                .pointer("/modelCall/durationMs")
                .and_then(Value::as_u64);
            let error = turn_error || stop == "error";
            events.push(Event {
                ts,
                agent: AgentKind::PiDesktop,
                session_id: session_id.clone(),
                model: model.to_string(),
                project: project.clone(),
                usage,
                telemetry: crate::monitor::parsers::desktop_telemetry(operation, stop, error),
                error,
                latency_ms,
                key: Some(hash_id(&format!("pi-desktop:{operation_id}"))),
            });
        }
    }
    Ok((events, touches))
}

/// Antigravity 扩展 / CLI 单个会话数据库的读取状态。
#[derive(Debug, Default)]
pub struct AntigravityState {
    /// 下一条要读取的 step idx（`steps.idx >= next_step_idx`）。
    next_step_idx: i64,
    pub(super) pending: Option<PendingGeneration>,
    pub(super) last_active: i64,
    meta_loaded: bool,
    project: Option<String>,
    created_at: Option<i64>,
    /// 上次读取时的 (db, db-wal) 修改时间与大小；未变化时跳过打开数据库。
    fingerprint: Option<DbFingerprint>,
}

/// 当前轮次尚未落盘用量，不能将正在生成的文本计入账本。
#[derive(Clone, Copy, Debug)]
pub(super) struct PendingGeneration {
    pub started_ms: i64,
    pub model: Option<&'static str>,
    pub streaming: bool,
}

/// SQLite 主文件与 `-wal` 的修改时间、大小与文件头标识；用于跳过未变化的数据源。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbFingerprint {
    main: Option<FileStamp>,
    wal: Option<FileStamp>,
}

/// 单个文件的变更标识。除修改时间与大小外，附带偏移 24 处的 4 字节：
/// 主库文件里这是 SQLite 的 change counter（每次写事务提交都会递增），
/// 用来兜底「同一时钟滴答内原地更新且文件大小不变」导致时间戳与长度都不变的情况。
#[derive(Debug, Clone, PartialEq, Eq)]
struct FileStamp {
    modified: SystemTime,
    len: u64,
    header: Option<[u8; 4]>,
}

fn file_stamp(path: &Path) -> Option<FileStamp> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    let mut header = [0u8; 4];
    let header = if meta.len() >= 28
        && file.seek(SeekFrom::Start(24)).is_ok()
        && file.read_exact(&mut header).is_ok()
    {
        Some(header)
    } else {
        None
    };
    Some(FileStamp {
        modified: meta.modified().ok()?,
        len: meta.len(),
        header,
    })
}

pub fn fingerprint(path: &Path) -> DbFingerprint {
    let mut wal = path.as_os_str().to_os_string();
    wal.push("-wal");
    DbFingerprint {
        main: file_stamp(path),
        wal: file_stamp(Path::new(&wal)),
    }
}

/// protobuf wire 格式里的一个字段值（只保留我们需要的 varint 与长度前缀两种）。
enum ProtoValue<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
}

fn read_varint(bytes: &[u8], pos: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    let mut shift = 0u32;
    while *pos < bytes.len() && shift < 64 {
        let byte = bytes[*pos];
        *pos += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
        shift += 7;
    }
    None
}

/// 解析一层 protobuf 字段；遇到截断或非法 wire type 就停（保留已解析字段）。
fn parse_proto(bytes: &[u8]) -> Vec<(u32, ProtoValue<'_>)> {
    let mut fields = Vec::new();
    let mut pos = 0;
    while pos < bytes.len() {
        let Some(tag) = read_varint(bytes, &mut pos) else {
            break;
        };
        let field = (tag >> 3) as u32;
        if field == 0 {
            break;
        }
        match tag & 7 {
            0 => {
                let Some(value) = read_varint(bytes, &mut pos) else {
                    break;
                };
                fields.push((field, ProtoValue::Varint(value)));
            }
            1 => {
                if pos + 8 > bytes.len() {
                    break;
                }
                pos += 8;
            }
            5 => {
                if pos + 4 > bytes.len() {
                    break;
                }
                pos += 4;
            }
            2 => {
                let Some(len) = read_varint(bytes, &mut pos) else {
                    break;
                };
                let Ok(len) = usize::try_from(len) else {
                    break;
                };
                if len > bytes.len() - pos {
                    break;
                }
                fields.push((field, ProtoValue::Bytes(&bytes[pos..pos + len])));
                pos += len;
            }
            _ => break,
        }
    }
    fields
}

fn proto_varint(fields: &[(u32, ProtoValue<'_>)], field: u32) -> Option<u64> {
    fields.iter().find_map(|(f, value)| match (f, value) {
        (f, ProtoValue::Varint(x)) if *f == field => Some(*x),
        _ => None,
    })
}

fn proto_bytes<'a>(fields: &[(u32, ProtoValue<'a>)], field: u32) -> Option<&'a [u8]> {
    fields.iter().find_map(|(f, value)| match (f, value) {
        (f, ProtoValue::Bytes(bytes)) if *f == field => Some(*bytes),
        _ => None,
    })
}

fn proto_str(fields: &[(u32, ProtoValue<'_>)], field: u32) -> Option<String> {
    proto_bytes(fields, field)
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

/// `{#1: seconds, #2: nanos}` → Unix 秒。
fn proto_timestamp(blob: &[u8]) -> Option<i64> {
    let fields = parse_proto(blob);
    let seconds = i64::try_from(proto_varint(&fields, 1)?).ok()?;
    (seconds > 0).then_some(seconds)
}

fn step_time_ms(fields: &[(u32, ProtoValue<'_>)], tag: u32) -> Option<i64> {
    let time = parse_proto(proto_bytes(fields, tag)?);
    let seconds = i64::try_from(proto_varint(&time, 1)?).ok()?;
    let nanos = proto_varint(&time, 2).unwrap_or(0);
    if seconds <= 0 || nanos >= 1_000_000_000 {
        return None;
    }
    seconds
        .checked_mul(1000)?
        .checked_add((nanos / 1_000_000) as i64)
}

/// Antigravity 的模型枚举（`1000 + N` ↔ `MODEL_PLACEHOLDER_M<N>`）到会话日志里
/// 使用的模型名。取值来自本机扩展数据库与 transcript 的对应关系；未知枚举再回退到
/// `gen_metadata` 里的实际返回型号。
fn antigravity_model_by_enum(enum_id: u64) -> Option<&'static str> {
    Some(match enum_id {
        1401 => "claude-opus-5-5-medium",
        1403 => "claude-sonnet-5-5-low",
        1427 => "gemini-4-carbon-high",
        1525 => "gemini-4-hydrogen-high",
        1530 => "gemini-4-hydrogen-tiered-high",
        1531 => "gemini-4-hydrogen-tiered-xhigh",
        1532 => "gemini-4-neon-high",
        1533 => "gemini-4-neon-medium",
        1534 => "gemini-4-neon-low",
        1535 => "gemini-4-neon-xhigh",
        _ => return None,
    })
}

fn antigravity_effort(level: &str) -> Option<String> {
    let value = level.trim().to_ascii_lowercase();
    match value.as_str() {
        "low" | "medium" | "high" | "xhigh" | "max" | "minimal" | "adaptive" => Some(value),
        _ => None,
    }
}

/// `trajectory_metadata_blob.#1.#1` 的 workspace URI → 项目名。
fn antigravity_workspace(blob: &[u8]) -> Option<String> {
    let fields = parse_proto(blob);
    let folder = parse_proto(proto_bytes(&fields, 1)?);
    let uri = proto_str(&folder, 1)?;
    let path = uri.trim_start_matches("file://").replace("%20", " ");
    basename(&path)
}

struct AntigravityUsage {
    model_enum: u64,
    input: u64,
    output: u64,
    cache_write: u64,
    cache_read: u64,
    reasoning: u64,
    response_id: String,
    provider: Option<&'static str>,
}

/// 解析 `usage` 消息：`#1` 模型枚举、`#2` 输入、`#3` 总输出（= #9 思考 + #10 回复）、
/// `#4` 缓存写、`#5` 缓存读、`#9` 思考、`#10` 回复、`#11` responseId。
fn antigravity_usage(blob: &[u8]) -> Option<AntigravityUsage> {
    let fields = parse_proto(blob);
    let model_enum = proto_varint(&fields, 1).unwrap_or(0);
    let input = proto_varint(&fields, 2).unwrap_or(0);
    let total_output = proto_varint(&fields, 3).unwrap_or(0);
    let cache_write = proto_varint(&fields, 4).unwrap_or(0);
    let cache_read = proto_varint(&fields, 5).unwrap_or(0);
    let thinking = proto_varint(&fields, 9).unwrap_or(0);
    let response = proto_varint(&fields, 10).unwrap_or(0);
    let response_id = proto_str(&fields, 11).unwrap_or_default();
    if model_enum == 0
        && input == 0
        && total_output == 0
        && cache_write == 0
        && cache_read == 0
        && thinking == 0
        && response == 0
        && response_id.is_empty()
    {
        return None;
    }
    let output = if total_output > 0 {
        total_output
    } else {
        response.saturating_add(thinking)
    };
    Some(AntigravityUsage {
        model_enum,
        input,
        output,
        cache_write,
        cache_read,
        // 与 Claude / Codex 口径一致：reasoning 是 output 的拆分，不额外相加。
        reasoning: thinking.min(output),
        response_id,
        provider: match proto_varint(&fields, 6) {
            Some(24) => Some("google-gemini"),
            Some(26) => Some("anthropic-vertex"),
            _ => None,
        },
    })
}

fn antigravity_step_event(
    metadata: &[u8],
    idx: i64,
    conn: &Connection,
    session_id: &str,
    project: Option<&str>,
    fallback_ts: i64,
) -> Option<Event> {
    let fields = parse_proto(metadata);
    // 用量在生成完成时落盘。创建时间只用于请求明细，不能让长请求错过实时采样。
    let start = step_time_ms(&fields, 1);
    let end = [7, 8]
        .into_iter()
        .filter_map(|key| step_time_ms(&fields, key))
        .find(|end| start.is_none_or(|start| *end >= start));
    let ts = end.or(start).map(|ms| ms / 1000).unwrap_or(fallback_ts);
    let usage = antigravity_usage(proto_bytes(&fields, 9)?)?;
    if usage.input == 0
        && usage.output == 0
        && usage.cache_read == 0
        && usage.cache_write == 0
        && usage.reasoning == 0
    {
        return None;
    }
    let model_enum = proto_varint(&fields, 11).unwrap_or(usage.model_enum);
    // 第一条生成记录索引为零，protobuf 会省略默认值。步骤序号不能替代这个零。
    let gen_idx = proto_bytes(&fields, 20)
        .map(|source| proto_varint(&parse_proto(source), 3).unwrap_or(0))
        .and_then(|v| i64::try_from(v).ok())
        .unwrap_or(idx);
    let gen = generation::read(conn, gen_idx, &usage.response_id).unwrap_or_default();
    let sent = antigravity_model_by_enum(model_enum).map(str::to_owned);
    // 按当前响应的显示名取推理级别，再回退至已知的模型枚举。不能从思考 Token 数推断。
    let effort = gen
        .display
        .as_deref()
        .and_then(|text| {
            text.strip_suffix(')')?
                .rsplit_once('(')
                .map(|(_, level)| level)
        })
        .and_then(antigravity_effort)
        .or_else(|| {
            sent.as_deref()?
                .rsplit_once('-')
                .and_then(|(_, level)| antigravity_effort(level))
        });
    let model = sent
        .clone()
        .or_else(|| gen.actual.clone())
        .unwrap_or_else(|| {
            if model_enum >= 1000 {
                format!("antigravity-model-{}", model_enum - 1000)
            } else {
                "unknown".to_owned()
            }
        });
    let latency_ms = start
        .zip(end)
        .and_then(|(a, b)| (b > a).then_some((b - a) as u64))
        .or_else(|| gen.first_ms?.checked_add(gen.stream_ms?));
    let first = step_time_ms(&fields, 6)
        .filter(|time| start.is_some_and(|a| a <= *time) && end.is_some_and(|b| *time <= b));
    let requested = proto_bytes(&fields, 13)
        .and_then(|entry| proto_varint(&parse_proto(entry), 1))
        .and_then(antigravity_model_by_enum)
        .map(str::to_owned)
        .or_else(|| sent.clone());
    // 分支会话会完整复制之前的步骤和响应。跨库按响应和创建时间去重，缺失标识时只在本库去重。
    let response_id = proto_str(&fields, 35)
        .filter(|id| !id.is_empty())
        .unwrap_or(usage.response_id);
    let key = if response_id.is_empty() {
        format!("antigravity:{session_id}:step:{idx}")
    } else {
        format!("antigravity:response:{}:{response_id}", start.unwrap_or(0))
    };
    Some(Event {
        ts,
        agent: AgentKind::Antigravity,
        session_id: session_id.to_string(),
        model,
        project: project.map(str::to_string),
        usage: Usage {
            input: usage.input,
            output: usage.output,
            cache_read: usage.cache_read,
            cache_write: usage.cache_write,
            reasoning: usage.reasoning,
            messages: 1,
            cost: None,
        },
        telemetry: crate::monitor::parsers::Telemetry {
            request: Metadata {
                requested,
                sent,
                effort,
                actual: gen.actual,
                start,
                end,
                first,
                ..Default::default()
            },
            display_model: gen.display,
            context: gen.context,
            provider: usage.provider.map(str::to_owned),
            first_token_ms: gen.first_ms,
            ..Default::default()
        },
        error: false,
        latency_ms,
        key: Some(hash_id(&key)),
    })
}

/// Antigravity 扩展 / CLI 的会话数据库：`~/.gemini/antigravity{,-cli}/conversations/<uuid>.db`。
///
/// 读取模型步骤、对应生成记录和工作区元数据。对同一会话只统计数据库，不重复叠加文本日志。
pub fn antigravity_db(
    path: &Path,
    state: &mut AntigravityState,
    now: i64,
) -> Result<(Vec<Event>, Vec<SessionTouch>), String> {
    let fingerprint = fingerprint(path);
    if state.fingerprint.as_ref() == Some(&fingerprint) {
        return Ok((Vec::new(), Vec::new()));
    }
    let conn = open(path)?;
    let session_id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("antigravity")
        .to_string();
    if !state.meta_loaded {
        let blob = conn
            .query_row(
                "SELECT data FROM trajectory_metadata_blob WHERE id = 'main'",
                [],
                |row| row.get::<_, Vec<u8>>(0),
            )
            .or_else(|_| {
                conn.query_row(
                    "SELECT data FROM trajectory_metadata_blob LIMIT 1",
                    [],
                    |row| row.get::<_, Vec<u8>>(0),
                )
            })
            .ok();
        if let Some(blob) = blob {
            let fields = parse_proto(&blob);
            state.created_at = proto_bytes(&fields, 2).and_then(proto_timestamp);
            state.project = antigravity_workspace(&blob);
            state.meta_loaded = true;
        }
    }
    let fallback_ts = state
        .created_at
        .or_else(|| crate::monitor::files::mtime_secs(path))
        .unwrap_or(now);

    // 数据库被重建（行号回退）时从头重读；已见 responseId 仍由全局去重兜底。
    let max_idx: Option<i64> = conn
        .query_row(
            "SELECT MAX(idx) FROM steps WHERE step_type = 15",
            [],
            |row| row.get(0),
        )
        .map_err(|e| format!("读取 Antigravity 最新步骤失败：{e}"))?;
    if let Some(max_idx) = max_idx {
        if max_idx + 1 < state.next_step_idx {
            state.next_step_idx = 0;
            state.meta_loaded = false;
        }
    }

    let mut events = Vec::new();
    let mut next_idx = state.next_step_idx;
    let mut pending = None;
    {
        let mut stmt = conn
            .prepare(
                "SELECT idx, status, metadata FROM steps \
                 WHERE step_type = 15 AND idx >= ?1 ORDER BY idx",
            )
            .map_err(|e| format!("读取 Antigravity 步骤表失败：{e}"))?;
        let rows = stmt
            .query_map([next_idx], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Option<i64>>(1)?.unwrap_or(0),
                    row.get::<_, Option<Vec<u8>>>(2)?,
                ))
            })
            .map_err(|e| format!("读取 Antigravity 步骤表失败：{e}"))?;
        for row in rows {
            let (idx, status, metadata) =
                row.map_err(|e| format!("读取 Antigravity 步骤失败：{e}"))?;
            let parsed = metadata.as_deref().and_then(|blob| {
                antigravity_step_event(
                    blob,
                    idx,
                    &conn,
                    &session_id,
                    state.project.as_deref(),
                    fallback_ts,
                )
            });
            if let Some(mut event) = parsed {
                event.telemetry.activity = match status {
                    6 | 12 => Activity::Interrupted,
                    7 => Activity::Error,
                    _ => Activity::Completed,
                };
                event.error = status == 7;
                events.push(event);
            } else if Some(idx) == max_idx && !matches!(status, 3..=7 | 12) {
                // 只为末尾未结算步骤保留游标。断掉的旧轮次不能卡住后续所有请求。
                if let Some(blob) = metadata {
                    let meta = parse_proto(&blob);
                    pending = step_time_ms(&meta, 1).map(|started_ms| PendingGeneration {
                        started_ms,
                        streaming: step_time_ms(&meta, 6).is_some(),
                        model: proto_varint(&meta, 11).and_then(antigravity_model_by_enum),
                    });
                }
                break;
            }
            next_idx = idx.saturating_add(1);
        }
    }
    state.next_step_idx = next_idx;
    let mut touches = Vec::new();
    let changed = [fingerprint.main.as_ref(), fingerprint.wal.as_ref()]
        .into_iter()
        .flatten()
        .filter(|s| s.len > 0)
        .filter_map(|stamp| stamp.modified.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs() as i64)
        .max()
        .unwrap_or(0)
        .min(now);
    // 流式阶段经常只有 WAL 在写，主库可能几分钟都不变。普通检查点不唤醒旧会话。
    if (pending.is_some() || state.pending.is_some()) && changed >= now - super::ACTIVE_SECS {
        state.last_active = changed;
        touches.push(SessionTouch {
            session_id,
            project: state.project.clone(),
            ts: changed,
        });
    }
    if let Some(last) = events.last() {
        state.last_active = state.last_active.max(last.ts);
    }
    state.pending = pending;
    // 查询失败时不能提前保存指纹，否则即便锁已释放也不会重试。
    state.fingerprint = Some(fingerprint);
    Ok((events, touches))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db(name: &str) -> std::path::PathBuf {
        let path =
            std::env::temp_dir().join(format!("tide-sqlite-{name}-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn minimax_reads_incrementally_and_normalizes_model() {
        let path = temp_db("minimax");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE local_runtime_sessions (session_id TEXT, workspace_dir TEXT, is_default_workspace INTEGER, updated_at_ms INTEGER);
                 CREATE TABLE local_runtime_token_usage (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT, model TEXT, ts INTEGER, input_tokens INTEGER, output_tokens INTEGER, reasoning_tokens INTEGER, cache_read_tokens INTEGER, cache_write_tokens INTEGER);
                 INSERT INTO local_runtime_sessions VALUES ('s1', 'C:\\work\\proj', 0, 1800000000000);
                 INSERT INTO local_runtime_sessions VALUES ('s2', 'C:\\sandbox', 1, 1700000000000);
                 INSERT INTO local_runtime_token_usage (session_id, model, ts, input_tokens, output_tokens, reasoning_tokens, cache_read_tokens, cache_write_tokens) VALUES ('s1', 'custom_provider:magpie/stepfun-cn~deepseek-v4.1-flash', 1799999999000, 10, 20, 0, 30, 5);",
            )
            .unwrap();
        }
        let mut last_id = 0;
        let (events, touches) = minimax(&path, &mut last_id, 1_800_000_000).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].model, "stepfun-cn/deepseek-v4.1-flash");
        assert_eq!(events[0].project.as_deref(), Some("proj"));
        assert_eq!(events[0].usage.input, 10);
        assert_eq!(events[0].usage.output, 20);
        assert_eq!(events[0].usage.cache_read, 30);
        assert_eq!(events[0].usage.cache_write, 5);
        assert_eq!(events[0].usage.cost, None);
        assert_eq!(touches.len(), 1);
        assert_eq!(touches[0].session_id, "s1");

        // 增量：没有新行时不重复读取。
        let (events, _) = minimax(&path, &mut last_id, 1_800_000_000).unwrap();
        assert!(events.is_empty());
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute(
                "INSERT INTO local_runtime_token_usage (session_id, model, ts, input_tokens, output_tokens, reasoning_tokens, cache_read_tokens, cache_write_tokens) VALUES ('s2', 'minimax/MiniMax-M3.1-Flash', 1800000000000, 1, 2, 0, 0, 0)",
                [],
            )
            .unwrap();
        }
        let (events, _) = minimax(&path, &mut last_id, 1_800_000_000).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].model, "MiniMax-M3.1-Flash");
        assert_eq!(events[0].project, None);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn pi_desktop_reads_operations_with_shared_keys() {
        let path = temp_db("pi-desktop");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE projects (id INTEGER PRIMARY KEY, path TEXT);
                 CREATE TABLE sessions (id TEXT PRIMARY KEY, project_id INTEGER, updated_at INTEGER, deleted_at INTEGER);
                 CREATE TABLE turns (session_id TEXT, status TEXT, usage_json TEXT, started_at INTEGER, ended_at INTEGER);
                 INSERT INTO projects VALUES (1, 'C:\\work\\demo');
                 INSERT INTO sessions VALUES ('pd-1', 1, 1800000000000, NULL);
                 INSERT INTO turns VALUES ('pd-1', 'completed', '{\"operations\":[{\"operationId\":\"op-1\",\"modelId\":\"m-a\",\"inputTokens\":1,\"outputTokens\":2,\"cacheReadTokens\":3,\"cacheWriteTokens\":0,\"reasoningTokens\":0,\"costStatus\":\"estimated\",\"cost\":{\"total\":0.5},\"modelCall\":{\"durationMs\":1200,\"stopReason\":\"toolUse\"}},{\"operationId\":\"op-2\",\"modelId\":\"m-b\",\"inputTokens\":4,\"outputTokens\":5,\"cacheReadTokens\":0,\"cacheWriteTokens\":0,\"reasoningTokens\":1,\"costStatus\":\"unknown\"}]}', 1799999000000, 1799999010000);",
            )
            .unwrap();
        }
        let (events, touches) = pi_desktop(&path, 1_800_000_000).unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].ts, 1_799_999_010);
        assert_eq!(events[0].project.as_deref(), Some("demo"));
        assert_eq!(events[0].usage.cost, None);
        assert_eq!(events[0].latency_ms, Some(1200));
        assert!(events[0].key.is_some());
        assert_eq!(events[1].model, "m-b");
        assert_eq!(events[1].usage.cost, None);
        assert_eq!(touches.len(), 1);
        assert_eq!(touches[0].session_id, "pd-1");
        let _ = std::fs::remove_file(&path);
    }

    fn pb_varint(out: &mut Vec<u8>, mut value: u64) {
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
        pb_varint(out, u64::from(field << 3));
        pb_varint(out, value);
    }

    fn pb_bytes(out: &mut Vec<u8>, field: u32, bytes: &[u8]) {
        pb_varint(out, u64::from((field << 3) | 2));
        pb_varint(out, bytes.len() as u64);
        out.extend_from_slice(bytes);
    }

    fn pb_timestamp(secs: i64) -> Vec<u8> {
        let mut out = Vec::new();
        pb_uint(&mut out, 1, secs as u64);
        out
    }

    fn ag_usage(
        enum_id: u64,
        input: u64,
        output: u64,
        thinking: u64,
        response: u64,
        resp_id: &str,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        pb_uint(&mut out, 1, enum_id);
        pb_uint(&mut out, 2, input);
        pb_uint(&mut out, 3, output);
        pb_uint(&mut out, 5, 20);
        pb_uint(&mut out, 9, thinking);
        pb_uint(&mut out, 10, response);
        pb_bytes(&mut out, 11, resp_id.as_bytes());
        out
    }

    fn ag_step(ts: i64, usage: &[u8], enum_id: u64, gen_idx: u64, resp_id: &str) -> Vec<u8> {
        let mut out = Vec::new();
        pb_bytes(&mut out, 1, &pb_timestamp(ts));
        pb_bytes(&mut out, 9, usage);
        pb_uint(&mut out, 11, enum_id);
        let mut gen = Vec::new();
        pb_uint(&mut gen, 2, 1);
        pb_uint(&mut gen, 3, gen_idx);
        pb_bytes(&mut out, 20, &gen);
        pb_bytes(&mut out, 35, resp_id.as_bytes());
        out
    }

    #[test]
    fn antigravity_tracks_long_generation_and_counts_output_on_completion() {
        use crate::monitor::{Monitor, Roots};
        let dir = tempfile::tempdir().unwrap();
        let conn = Connection::open(dir.path().join("session.db")).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE steps (idx INTEGER PRIMARY KEY, step_type INTEGER, status INTEGER, metadata BLOB);
             CREATE TABLE gen_metadata (idx INTEGER PRIMARY KEY, data BLOB);",
        ).unwrap();
        let now = crate::monitor::now_secs();
        let mut context = Vec::new();
        pb_uint(&mut context, 1, 115539);
        pb_uint(&mut context, 4, 512000);
        let mut info = Vec::new();
        pb_bytes(&mut info, 10, &context);
        let mut chat = Vec::new();
        pb_bytes(&mut chat, 1, &vec![0; 1_020_000]);
        pb_bytes(&mut chat, 9, &info);
        pb_bytes(&mut chat, 11, &pb_timestamp(14));
        pb_bytes(&mut chat, 12, &pb_timestamp(3));
        pb_bytes(&mut chat, 19, b"gemini-4-neon-h");
        pb_bytes(&mut chat, 21, b"Gemini Neon (Medium)");
        let mut gen = Vec::new();
        pb_bytes(&mut gen, 1, &chat);
        conn.execute("INSERT INTO gen_metadata VALUES (0, ?1)", [gen])
            .unwrap();

        let mut usage = ag_usage(1533, 115369, 483, 296, 187, "first");
        pb_uint(&mut usage, 6, 24);
        let mut completed = Vec::new();
        pb_bytes(&mut completed, 1, &pb_timestamp(now - 85));
        pb_bytes(&mut completed, 7, &pb_timestamp(now - 68));
        pb_bytes(&mut completed, 9, &usage);
        pb_bytes(&mut completed, 20, &[]); // 生成记录索引 0 被省略。
        let mut pending = Vec::new();
        pb_bytes(&mut pending, 1, &pb_timestamp(now - 67));
        pb_bytes(&mut pending, 6, &pb_timestamp(now - 50));
        pb_uint(&mut pending, 11, 1533);
        conn.execute(
            "INSERT INTO steps VALUES (86,15,3,?1),(88,15,8,?2)",
            [&completed, &pending],
        )
        .unwrap();

        let mut roots = Roots::default();
        roots.push_sqlite(AgentKind::Antigravity, dir.path());
        let mut monitor = Monitor::with_roots(roots);
        let sample = monitor.snapshot_at(now).unwrap();
        assert_eq!(sample.history_count, 1);
        let row = &sample.requests[0];
        assert_eq!(row.actual.as_deref(), Some("gemini-4-neon-h"));
        assert_eq!(row.display_model.as_deref(), Some("Gemini Neon (Medium)"));
        assert_eq!(row.effort.as_deref(), Some("medium"));
        assert_eq!(row.model, "gemini-4-neon");
        assert_eq!(row.provider.as_deref(), Some("google-gemini"));
        assert_eq!(
            (row.first_ms, row.duration_ms, row.speed),
            (Some(14000), Some(17000), Some(161.0))
        );
        let ball = monitor.ball_at(now);
        assert_eq!(ball.generating_since, Some(now - 67));
        assert_eq!(ball.context_rate, Some(115539.0 / 512000.0));
        assert_eq!(ball.last_speed, Some(161.0));
        assert_eq!(ball.recent_tokens, 0);

        pb_bytes(&mut pending, 7, &pb_timestamp(now));
        pb_bytes(
            &mut pending,
            9,
            &ag_usage(1533, 500, 150, 10, 140, "second"),
        );
        conn.execute(
            "UPDATE steps SET status=3,metadata=?1 WHERE idx=88",
            [pending],
        )
        .unwrap();
        monitor.poll_live().unwrap();
        let ball = monitor.ball_at(now);
        assert_eq!(ball.generating_since, None);
        assert_eq!((ball.throughput, ball.recent_tokens), (30.0, 670));

        // 分支库里同一次响应不重复入账，新请求即使用量相同也必须保留。
        let branch = Connection::open(dir.path().join("branch.db")).unwrap();
        branch.execute_batch(
            "CREATE TABLE steps (idx INTEGER PRIMARY KEY, step_type INTEGER, status INTEGER, metadata BLOB);",
        ).unwrap();
        let other = ag_step(
            now,
            &ag_usage(1533, 500, 150, 10, 140, "third"),
            1533,
            0,
            "third",
        );
        branch
            .execute(
                "INSERT INTO steps VALUES (0,15,3,?1),(1,15,3,?2)",
                [&completed, &other],
            )
            .unwrap();
        assert_eq!(monitor.snapshot_at(now).unwrap().history_count, 3);
    }

    #[test]
    fn antigravity_db_reads_steps_incrementally_and_maps_models() {
        let dir = std::env::temp_dir().join(format!("tide-ag-db-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("conv-1.db");
        let now = 1_800_000_000i64;
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE steps (idx INTEGER PRIMARY KEY, step_type INTEGER, status INTEGER, metadata BLOB);
                 CREATE TABLE trajectory_metadata_blob (id TEXT PRIMARY KEY, data BLOB);
                 CREATE TABLE gen_metadata (idx INTEGER PRIMARY KEY, data BLOB);",
            )
            .unwrap();
            let mut folder = Vec::new();
            pb_bytes(&mut folder, 1, b"file:///c:/work/notes");
            let mut traj = Vec::new();
            pb_bytes(&mut traj, 1, &folder);
            pb_bytes(&mut traj, 2, &pb_timestamp(now - 100));
            conn.execute(
                "INSERT INTO trajectory_metadata_blob VALUES ('main', ?1)",
                [traj],
            )
            .unwrap();

            let usage1 = ag_usage(1532, 100, 50, 30, 20, "resp-1");
            let step1 = ag_step(now - 30, &usage1, 1532, 0, "resp-1");
            conn.execute("INSERT INTO steps VALUES (1, 15, 3, ?1)", [step1])
                .unwrap();
            // 已结束但无 usage 的轮次：直接跳过。
            conn.execute("INSERT INTO steps VALUES (2, 15, 6, NULL)", [])
                .unwrap();
            // 进行中的轮次：保留游标，等 metadata 落盘后重读。
            conn.execute("INSERT INTO steps VALUES (3, 15, 1, NULL)", [])
                .unwrap();
            // 未知枚举：从 gen_metadata 兜底读 responseModel。
            let mut chat = Vec::new();
            pb_uint(&mut chat, 3, 1999);
            pb_bytes(&mut chat, 19, b"gemini-5-future");
            let mut gen_row = Vec::new();
            pb_bytes(&mut gen_row, 1, &chat);
            conn.execute("INSERT INTO gen_metadata VALUES (1, ?1)", [gen_row])
                .unwrap();
        }
        let mut state = AntigravityState::default();
        let (events, touches) = antigravity_db(&path, &mut state, now).unwrap();
        assert_eq!(events.len(), 1);
        let event = &events[0];
        assert_eq!(event.ts, now - 30);
        assert_eq!(event.model, "gemini-4-neon-high");
        assert_eq!(event.session_id, "conv-1");
        assert_eq!(event.project.as_deref(), Some("notes"));
        assert_eq!(event.usage.input, 100);
        assert_eq!(event.usage.output, 50);
        assert_eq!(event.usage.cache_read, 20);
        assert_eq!(event.usage.cache_write, 0);
        assert_eq!(event.usage.reasoning, 30);
        assert_eq!(event.usage.messages, 1);
        assert!(event.key.is_some());
        assert!(touches.is_empty());

        // 没有新内容时不重复产出。
        let (events, _) = antigravity_db(&path, &mut state, now).unwrap();
        assert!(events.is_empty());

        // 进行中的轮次补上 metadata 后会被读到；未知枚举走 gen_metadata 兜底。
        let before = std::fs::metadata(&path).unwrap().modified().unwrap();
        {
            let conn = Connection::open(&path).unwrap();
            let usage2 = ag_usage(1999, 7, 8, 3, 5, "resp-2");
            let step3 = ag_step(now - 5, &usage2, 1999, 1, "resp-2");
            conn.execute(
                "UPDATE steps SET status = 3, metadata = ?1 WHERE idx = 3",
                [step3],
            )
            .unwrap();
        }
        // 还原修改时间：即使时间戳没有变化，指纹里的 change counter 仍应感知到写入。
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(before)
            .unwrap();
        let (events, _) = antigravity_db(&path, &mut state, now).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].model, "gemini-5-future");
        assert_eq!(events[0].usage.input, 7);
        assert_eq!(events[0].usage.output, 8);
        assert_eq!(events[0].usage.reasoning, 3);
        assert_eq!(events[0].ts, now - 5);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
