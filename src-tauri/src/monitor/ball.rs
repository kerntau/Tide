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
    pub(super) last_speed: Option<f64>,
    pub(super) generating_since: Option<i64>,
    streaming: bool,
    display_model: Option<String>,
    response_model: Option<String>,
    effort: Option<String>,
    context: Option<super::ContextUsage>,
    sessions: usize,
    pub(super) active_agents: Vec<&'static str>,
    pub(super) session: Option<String>,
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
    pub(crate) fn ball_summary(&mut self, incremental: bool) -> Result<Option<BallSummary>> {
        self.poll_live()?;
        Ok(self.ball_update(super::now_secs(), incremental))
    }

    // 同一秒内仍继续读新增记录，但不重复汇总、序列化和重绘未变的指标。
    pub(super) fn ball_update(&mut self, now: i64, incremental: bool) -> Option<BallSummary> {
        let stamp = (now, self.changes, self.requests.revision);
        if incremental && self.last_ball == Some(stamp) {
            return None;
        }
        self.last_ball = Some(stamp);
        Some(self.ball_at(now))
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
        let mut active_agents = Vec::new();
        let current = self
            .sessions
            .values()
            .filter(|s| {
                s.last_activity > now - ACTIVE_SECS && s.last_activity <= now && visible(s.agent)
            })
            .inspect(|session| {
                sessions += 1;
                let id = session.agent.id();
                if !active_agents.contains(&id) {
                    active_agents.push(id);
                }
            })
            .max_by_key(|s| {
                let time = if s.pending.is_some() {
                    s.last_event_ms.max(s.last_activity.saturating_mul(1000))
                } else {
                    s.last_event_ms
                };
                (
                    time,
                    s.last_activity,
                    std::cmp::Reverse(&s.id),
                    std::cmp::Reverse(s.agent.id()),
                )
            });
        // 会话按哈希表顺序访问。并发时固定图标顺序，最新响应仍单独决定面板内容。
        active_agents.sort_unstable();
        let pending = current.and_then(|s| s.pending);
        let context = current
            .and_then(|s| self.session_context(s))
            .filter(|c| c.limit > 0);
        let context_rate = context.map(|c| c.used as f64 / c.limit as f64);

        let mut recent_tokens = 0;
        let mut output = 0;
        let mut latest = None;
        // 归档和实时事件可能交错到达，不能在碰到第一条旧数据时停止。
        for event in &self.recent {
            if event.ts > now
                || (event.ts <= now - ACTIVE_SECS && pending.is_none())
                || event.usage.messages == 0
                || !visible(event.agent)
            {
                continue;
            }
            if event.ts > now - SPEED_SECS {
                recent_tokens += event.usage.total_tokens();
                output += event.usage.output;
            }
            // 切换模型后不能把旧模型的命中、单价和速度拼在新模型上。并发响应与速览按相同顺序取最新。
            if current.is_some_and(|s| {
                s.agent == event.agent
                    && s.id == event.session
                    && s.model.as_ref().is_none_or(|model| model == &event.model)
                    && s.provider
                        .as_ref()
                        .is_none_or(|p| Some(p) == event.telemetry.provider.as_ref())
            }) {
                let stamp = (event.stamp(), event.request_index);
                if latest.is_none_or(|(ts, _)| stamp >= ts) {
                    latest = Some((stamp, event));
                }
            }
        }
        let last = latest.map(|(_, event)| event);
        let usage = last.map(|event| &event.usage);
        let request = last.and_then(|event| self.requests.for_event(event));
        BallSummary {
            today_tokens,
            recent_tokens,
            throughput: output as f64 / SPEED_SECS as f64,
            last_speed: request.and_then(|row| row.speed),
            generating_since: pending.map(|p| p.started_ms / 1000),
            streaming: pending.is_some_and(|p| p.streaming),
            display_model: request.and_then(|row| row.display_model.clone()),
            response_model: request.and_then(|row| row.actual.clone()),
            effort: request.and_then(|row| row.effort.clone()),
            context,
            sessions,
            active_agents,
            session: current
                .filter(|s| self.requests.has_session(s.agent, &s.id))
                .map(|s| s.id.clone()),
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
