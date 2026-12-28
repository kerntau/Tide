//! 从 Codex 会话还原单次响应。计时移植自 CC Switch，双记录关联参考 tokscale、TokenTracker。
use super::{label, millis, Metadata};
use crate::monitor::Usage;
use serde_json::Value;
use std::collections::VecDeque;

#[derive(Default, Debug)]
pub(crate) struct CodexState {
    turn: Option<String>,
    boundary: Option<i64>,
    start: Option<i64>,
    first: Option<i64>,
    last_output: Option<i64>,
    last_tool: Option<i64>,
    last_count: Option<i64>,
    requested: Option<String>,
    effort: Option<String>,
    pending_record: bool,
    totals: VecDeque<[u64; 6]>,
}

// TokenTracker 的累计用量签名。缓存、推理都是原始输入或输出的子项。
fn counts(v: &Value) -> [u64; 6] {
    let read = |v: &Value, key: &str| v[key].as_u64().unwrap_or_default().min(1_000_000_000_000);
    let details = &v["input_tokens_details"];
    let writes = &details["cache_write_tokens_details"];
    let long = read(v, "cache_write_12h_input_tokens").max(read(writes, "ttl_12h_tokens"));
    [
        read(v, "input_tokens"),
        read(v, "output_tokens"),
        read(v, "cached_input_tokens")
            .max(read(v, "cache_read_input_tokens"))
            .max(read(details, "cached_tokens")),
        read(v, "cache_write_input_tokens")
            .max(read(v, "cache_creation_input_tokens"))
            .max(read(details, "cache_write_tokens"))
            .max(read(writes, "ttl_30m_tokens") + long),
        read(v, "reasoning_output_tokens")
            .max(read(&v["output_tokens_details"], "reasoning_tokens")),
        long,
    ]
}

// https://developers.openai.com/api/docs/guides/prompt-caching
// 输入总量包含互斥的缓存读取和写入。两项都要扣除，避免再次按普通输入计价。
fn split_usage(counts: [u64; 6], includes_reasoning: bool) -> (Usage, u64) {
    let [input, output, cache_read, cache_write, reasoning, long] = counts;
    // 累计差值跨过压缩边界时可能出现不一致的缓存子项，以完整输入总量为上限。
    let cache_read = cache_read.min(input);
    let cache_write = cache_write.min(input - cache_read);
    (
        Usage {
            input: input.saturating_sub(cache_read).saturating_sub(cache_write),
            output: if includes_reasoning {
                output
            } else {
                output + reasoning
            },
            cache_read,
            cache_write,
            reasoning,
            messages: 1,
            cost: None,
        },
        long.min(cache_write),
    )
}

impl CodexState {
    /// 已见过的原生响应只参与配对，不产生第二笔用量。
    pub(crate) fn confirm_record(&mut self) {
        self.pending_record = true;
    }

    /// 新版单次响应与旧版累计差值共用同一口径。
    pub(crate) fn response_usage(value: &Value) -> (Usage, u64) {
        split_usage(counts(value), true)
    }

    pub fn observe(&mut self, value: &Value) {
        let p = &value["payload"];
        let sub = p["type"].as_str().unwrap_or_default();
        let ts = millis(&value["timestamp"]);
        match value["type"].as_str().unwrap_or_default() {
            "turn_context" => {
                self.boundary = self.boundary.max(ts);
                if let Some(turn) = label(&p["turn_id"]) {
                    self.turn = Some(turn);
                }
                self.requested = label(&p["model"]);
                self.effort = label(&p["effort"])
                    .or_else(|| label(&p["reasoning_effort"]))
                    .or_else(|| label(&p["reasoning"]["effort"]))
                    .or_else(|| label(&p["collaboration_mode"]["settings"]["reasoning_effort"]));
            }
            "event_msg" if matches!(sub, "task_started" | "turn_started" | "turn_aborted") => {
                self.turn = label(&p["turn_id"]);
                self.reset(ts);
                self.pending_record = false;
            }
            "event_msg"
                if sub == "item_completed"
                    && matches!(
                        p["item"]["type"].as_str(),
                        Some("Reasoning" | "AgentMessage")
                    ) =>
            {
                if let Some(at) = p["started_at_ms"].as_i64() {
                    self.first = Some(self.first.map_or(at, |old| old.min(at)));
                }
            }
            "response_item"
                if sub.ends_with("_output") || (sub == "message" && p["role"] != "assistant") =>
            {
                self.boundary = self.boundary.max(ts);
                if self.last_output.is_some() && sub.ends_with("_output") {
                    self.last_tool = ts;
                }
            }
            "response_item" if sub == "message" || sub == "reasoning" || sub.ends_with("_call") => {
                if self.start.is_none()
                    && self
                        .last_count
                        .zip(ts)
                        .is_some_and(|(last, now)| now - last <= 100)
                {
                    return;
                }
                self.start = self.start.or(self.boundary);
                self.last_output = ts;
                self.last_tool = None;
            }
            _ => {}
        }
    }

    fn reset(&mut self, ts: Option<i64>) {
        self.boundary = ts;
        self.start = None;
        self.first = None;
        self.last_output = None;
        self.last_tool = None;
    }

    pub fn failure(&mut self, value: &Value) -> Metadata {
        let end = millis(&value["timestamp"]);
        let meta = Metadata {
            turn: label(&value["payload"]["turn_id"]).or_else(|| self.turn.clone()),
            requested: self.requested.clone(),
            effort: self.effort.clone(),
            start: self.start.or(self.boundary),
            end,
            first: self.first,
            ..Default::default()
        };
        self.reset(end);
        meta
    }

    pub fn finish(&mut self, value: &Value, record: bool) -> Metadata {
        let p = &value["payload"];
        let ts = millis(&value["timestamp"]);
        let after_tool = self
            .last_tool
            .zip(ts)
            .is_some_and(|(tool, end)| (0..=100).contains(&(end - tool)));
        let result = Metadata {
            turn: label(&p["turn_id"]).or_else(|| self.turn.clone()),
            requested: self.requested.clone(),
            effort: label(&p["response"]["reasoning"]["effort"])
                .or_else(|| label(&p["response"]["reasoning_effort"]))
                .or_else(|| label(&p["info"]["response"]["reasoning"]["effort"]))
                .or_else(|| label(&p["info"]["reasoning_effort"]))
                .or_else(|| label(&p["reasoning_effort"]))
                .or_else(|| label(&p["reasoning"]["effort"]))
                .or_else(|| label(&p["effort"]))
                .or_else(|| self.effort.clone()),
            sent: label(&p["sent_model"]),
            actual: label(&p["response"]["model"]).or_else(|| label(&p["actual_model"])),
            start: self.start.or(self.boundary),
            first: self.first,
            end: if !record && after_tool {
                self.last_output
            } else {
                ts
            },
            status: p["status_code"]
                .as_u64()
                .and_then(|s| u16::try_from(s).ok()),
        };
        self.pending_record = record;
        if !record {
            self.last_count = ts;
        }
        self.reset(ts.max(self.boundary));
        result
    }

    /// 新版每次响应后的 token_count 只更新累计基线；旧版优先取 last，再按累计差值回退。
    pub fn legacy(&mut self, value: &Value) -> Option<(Usage, u64, Metadata)> {
        let info = &value["payload"]["info"];
        if !info.is_object() {
            return None;
        }
        let mut delta = counts(&info["last_token_usage"]);
        let total = counts(&info["total_token_usage"]);
        let duplicate = self.pending_record || (total != [0; 6] && self.totals.contains(&total));
        if total != [0; 6] && !self.totals.contains(&total) {
            if delta == [0; 6] && !info["last_token_usage"].is_object() {
                let prior = self.totals.back().copied().unwrap_or_default();
                if total[0] >= prior[0] && total[1] >= prior[1] {
                    delta = std::array::from_fn(|i| total[i].saturating_sub(prior[i]));
                }
            }
            self.totals.push_back(total);
            if self.totals.len() > 32 {
                self.totals.pop_front();
            }
        }
        let meta = self.finish(value, false);
        if duplicate || delta == [0; 6] {
            return None;
        }
        let (usage, long) = split_usage(delta, info["last_usage_includes_reasoning"] != false);
        Some((usage, long, meta))
    }
}
