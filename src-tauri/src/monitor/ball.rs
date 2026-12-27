//! 悬浮球只汇总已选来源的近期事件，不复制历史明细或重算趋势图。
use super::{Monitor, Result, ACTIVE_SECS};
use serde::Serialize;

const SPEED_SECS: i64 = 5;

#[derive(Serialize)]
pub(crate) struct BallSummary {
    pub(super) today_tokens: u64,
    pub(super) recent_tokens: u64,
    pub(super) cache_hit_rate: Option<f64>,
    pub(super) throughput: f64,
    sessions: usize,
    pub(super) agent: Option<&'static str>,
    pub(super) model: Option<String>,
    provider: Option<String>,
    rate: Option<super::pricing::Rate>,
    price_issue: Option<super::pricing::PriceIssue>,
    last_cost: Option<f64>,
    turn_summary: bool,
    pub(super) context_rate: Option<f64>,
    pub(super) last_input: Option<u64>,
    last_activity: Option<i64>,
    sampled_at: i64,
}

impl Monitor {
    /// 先读取日志增量，再用同一个时间点计算所有窗口。
    pub(crate) fn ball_summary(&mut self) -> Result<BallSummary> {
        self.poll_live()?;
        Ok(self.ball_at(super::now_secs()))
    }

    pub(super) fn ball_at(&self, now: i64) -> BallSummary {
        let visible = |kind: super::AgentKind| self.requests.includes(kind.id());
        let today_tokens = self
            .agents
            .iter()
            .filter(|(kind, _)| visible(**kind))
            .map(|(_, agg)| agg.today.total_tokens())
            .sum();
        let mut sessions = 0;
        let current = self
            .sessions
            .values()
            .filter(|s| s.last_activity >= now - ACTIVE_SECS && visible(s.agent))
            .inspect(|_| sessions += 1)
            .max_by_key(|s| (s.last_event_ms, s.last_activity, std::cmp::Reverse(&s.id)));
        let context_rate = current
            .and_then(|s| self.session_context(s))
            .filter(|c| c.limit > 0)
            .map(|c| c.used as f64 / c.limit as f64);

        let mut recent_tokens = 0;
        let mut output = 0;
        let mut latest = None;
        // 归档和实时事件可能交错到达，不能在碰到第一条旧数据时停止。
        for event in &self.recent {
            if event.ts > now
                || event.ts <= now - ACTIVE_SECS
                || event.usage.messages == 0
                || !visible(event.agent)
            {
                continue;
            }
            if event.ts > now - SPEED_SECS {
                recent_tokens += event.usage.total_tokens();
                output += event.usage.output;
            }
            if current.is_some_and(|s| s.agent == event.agent && s.id == event.session) {
                let stamp = event
                    .telemetry
                    .request
                    .end
                    .filter(|ms| ms / 1000 == event.ts)
                    .unwrap_or_else(|| event.ts.saturating_mul(1000));
                if latest.is_none_or(|(ts, _)| stamp >= ts) {
                    latest = Some((stamp, event));
                }
            }
        }
        let last = latest.map(|(_, event)| event);
        let usage = last.map(|event| &event.usage);
        BallSummary {
            today_tokens,
            recent_tokens,
            throughput: output as f64 / SPEED_SECS as f64,
            sessions,
            agent: current.map(|s| s.agent.id()),
            model: last
                .map(|e| e.model.clone())
                .or_else(|| current.and_then(|s| s.model.clone())),
            provider: last
                .map(|e| e.telemetry.provider.clone())
                .unwrap_or_else(|| current.and_then(|s| s.provider.clone())),
            rate: last.and_then(|e| e.telemetry.rate),
            price_issue: last.and_then(|e| e.telemetry.price_issue),
            last_cost: usage.and_then(|u| u.cost),
            turn_summary: last.is_some_and(|e| e.telemetry.turn_summary),
            last_activity: current.map(|s| s.last_activity),
            cache_hit_rate: usage.and_then(|u| u.cache_hit_rate()),
            last_input: usage
                .map(|u| u.input + u.cache_read + u.cache_write)
                .filter(|t| *t > 0),
            context_rate,
            sampled_at: now,
        }
    }
}
