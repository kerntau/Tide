//! 按 Agent、模型和日志报告的渠道聚合近 10 分钟的性能样本。

use crate::monitor::{
    Activity, AgentKind, RecentEvent, Request, ACTIVE_SECS, ALERT_WINDOW_SECS, SLOW_MS,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, VecDeque};

/// 每项均值只采用有对应字段的样本，保留样本量以便判断覆盖率。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Timing {
    pub samples: u64,
    #[serde(default)]
    pub estimated: u64,
    pub mean_ms: Option<f64>,
}

impl Timing {
    fn add(&mut self, ms: Option<u64>, estimated: bool) {
        if let Some(ms) = ms {
            self.samples += 1;
            self.estimated += u64::from(estimated);
            let mean = self.mean_ms.unwrap_or_default();
            self.mean_ms = Some(mean + (ms as f64 - mean) / self.samples as f64);
        }
    }
}

/// 生成吞吐量采用 60 秒窗口；成功率只统计明确报告结果的请求。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Performance {
    pub agent: String,
    pub model: String,
    pub provider: Option<String>,
    pub throughput: f64,
    pub cost_per_minute: Option<f64>,
    pub latency: Timing,
    pub first_token: Timing,
    pub turn: Timing,
    pub outcomes: usize,
    pub success_rate: Option<f64>,
    pub successes: usize,
    pub cost_spike: bool,
    pub prior_cost_per_minute: Option<f64>,
    pub errors: usize,
    pub slow: usize,
    pub retries: usize,
    pub limited: usize,
    pub timeouts: usize,
}

pub(super) fn summarize(
    events: &VecDeque<RecentEvent>,
    requests: &HashMap<(AgentKind, u64), &Request>,
    now: i64,
    split_providers: bool,
) -> Vec<Performance> {
    let mut groups = BTreeMap::new();
    let baseline_minutes = (ALERT_WINDOW_SECS - ACTIVE_SECS) as f64 / 60.0;
    for event in events {
        if event.ts <= now - ALERT_WINDOW_SECS || event.ts > now {
            continue;
        }
        let data = &event.telemetry;
        if event.usage.messages == 0
            && !event.error
            && data.turn_ms.is_none()
            && data.first_token_ms.is_none()
        {
            continue;
        }
        let provider = super::group_provider(data.provider.as_deref(), split_providers);
        let key = (event.agent.id(), &event.model, provider);
        let row = groups.entry(key).or_insert_with(|| Performance {
            agent: event.agent.id().to_owned(),
            model: event.model.clone(),
            provider: provider.map(str::to_owned),
            ..Default::default()
        });
        if event.ts > now - ACTIVE_SECS {
            row.throughput += event.usage.output as f64 / ACTIVE_SECS as f64;
            row.cost_per_minute = crate::monitor::add_cost(row.cost_per_minute, event.usage.cost);
        } else {
            row.prior_cost_per_minute = crate::monitor::add_cost(
                row.prior_cost_per_minute,
                event.usage.cost.map(|cost| cost / baseline_minutes),
            );
        }
        let request = event.key.and_then(|key| requests.get(&(event.agent, key)));
        let latency = event.latency_ms.or_else(|| request?.duration_ms);
        let first = data.first_token_ms.or_else(|| request?.first_ms);
        row.latency.add(latency, event.latency_ms.is_none());
        row.turn.add(data.turn_ms, false);
        row.first_token.add(first, data.first_token_ms.is_none());
        let status = request.and_then(|r| r.status).or(data.request.status);
        let outcome = data
            .success
            .or_else(|| status.map(|code| (200..300).contains(&code)));
        if let Some(ok) = outcome {
            row.successes += usize::from(ok);
            row.outcomes += 1;
            row.success_rate = Some(row.successes as f64 / row.outcomes as f64);
        }
        row.errors += usize::from(event.error || outcome == Some(false));
        row.slow += usize::from(latency.is_some_and(|ms| ms >= SLOW_MS));
        row.retries += usize::from(data.activity == Activity::Retry);
        row.limited += usize::from(data.activity == Activity::Limited || status == Some(429));
        row.timeouts +=
            usize::from(data.activity == Activity::Timeout || matches!(status, Some(408 | 504)));
    }
    let mut rows: Vec<_> = groups.into_values().collect();
    // 同渠道同模型的前九分钟作为基线，排除冷启动和低额波动。
    for row in &mut rows {
        if let (Some(current), Some(baseline)) = (row.cost_per_minute, row.prior_cost_per_minute) {
            row.cost_spike = baseline > 0.0 && current >= 1.0 && current >= baseline * 5.0;
        }
    }
    rows.sort_by(|a, b| b.throughput.total_cmp(&a.throughput));
    rows
}

pub(super) fn alerts(rows: &[Performance], kind: AgentKind) -> Vec<String> {
    let mut alerts = Vec::new();
    for row in rows.iter().filter(|row| row.agent == kind.id()) {
        let model = if row.model.is_empty() {
            "未知模型"
        } else {
            &row.model
        };
        let mut details = Vec::new();
        for (count, label) in [
            (row.errors, "错误"),
            (row.limited, "限流"),
            (row.retries, "重试"),
            (row.timeouts, "超时"),
        ] {
            if count > 0 {
                details.push(format!("{label} {count} 次"));
            }
        }
        if row.cost_spike {
            details.push("近 1 分钟估算费用达到 1 美元且至少为此前 9 分钟均值的 5 倍".to_owned());
        }
        if !details.is_empty() {
            let source = row
                .provider
                .as_deref()
                .map(|p| format!(" · {p}"))
                .unwrap_or_default();
            alerts.push(format!(
                "{model}{source} · 近 10 分钟 {}",
                details.join("，")
            ));
        }
    }
    alerts
}
