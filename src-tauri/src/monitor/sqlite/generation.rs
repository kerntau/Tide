//! 只读取反重力生成记录中的型号、耗时和上下文。按长度跳过消息、工具参数与系统提示。

use super::{parse_proto, proto_bytes, proto_varint, read_varint};
use crate::monitor::ContextUsage;
use rusqlite::{blob::Blob, Connection, MAIN_DB};
use std::ops::Range;

#[derive(Default)]
pub(super) struct Generation {
    pub actual: Option<String>,
    pub display: Option<String>,
    pub context: Option<ContextUsage>,
    pub first_ms: Option<u64>,
    pub stream_ms: Option<u64>,
}

// 最新生成记录可能有数 MB。读取字段头后直接跳到下一段，只为选中的短字段分配内存。
fn fields<'a>(
    blob: &'a Blob<'_>,
    mut span: Range<usize>,
) -> impl Iterator<Item = (u32, Range<usize>)> + 'a {
    std::iter::from_fn(move || {
        while !span.is_empty() {
            let mut header = [0; 20];
            let size = header.len().min(span.len());
            blob.read_at_exact(&mut header[..size], span.start).ok()?;
            let mut pos = 0;
            let tag = read_varint(&header[..size], &mut pos)?;
            let bytes = match tag & 7 {
                0 => {
                    read_varint(&header[..size], &mut pos)?;
                    0
                }
                1 => 8,
                2 => usize::try_from(read_varint(&header[..size], &mut pos)?).ok()?,
                5 => 4,
                _ => return None,
            };
            let start = span.start + pos;
            let end = start.checked_add(bytes)?;
            if end > span.end || tag < 8 {
                return None;
            }
            span.start = end;
            if tag & 7 == 2 {
                return Some((u32::try_from(tag >> 3).ok()?, start..end));
            }
        }
        None
    })
}

fn duration_ms(bytes: &[u8]) -> Option<u64> {
    let parts = parse_proto(bytes);
    let seconds = proto_varint(&parts, 1).unwrap_or(0);
    let nanos = proto_varint(&parts, 2).unwrap_or(0);
    (seconds <= 86_400 && nanos < 1_000_000_000).then(|| seconds * 1000 + nanos / 1_000_000)
}

fn context(bytes: &[u8]) -> Option<ContextUsage> {
    // ChatStartMetadata.context_window_metadata，不能将 max_output_tokens 当作上下文上限。
    let data = parse_proto(proto_bytes(&parse_proto(bytes), 10)?);
    let used = proto_varint(&data, 1)?;
    let limit = proto_varint(&data, 4)?;
    (used > 0 && limit > 0).then_some(ContextUsage { used, limit })
}

fn label(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?.trim();
    (!text.is_empty() && text.len() <= 160 && !text.chars().any(char::is_control))
        .then(|| text.to_owned())
}

/// 使用步骤引用的生成索引读取同一响应。压缩过的旧记录可能没有全部字段。
pub(super) fn read(conn: &Connection, index: i64, response_id: &str) -> Option<Generation> {
    let blob = conn
        .blob_open(MAIN_DB, "gen_metadata", "data", index, true)
        .ok()?;
    let (_, chat) = fields(&blob, 0..blob.len()).find(|(key, _)| *key == 1)?;
    let mut result = Generation::default();
    for (key, span) in fields(&blob, chat) {
        if !matches!(key, 4 | 9 | 11 | 12 | 19 | 21 | 22) || span.len() > 65536 {
            continue;
        }
        let mut data = vec![0; span.len()];
        blob.read_at_exact(&mut data, span.start).ok()?;
        match key {
            4 => {
                let usage = parse_proto(&data);
                if !response_id.is_empty()
                    && proto_bytes(&usage, 11)
                        .is_some_and(|id| !id.is_empty() && id != response_id.as_bytes())
                {
                    return None;
                }
            }
            9 => result.context = context(&data),
            11 => result.first_ms = duration_ms(&data),
            12 => result.stream_ms = duration_ms(&data),
            19 => result.actual = label(&data),
            21 => result.display = label(&data),
            22 if result.actual.is_none() => result.actual = label(&data),
            _ => {}
        }
    }
    Some(result)
}
