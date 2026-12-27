//! 仅读取工作区 chatSessions 中的本地用量记录。
use super::parser::{path_to_string, ParsedEntry, SessionParseResult};
use chrono::{DateTime, Local};
use serde::de::{MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use std::borrow::Cow;
use std::fs;
use std::io::Read;
use std::path::Path;

fn parse_u64_value(value: Option<&Value>) -> u64 {
    match value {
        Some(Value::Number(num)) => num.as_u64().unwrap_or(0),
        Some(Value::String(text)) => text.trim().parse::<u64>().unwrap_or(0),
        _ => 0,
    }
}

fn parse_cursor_timestamp(value: Option<&Value>) -> Option<DateTime<Local>> {
    match value {
        Some(Value::Number(num)) => {
            let raw = num.as_i64()?;
            let (seconds, nanos) = if raw > 10_000_000_000 {
                (raw / 1_000, ((raw % 1_000) * 1_000_000) as u32)
            } else {
                (raw, 0)
            };
            let utc = chrono::DateTime::<chrono::Utc>::from_timestamp(seconds, nanos)?;
            Some(utc.with_timezone(&Local))
        }
        Some(Value::String(text)) => {
            if let Ok(raw) = text.trim().parse::<i64>() {
                return parse_cursor_timestamp(Some(&Value::Number(raw.into())));
            }
            chrono::DateTime::parse_from_rfc3339(text)
                .map(|dt| dt.with_timezone(&Local))
                .ok()
        }
        _ => None,
    }
}

fn parse_cursor_usage_from_object(
    map: &serde_json::Map<String, Value>,
) -> Option<(u64, u64, u64, u64)> {
    let input = parse_u64_value(
        map.get("inputTokens")
            .or_else(|| map.get("input_tokens"))
            .or_else(|| map.get("promptTokens"))
            .or_else(|| map.get("prompt_tokens")),
    );
    let output = parse_u64_value(
        map.get("outputTokens")
            .or_else(|| map.get("output_tokens"))
            .or_else(|| map.get("completionTokens"))
            .or_else(|| map.get("completion_tokens")),
    );
    let cache_read = parse_u64_value(
        map.get("cacheReadTokens")
            .or_else(|| map.get("cache_read_tokens"))
            .or_else(|| map.get("cached_input_tokens")),
    );
    let cache_write = parse_u64_value(
        map.get("cacheWriteTokens")
            .or_else(|| map.get("cache_write_tokens"))
            .or_else(|| map.get("cache_creation_input_tokens")),
    );

    if input == 0 && output == 0 && cache_read == 0 && cache_write == 0 {
        None
    } else {
        Some((input, output, cache_read, cache_write))
    }
}

fn collect_cursor_entries_from_value(
    value: &Value,
    session_key: &str,
    entries: &mut Vec<ParsedEntry>,
) {
    match value {
        Value::Object(map) => {
            let usage_map = map
                .get("tokenUsage")
                .and_then(Value::as_object)
                .or_else(|| map.get("usage").and_then(Value::as_object))
                .or(Some(map));

            if let Some(tokens_obj) = usage_map {
                if let Some((input, output, cache_read, cache_write)) =
                    parse_cursor_usage_from_object(tokens_obj)
                {
                    let timestamp = parse_cursor_timestamp(
                        map.get("timestamp")
                            .or_else(|| map.get("time"))
                            .or_else(|| map.get("createdAt"))
                            .or_else(|| map.get("created_at")),
                    )
                    .unwrap_or_else(Local::now);
                    let model = map
                        .get("model")
                        .or_else(|| map.get("modelName"))
                        .or_else(|| map.get("model_name"))
                        .and_then(Value::as_str)
                        .unwrap_or("cursor-unknown")
                        .to_string();
                    let unique_hash = map
                        .get("id")
                        .or_else(|| map.get("eventId"))
                        .and_then(Value::as_str)
                        .map(ToString::to_string);
                    entries.push(ParsedEntry {
                        timestamp,
                        model: model.into(),
                        input_tokens: input,
                        output_tokens: output,
                        cache_creation_5m_tokens: 0,
                        cache_creation_1h_tokens: cache_write,
                        cache_read_tokens: cache_read,
                        web_search_requests: 0,
                        billed_cost: None,
                        unique_hash: unique_hash.map(Into::into),
                        session_key: session_key.into(),
                        agent_scope: crate::stats::subagent::AgentScope::Main,
                        session_meta: None,
                    });
                }
            }

            for (key, nested) in map {
                if key == "tokenUsage" || key == "usage" {
                    continue;
                }
                collect_cursor_entries_from_value(nested, session_key, entries);
            }
        }
        Value::Array(values) => {
            for nested in values {
                collect_cursor_entries_from_value(nested, session_key, entries);
            }
        }
        _ => {}
    }
}

// Cursor rewrites whole documents, and usage may be nested under arbitrary keys.
// Walk the complete JSON, retaining the fields the collector reads and only
// the other branches that contain any of those fields. In particular, large
// conversation strings and tool payloads need not become owned Values.
struct CursorUsageTree(Value);

impl<'de> Deserialize<'de> for CursorUsageTree {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct UsageVisitor;

        impl<'de> Visitor<'de> for UsageVisitor {
            type Value = CursorUsageTree;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a Cursor session JSON value")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                // Borrow unescaped keys from the input. Escaped keys still
                // compare by decoded value, including for duplicate handling.
                #[derive(Deserialize)]
                #[serde(transparent)]
                struct Key<'a>(#[serde(borrow)] Cow<'a, str>);

                let mut fields = serde_json::Map::new();
                while let Some(Key(key)) = map.next_key()? {
                    if matches!(
                        key.as_ref(),
                        "tokenUsage"
                            | "usage"
                            | "timestamp"
                            | "time"
                            | "createdAt"
                            | "created_at"
                            | "model"
                            | "modelName"
                            | "model_name"
                            | "id"
                            | "eventId"
                            | "inputTokens"
                            | "input_tokens"
                            | "promptTokens"
                            | "prompt_tokens"
                            | "outputTokens"
                            | "output_tokens"
                            | "completionTokens"
                            | "completion_tokens"
                            | "cacheReadTokens"
                            | "cache_read_tokens"
                            | "cached_input_tokens"
                            | "cacheWriteTokens"
                            | "cache_write_tokens"
                            | "cache_creation_input_tokens"
                    ) {
                        // Even a null or non-scalar field can shadow an alias.
                        fields.insert(key.into_owned(), map.next_value()?);
                    } else {
                        let CursorUsageTree(child) = map.next_value()?;
                        if child.is_null() {
                            // serde_json::Value keeps the last duplicate key.
                            fields.remove(key.as_ref());
                        } else {
                            fields.insert(key.into_owned(), child);
                        }
                    }
                }
                Ok(CursorUsageTree(if fields.is_empty() {
                    Value::Null
                } else {
                    Value::Object(fields)
                }))
            }

            fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self::Value, S::Error> {
                let mut children = Vec::new();
                while let Some(CursorUsageTree(child)) = seq.next_element()? {
                    if !child.is_null() {
                        children.push(child);
                    }
                }
                Ok(CursorUsageTree(if children.is_empty() {
                    Value::Null
                } else {
                    Value::Array(children)
                }))
            }

            fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
                Ok(CursorUsageTree(Value::Null))
            }

            fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
                Ok(CursorUsageTree(Value::Null))
            }

            fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
                Ok(CursorUsageTree(Value::Null))
            }

            fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
                Ok(CursorUsageTree(Value::Null))
            }

            fn visit_str<E>(self, _: &str) -> Result<Self::Value, E> {
                Ok(CursorUsageTree(Value::Null))
            }

            fn visit_unit<E>(self) -> Result<Self::Value, E> {
                Ok(CursorUsageTree(Value::Null))
            }
        }

        deserializer.deserialize_any(UsageVisitor)
    }
}

pub(crate) fn parse_cursor_session_file(path: &Path) -> SessionParseResult {
    tracing::trace!(path = %path.display(), "opening file (cursor session)");
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) => {
            tracing::warn!(
                path = %path_to_string(path),
                error = %error,
                "Failed to open Cursor chat session file"
            );
            return (Vec::new(), Vec::new(), 0, false);
        }
    };
    let mut content = Vec::new();
    if let Err(error) = file.read_to_end(&mut content) {
        tracing::warn!(path = %path_to_string(path), %error, "Failed to read Cursor chat session file");
        return (Vec::new(), Vec::new(), 0, false);
    }
    let (content, lines_read) = match std::str::from_utf8(&content) {
        Ok(text) => (Cow::Borrowed(text), text.lines().count()),
        Err(_) => {
            // Keep the previous recovery behavior: discard invalid UTF-8
            // lines and try the remaining document before parsing line by line.
            let mut text = String::new();
            let mut lines_read = 0;
            for line in content.split_inclusive(|&byte| byte == b'\n') {
                lines_read += 1;
                if let Ok(line) = std::str::from_utf8(line) {
                    text.push_str(line);
                }
            }
            (Cow::Owned(text), lines_read)
        }
    };
    let session_key = format!("cursor-file:{}", path_to_string(path));

    let mut entries = Vec::new();
    if let Ok(CursorUsageTree(value)) = serde_json::from_str(&content) {
        collect_cursor_entries_from_value(&value, &session_key, &mut entries);
    } else {
        let mut parsed_lines = 0usize;
        for line in content.lines() {
            if let Ok(CursorUsageTree(value)) = serde_json::from_str(line) {
                parsed_lines += 1;
                collect_cursor_entries_from_value(&value, &session_key, &mut entries);
            }
        }
        if parsed_lines == 0 && lines_read > 0 {
            tracing::warn!(
                path = %path_to_string(path),
                lines_read,
                "Cursor chat session file could not be parsed as JSON"
            );
        }
    }

    (entries, Vec::new(), lines_read, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Compare against the full Value parser, including order and alias
    // behavior. All fixture entries have deterministic timestamps.
    fn assert_same_entries(actual: &[ParsedEntry], expected: &[ParsedEntry]) {
        assert_eq!(actual.len(), expected.len());
        for (a, b) in actual.iter().zip(expected) {
            assert_eq!(a.timestamp, b.timestamp);
            assert_eq!(a.model, b.model);
            assert_eq!(a.unique_hash, b.unique_hash);
            assert_eq!(a.session_key, b.session_key);
            assert_eq!(a.agent_scope, b.agent_scope);
            assert_eq!(a.billed_cost, b.billed_cost);
            assert!(a.session_meta.is_none() && b.session_meta.is_none());
            let tokens = |e: &ParsedEntry| {
                [
                    e.input_tokens,
                    e.output_tokens,
                    e.cache_read_tokens,
                    e.cache_creation_5m_tokens,
                    e.cache_creation_1h_tokens,
                    e.web_search_requests,
                ]
            };
            assert_eq!(tokens(a), tokens(b));
        }
    }

    #[test]
    fn cursor_rewritten_document_matches_full_json_parser() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        let key = format!("cursor-file:{}", path_to_string(&path));
        let initial = r#"{
            "z": [{"timestamp":1800000000,"tokenUsage":null,"usage":{"inputTokens":12}}],
            "duplicate": {"timestamp":1800000000,"inputTokens":13},
            "duplica\u0074e": "last value wins",
            "messages": [{"created_at":"1800000000123","input_tokens":" 14 ","model":null,"modelName":"ignored","id":null,"eventId":"ignored", "tool":{"timestamp":1800000000,"outputTokens":15}},
                         {"time":"2027-01-15T08:00:00Z","tokenUsage":{"inputTokens":null,"prompt_tokens":16,"cache_read_tokens":17,"cache_creation_input_tokens":18},"usage":{"inputTokens":99}}],
            "a": {"timestamp": 1800000000,"usage":{"inputTokens":21,"nested":{"timestamp":1800000000,"outputTokens":99}},"model":[{"timestamp":1800000000,"outputTokens":22}]}
        }"#;
        for document in [initial.to_string(), initial.replace(" 14 ", " 24 ")] {
            fs::write(&path, &document).unwrap();
            let (actual, changes, lines_read, opened) = parse_cursor_session_file(&path);
            let mut expected = Vec::new();
            collect_cursor_entries_from_value(
                &serde_json::from_str(&document).unwrap(),
                &key,
                &mut expected,
            );
            assert_eq!(expected.len(), 6);
            assert_same_entries(&actual, &expected);
            assert!(changes.is_empty() && opened);
            assert_eq!(lines_read, document.lines().count());
        }
    }

    #[test]
    fn cursor_recovers_bad_lines_and_counts_original_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        let records = [
            r#"{"timestamp":1800000000,"inputTokens":1}"#,
            r#"{"timestamp":1800000001,"outputTokens":2}"#,
        ];
        let mut content = format!("{}\r\ninvalid json\n\n", records[0]).into_bytes();
        content.extend_from_slice(b"\xff\n");
        content.extend_from_slice(records[1].as_bytes());
        fs::write(&path, content).unwrap();
        let (actual, _, lines_read, opened) = parse_cursor_session_file(&path);
        let key = format!("cursor-file:{}", path_to_string(&path));
        let mut expected = Vec::new();
        for record in records {
            collect_cursor_entries_from_value(
                &serde_json::from_str(record).unwrap(),
                &key,
                &mut expected,
            );
        }
        assert_same_entries(&actual, &expected);
        assert_eq!(lines_read, 5);
        assert!(opened);
    }
}
