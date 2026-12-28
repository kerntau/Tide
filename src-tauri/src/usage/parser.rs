use crate::commands::period::PeriodBounds;
use crate::models::{
    ActiveBlock, ChartBucket, ChartSegment, ModelRateSummary, ModelSummary, UsagePayload,
};
use crate::monitor::{group_provider, Request};
use crate::stats::change::ParsedChangeEvent;
use crate::stats::project::{
    aggregate_project_stats, project_chart_buckets, ChartRow, SessionMeta,
};
use chrono::{DateTime, Duration, Local, NaiveDate, Timelike};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;

#[derive(Clone)]
pub struct ParsedEntry {
    pub timestamp: DateTime<Local>,
    pub model: Arc<str>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_creation_5m_tokens: u64,
    pub cache_creation_1h_tokens: u64,
    pub cache_read_tokens: u64,
    pub web_search_requests: u64,
    /// Provider-reported USD amount; absent means estimate with the billing key.
    pub billed_cost: Option<f64>,
    pub unique_hash: Option<Arc<str>>,
    pub session_key: Arc<str>,
    pub agent_scope: crate::stats::subagent::AgentScope,
    /// Working directory and title of the session (Claude and Codex only).
    pub session_meta: Option<Arc<crate::stats::project::SessionMeta>>,
}

impl ParsedEntry {
    pub fn pricing_available(&self) -> bool {
        self.billed_cost.is_some()
            || crate::usage::pricing::pricing_available_for_raw_model(&self.model)
    }

    /// Provider-reported cost, or a speed-specific estimate in USD.
    pub fn cost_usd(&self) -> f64 {
        self.priced().0
    }

    /// [`Self::cost_usd`] and [`Self::pricing_available`] from one lookup.
    pub fn priced(&self) -> (f64, bool) {
        if let Some(cost) = self.billed_cost {
            return (cost, true);
        }
        crate::usage::pricing::price_row(
            &self.model,
            self.input_tokens,
            self.output_tokens,
            self.cache_creation_5m_tokens,
            self.cache_creation_1h_tokens,
            self.cache_read_tokens,
            self.web_search_requests,
        )
    }

    pub fn total_tokens(&self) -> u64 {
        self.input_tokens
            + self.output_tokens
            + self.cache_creation_5m_tokens
            + self.cache_creation_1h_tokens
            + self.cache_read_tokens
    }
}

pub(crate) fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

pub(crate) type SessionParseResult = (Vec<ParsedEntry>, Vec<ParsedChangeEvent>, usize, bool);

// ─────────────────────────────────────────────────────────────────────────────
// Hour label helper
// ─────────────────────────────────────────────────────────────────────────────

pub(crate) fn format_hour(h: u32) -> String {
    match h {
        0 => "12AM".into(),
        1..=11 => format!("{}AM", h),
        12 => "12PM".into(),
        _ => format!("{}PM", h - 12),
    }
}

fn truncate_hour(ts: DateTime<Local>) -> DateTime<Local> {
    ts.with_minute(0)
        .and_then(|t| t.with_second(0))
        .and_then(|t| t.with_nanosecond(0))
        .unwrap_or(ts)
}

/// 对已计价的响应按时间及展示维度汇总，不能拿拼接的显示名再次查价。
#[derive(Default)]
struct Bucket {
    total: f64,
    rows: BTreeMap<String, SegmentAgg>,
}

#[derive(Default)]
struct SegmentAgg {
    name: String,
    provider: Option<String>,
    cost: f64,
    tokens: u64,
    unpriced: bool,
    rates: Vec<ModelRateSummary>,
}

impl SegmentAgg {
    // 仅模型合计需要费率明细，时间轴上的每个点不再复制一份。
    fn add_model(&mut self, row: &Request) {
        self.add(row);
        let cost = row.usage.cost.unwrap_or_default();
        let tokens = row.usage.total_tokens();
        if let Some(band) = self.rates.iter_mut().find(|b| {
            b.rate == row.rate
                && b.issue == row.price_issue
                && b.agent == row.agent
                && b.effort == row.effort
        }) {
            band.count += 1;
            band.confirmed += u64::from(row.actual.is_some());
            band.tokens += tokens;
            band.cost += cost;
        } else {
            self.rates.push(ModelRateSummary {
                agent: row.agent.clone(),
                effort: row.effort.clone(),
                confirmed: u64::from(row.actual.is_some()),
                rate: row.rate,
                issue: row.price_issue,
                count: 1,
                tokens,
                cost,
            });
        }
    }

    fn add(&mut self, row: &Request) {
        self.cost += row.usage.cost.unwrap_or_default();
        self.tokens += row.usage.total_tokens();
        self.unpriced |= row.usage.cost.is_none();
    }
}

pub(crate) fn entry_archive_hour(entry: &ParsedEntry) -> (NaiveDate, u8) {
    (entry.timestamp.date_naive(), entry.timestamp.hour() as u8)
}

impl Bucket {
    fn into_chart(self, sort_key: String, period: &str) -> ChartBucket {
        ChartBucket {
            label: super::device_aggregation::bucket_label_for_key(&sort_key, period),
            sort_key,
            total: self.total,
            segments: self
                .rows
                .into_iter()
                .map(|(model_key, row)| ChartSegment {
                    model: match row.provider {
                        Some(source) => format!("{} · {source}", row.name),
                        None => row.name,
                    },
                    model_key,
                    cost: row.cost,
                    tokens: row.tokens,
                    pricing_available: !row.unpriced,
                })
                .collect(),
        }
    }
}

/// 基于已去重的本地记录生成原生 TokenMonitor 图表。按用量落盘时间归属周期，
/// 请求开始时间只用于明细显示。会话键加来源前缀，避免不同 Agent 的编号相撞。
pub(crate) fn aggregate_period<'a>(
    rows: impl IntoIterator<Item = &'a Request>,
    provider: &str,
    period: &str,
    bounds: PeriodBounds,
    split_providers: bool,
    include_projects: bool,
) -> UsagePayload {
    use super::device_aggregation::{bucket_key_for_local, BucketKeys};
    let start = bounds.range_start;
    let end = bounds.range_end;
    let (since, until) = bounds.request_window();
    let mut has_earlier_data = false;
    let mut project_available = false;
    let mut sources = std::collections::BTreeSet::new();
    let mut by_agent = BTreeMap::<String, Bucket>::new();
    let need_local_time = include_projects || matches!(period, "5h" | "day");
    let mut sessions = HashMap::new();
    let mut projects = HashMap::new();
    let mut models = HashMap::new();
    let mut groups = BTreeMap::<String, SegmentAgg>::new();
    let mut buckets = BTreeMap::<String, Bucket>::new();
    let mut keys = BucketKeys::default();
    let mut total_cost = 0.0;
    let mut unpriced_tokens = 0;
    let mut total_tokens = 0;
    let mut total_input = 0;
    let mut total_output = 0;
    let mut cache_write_1h_tokens = 0;
    let mut entries = Vec::new();
    let mut cache_read_tokens = 0;
    let mut cache_write_5m_tokens = 0;
    for row in rows {
        if row.usage.messages == 0 || (provider != "all" && provider != row.agent) {
            continue;
        }
        if row.recorded_at < since {
            has_earlier_data = true;
            continue;
        }
        if row.recorded_at >= until {
            continue;
        }
        let timestamp = if need_local_time {
            let Some(ts) = DateTime::from_timestamp(row.recorded_at, 0) else {
                continue;
            };
            Some(ts.with_timezone(&Local))
        } else {
            None
        };
        project_available |= row.project.is_some();
        let session = sessions
            .entry((&row.agent, &row.session))
            .or_insert_with(|| {
                include_projects.then(|| Arc::<str>::from(format!("{}:{}", row.agent, row.session)))
            });
        let source = group_provider(row.provider.as_deref(), split_providers);
        let (model, key, label) = models
            .entry((row.model.as_str(), source))
            .or_insert_with(|| {
                let key = match source {
                    Some(name) => format!("{}\x1f{name}", row.model),
                    None => row.model.clone(),
                };
                // 未知别名可能被上游规则缩成同一个系列名，保留原有区分信息。
                let label = if row.usage.cost.is_none() {
                    row.model.clone()
                } else {
                    crate::models::known_model_from_raw(&row.model).display_name
                };
                (Arc::<str>::from(row.model.as_str()), key, label)
            });
        let new_segment = || SegmentAgg {
            name: label.clone(),
            provider: source.map(str::to_owned),
            ..Default::default()
        };
        // 日历日已在请求入库时计算。长周期看板无需为每一行重新调用系统时区接口。
        let time = match timestamp {
            Some(local) => keys.get(&local, period),
            None if period == "year" => row.day.get(..7).unwrap_or(&row.day),
            None => row.day.as_str(),
        };
        let cost = row.usage.cost.unwrap_or_default();
        if provider == "all" {
            sources.insert(row.agent.as_str());
            let agent_bucket = by_agent.entry(time.to_owned()).or_default();
            agent_bucket.total += cost;
            agent_bucket
                .rows
                .entry(row.agent.clone())
                .or_insert_with(|| {
                    let name = crate::monitor::AgentKind::ALL
                        .iter()
                        .find(|kind| kind.id() == row.agent)
                        .map(|kind| kind.name())
                        .unwrap_or(&row.agent);
                    SegmentAgg {
                        name: name.to_owned(),
                        ..Default::default()
                    }
                })
                .add(row);
        }
        let bucket = buckets.entry(time.to_owned()).or_default();
        bucket
            .rows
            .entry(key.clone())
            .or_insert_with(new_segment)
            .add(row);
        groups
            .entry(key.clone())
            .or_insert_with(new_segment)
            .add_model(row);
        // 每次按相同顺序相加，切换分组时连浮点尾差也不会改变总额。
        bucket.total += cost;
        total_cost += cost;
        total_tokens += row.usage.total_tokens();
        if row.usage.cost.is_none() {
            unpriced_tokens += row.usage.total_tokens();
        }
        total_input += row.usage.input;
        total_output += row.usage.output;
        cache_read_tokens += row.usage.cache_read;
        let short_write = row.usage.cache_write.saturating_sub(row.long_write);
        cache_write_5m_tokens += short_write;
        cache_write_1h_tokens += row.long_write;
        let (Some(timestamp), Some(session_key)) = (timestamp, session.as_ref()) else {
            continue;
        };
        let session_meta = row.project.as_deref().map(|name| {
            projects
                .entry(name)
                .or_insert_with(|| {
                    Arc::new(SessionMeta {
                        cwd: Some(name.to_owned()),
                        title: None,
                    })
                })
                .clone()
        });
        entries.push(ParsedEntry {
            timestamp,
            model: model.clone(),
            input_tokens: row.usage.input,
            output_tokens: row.usage.output,
            cache_creation_5m_tokens: short_write,
            cache_creation_1h_tokens: row.long_write,
            cache_read_tokens: row.usage.cache_read,
            web_search_requests: 0,
            // 项目统计只累加已知部分，阻止旧的按型号前缀估价再次介入。
            billed_cost: Some(cost),
            unique_hash: None,
            session_key: session_key.clone(),
            agent_scope: crate::stats::subagent::AgentScope::Main,
            session_meta,
        });
    }

    // Pad only the selected range, at the chart's resolution.
    if matches!(period, "5h" | "day") {
        let mut hour = truncate_hour(start);
        while hour < end {
            buckets
                .entry(bucket_key_for_local(&hour, period))
                .or_default();
            hour += Duration::hours(1);
        }
    } else if period != "year" {
        let mut date = start.date_naive();
        while date < end.date_naive()
            || (date == end.date_naive() && end.time() != chrono::NaiveTime::MIN)
        {
            let key = date.format("%Y-%m-%d").to_string();
            buckets.entry(key).or_default();
            date += Duration::days(1);
        }
    }

    let agent_chart_buckets = if sources.len() > 1 {
        buckets
            .keys()
            .map(|key| {
                by_agent
                    .remove(key)
                    .unwrap_or_default()
                    .into_chart(key.clone(), period)
            })
            .collect()
    } else {
        Vec::new()
    };
    let chart_buckets = buckets
        .into_iter()
        .map(|(key, bucket)| bucket.into_chart(key, period))
        .collect();
    let model_breakdown = groups
        .into_iter()
        .map(|(model_key, mut row)| {
            row.rates.sort_by(|a, b| {
                b.cost
                    .total_cmp(&a.cost)
                    .then_with(|| b.tokens.cmp(&a.tokens))
            });
            ModelSummary {
                rates: row.rates,
                model_key,
                display_name: row.name,
                provider: row.provider,
                cost: row.cost,
                tokens: row.tokens,
                pricing_available: !row.unpriced,
                change_stats: None,
            }
        })
        .collect();

    let now = Local::now();
    let elapsed_hours = (now - start).num_milliseconds().max(1) as f64 / 3_600_000.0;
    // Rolling fallback ends at resolve-time `now` (exclusive), so the live
    // check needs a small grace for the aggregation that follows.
    let active_block = if period == "5h" && now >= start && now < end + Duration::seconds(2) {
        let burn_rate_per_hour = total_cost / elapsed_hours;
        Some(ActiveBlock {
            cost: total_cost,
            burn_rate_per_hour,
            projected_cost: burn_rate_per_hour * 5.0,
            is_active: true,
        })
    } else {
        None
    };

    let project_stats = aggregate_project_stats(&entries, &HashMap::new());
    let project_chart_buckets = project_stats
        .as_ref()
        .map(|_| project_chart_buckets(entries.iter().map(ChartRow::from), period));
    UsagePayload {
        total_cost,
        unpriced_tokens,
        total_tokens,
        session_count: sessions.len() as u32,
        input_tokens: total_input,
        output_tokens: total_output,
        cache_read_tokens,
        cache_write_5m_tokens,
        cache_write_1h_tokens,
        chart_buckets,
        agent_chart_buckets,
        request_window: Some((since, until)),
        project_available,
        model_breakdown,
        active_block,
        five_hour_cost: if period == "5h" { total_cost } else { 0.0 },
        period_label: bounds.period_label,
        period_range: bounds.period_range,
        has_earlier_data,
        project_stats,
        project_chart_buckets,
        ..UsagePayload::default()
    }
}
