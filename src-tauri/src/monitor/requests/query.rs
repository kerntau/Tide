//! 在本地索引上完成筛选、统计与翻页，渲染进程只接收可见的请求。
use super::{History, Request};
use crate::monitor::{
    pricing::{PriceIssue, Rate},
    Activity, AgentKind, SLOW_MS,
};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};

const PAGE_SIZE: usize = 50;

#[derive(Default, Debug, Clone, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Query {
    end: usize,
    recent: bool,
    since: i64,
    until: i64,
    day: String,
    agent: String,
    session: String,
    model: String,
    band: Option<BandFilter>,
    split: bool,
    search: String,
    issue: String,
    sort: String,
    descending: bool,
}

/// 看板向下追溯时按真实字段精确匹配。“未记录强度”和未指定筛选条件含义不同。
#[derive(Debug, Clone, Deserialize, PartialEq)]
struct BandFilter {
    effort: Option<String>,
    // 同一服务可能在不同生效日期使用不同单价，必须与看板聚合条件相同。
    rate: Option<Rate>,
    issue: Option<PriceIssue>,
}

impl BandFilter {
    fn matches(&self, row: &Request) -> bool {
        row.usage.messages > 0
            && row.effort == self.effort
            && row.price_issue == self.issue
            && row.rate == self.rate
    }
}

#[derive(Default, Clone, Serialize)]
pub(crate) struct Issues {
    failed: usize,
    retry: usize,
    slow: usize,
    limited: usize,
    timeout: usize,
    unpriced: usize,
    reference: usize,
}

#[derive(Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Summary {
    total: u64,
    input: u64,
    read: u64,
    output: u64,
    cost: Option<f64>,
    priced: usize,
    billable: usize,
    top: Vec<(String, f64)>,
    by_tier: Vec<(Rate, usize, f64)>,
    speed: Option<f64>,
    burn: Option<f64>,
    first: Option<i64>,
    last: Option<i64>,
}

#[derive(Clone, Default, Serialize)]
pub(crate) struct TracePoint {
    time: i64,
    pub count: usize,
    index: usize,
    tokens: u64,
    errors: usize,
    slow: usize,
}

#[derive(Default, Clone, Serialize)]
struct Analysis {
    totals: Summary,
    issues: Issues,
    trace: Vec<TracePoint>,
    agents: Vec<String>,
    models: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct Page {
    pub count: usize,
    pub page: usize,
    pub rows: Vec<Request>,
    #[serde(flatten)]
    analysis: Analysis,
}

pub(super) struct Matches {
    query: Query,
    indices: Vec<usize>,
    analysis: Analysis,
}

impl Request {
    pub(in crate::monitor) fn model_id(&self) -> &str {
        if !self.model.is_empty() {
            return &self.model;
        }
        self.actual
            .as_deref()
            .or(self.sent.as_deref())
            .or(self.requested.as_deref())
            .filter(|s| !s.is_empty())
            .unwrap_or("未知模型")
    }

    pub(in crate::monitor) fn failed(&self) -> bool {
        self.status.is_some_and(|s| s >= 400)
            || matches!(
                self.activity,
                Activity::Limited
                    | Activity::Error
                    | Activity::Timeout
                    | Activity::Retry
                    | Activity::Interrupted
            )
    }

    pub(in crate::monitor) fn limited(&self) -> bool {
        self.status == Some(429) || self.activity == Activity::Limited
    }

    pub(in crate::monitor) fn timeout(&self) -> bool {
        matches!(self.status, Some(408 | 504)) || self.activity == Activity::Timeout
    }

    pub(in crate::monitor) fn slow(&self) -> bool {
        self.duration_ms.is_some_and(|ms| ms >= SLOW_MS)
    }

    fn sort_value(&self, column: &str) -> Option<f64> {
        let usage = &self.usage;
        match column {
            "status" => self.status.map(f64::from),
            "duration_ms" => self.duration_ms.map(|v| v as f64),
            "first_ms" => self.first_ms.map(|v| v as f64),
            "speed" => self.speed,
            "time" => Some(self.time_ms as f64),
            _ if usage.messages == 0 => None,
            "total" => Some(usage.total_tokens() as f64),
            "input" => Some(usage.input as f64),
            "output" => Some(usage.output as f64),
            "cache_read" => Some(usage.cache_read as f64),
            "cache_write" => Some(usage.cache_write as f64),
            "hitRate" => usage.cache_hit_rate(),
            "cost" => usage.cost,
            _ => Some(self.time_ms as f64),
        }
    }

    fn matches_text(
        &self,
        term: &str,
        names: &HashMap<&str, &str>,
        hints: &HashMap<String, String>,
    ) -> bool {
        if term.is_empty() {
            return true;
        }
        let state = match self.activity {
            _ if self.turn_summary && self.failed() => "轮次异常 turn failed",
            _ if self.turn_summary => "轮次汇总 turn total",
            Activity::Limited => "已限流 rate limited",
            Activity::Timeout => "超时 timeout",
            Activity::Retry => "重试中 retrying",
            Activity::Interrupted => "已中断 interrupted",
            Activity::Error => "出错 error",
            _ if self.failed() => "出错 error",
            _ => "已记录 logged",
        };
        if [
            Some(self.agent.as_str()),
            names.get(self.agent.as_str()).copied(),
            Some(self.model_id()),
            self.display_model.as_deref(),
            self.requested.as_deref(),
            self.sent.as_deref(),
            self.actual.as_deref(),
            self.provider.as_deref(),
            self.project.as_deref(),
            Some(self.session.as_str()),
            self.effort.as_deref(),
            self.protocol.as_deref(),
            Some(state),
            hints.get(self.model_id()).map(String::as_str),
        ]
        .into_iter()
        .flatten()
        .any(|s| {
            s.contains(term)
                || (s.bytes().any(|b| b.is_ascii_uppercase() || !b.is_ascii())
                    && s.to_lowercase().contains(term))
        }) {
            return true;
        }
        // 中文筛选与界面显示采用同一档位名。固定强度精确匹配，不能把“高”混到“极高”。
        if let Some(level) = self.effort.as_deref() {
            let label = match level.to_ascii_lowercase().as_str() {
                "persistent" => "持续推理",
                "minimal" => "极低",
                "low" => "低",
                "medium" => "中",
                "high" => "高",
                "xhigh" => "极高",
                "max" => "最高",
                "adaptive" => "自适应",
                _ => "",
            };
            if !label.is_empty() && term == label {
                return true;
            }
        }
        if self.rate.map_or_else(
            || "未计价 unpriced".contains(term),
            |rate| rate.matches_band(term),
        ) {
            return true;
        }
        if self.status.is_some_and(|s| s.to_string().contains(term)) {
            return true;
        }
        if term.contains(':')
            && chrono::DateTime::from_timestamp_millis(self.time_ms).is_some_and(|d| {
                d.with_timezone(&chrono::Local)
                    .format("%H:%M:%S")
                    .to_string()
                    .contains(term)
            })
        {
            return true;
        }
        if !term.contains(' ') {
            return false;
        }
        let vendor = match self.provider.as_deref() {
            Some("google-gemini") => "google gemini",
            Some("anthropic-vertex") => "anthropic · vertex ai",
            _ => "",
        };
        vendor.contains(term)
            || self
                .model_id()
                .to_lowercase()
                .replace('-', " ")
                .contains(&term.replace('-', " "))
    }
}

impl Issues {
    // 失败和慢请求可以重叠。各分类独立计数，任何一个筛选都不会重复返回同一行。
    fn matches(&mut self, row: &Request, issue: &str) -> bool {
        let failed = row.failed();
        let limited = row.limited();
        let timeout = row.timeout();
        let retry = row.activity == Activity::Retry;
        let unpriced = row.usage.messages > 0 && row.usage.cost.is_none();
        let slow = row.slow();
        self.failed += usize::from(failed);
        self.slow += usize::from(slow);
        self.limited += usize::from(limited);
        self.retry += usize::from(retry);
        self.timeout += usize::from(timeout);
        self.unpriced += usize::from(unpriced);
        self.reference += usize::from(row.reference_model.is_some());
        match issue {
            "failed" => failed,
            "retry" => retry,
            "slow" => slow,
            "limited" => limited,
            "timeout" => timeout,
            "unpriced" => unpriced,
            "reference" => row.reference_model.is_some(),
            _ => true,
        }
    }
}

fn group_label((model, provider): (&str, Option<&str>)) -> String {
    match provider {
        Some(p) => format!("{model} · {p}"),
        None => model.to_owned(),
    }
}

fn summarize<'a>(rows: impl Iterator<Item = &'a Request>, split: bool) -> Summary {
    let mut out = Summary::default();
    let mut timed = 0;
    let mut elapsed = 0;
    let mut output = 0;
    let mut generation = 0.0;
    let mut spend = HashMap::new();
    let mut tiers = HashMap::new();
    for row in rows {
        let tokens = row.usage.total_tokens();
        out.total += tokens;
        out.input += row.usage.input + row.usage.cache_read + row.usage.cache_write;
        out.read += row.usage.cache_read;
        out.output += row.usage.output;
        out.first = Some(out.first.unwrap_or(row.time_ms).min(row.time_ms));
        let end = row.end.unwrap_or(row.time_ms).max(row.time_ms);
        out.last = Some(out.last.unwrap_or(end).max(end));
        if row.usage.messages == 0 {
            continue;
        }
        out.billable += 1;
        if let Some(ms) = row.duration_ms.filter(|v| *v > 0) {
            timed += tokens;
            elapsed += ms;
        }
        if let Some(speed) = row.speed.filter(|v| *v > 0.0) {
            output += row.usage.output;
            generation += row.usage.output as f64 / speed;
        }
        let Some(cost) = row.usage.cost else { continue };
        out.priced += 1;
        *out.cost.get_or_insert(0.0) += cost;
        *spend.entry(row.group(split)).or_insert(0.0) += cost;
        if let Some(rate) = row.rate {
            let item = tiers.entry(rate.band_key()).or_insert((rate, 0, 0.0));
            item.1 += 1;
            item.2 += cost;
        }
    }
    if elapsed > 0 {
        out.burn = Some(timed as f64 * 60_000.0 / elapsed as f64);
    }
    if generation > 0.0 {
        out.speed = Some(output as f64 / generation);
    }
    out.by_tier = tiers.into_values().collect();
    out.by_tier.sort_by(|a, b| {
        b.2.total_cmp(&a.2)
            .then_with(|| a.0.band_key().cmp(&b.0.band_key()))
    });
    out.top = spend
        .into_iter()
        .map(|(key, cost)| (group_label(key), cost))
        .collect();
    out.top
        .sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    if out.top.len() > 8 {
        let other = out.top.drain(8..).map(|(_, cost)| cost).sum();
        if other > 0.0 {
            out.top.push(("其他".into(), other));
        }
    }
    out
}

impl Request {
    fn group(&self, split: bool) -> (&str, Option<&str>) {
        (
            self.model_id(),
            crate::monitor::group_provider(self.provider.as_deref(), split),
        )
    }
}

impl History {
    /// 页码和定位不参与筛选键，翻页只复制命中的五十条记录。
    pub(crate) fn query(&mut self, mut query: Query, page: usize, anchor: Option<usize>) -> Page {
        query.end = query.end.min(self.visible.len());
        query.search = query.search.trim().to_lowercase();
        if self
            .cached
            .as_ref()
            .is_none_or(|cached| cached.query != query)
        {
            self.cached = Some(self.matching(query));
        }
        let result = self.cached.as_ref().expect("刚刚完成请求查询");
        let count = result.indices.len();
        let page = anchor
            .and_then(|i| self.visible.get(i))
            .and_then(|id| result.indices.iter().position(|index| index == id))
            .map(|pos| pos / PAGE_SIZE)
            .unwrap_or(page)
            .min(count.saturating_sub(1) / PAGE_SIZE);
        let rows = result.indices[page * PAGE_SIZE..]
            .iter()
            .take(PAGE_SIZE)
            .map(|&i| self.rows[i].clone())
            .collect();
        Page {
            count,
            page,
            rows,
            analysis: result.analysis.clone(),
        }
    }

    fn matching(&self, query: Query) -> Matches {
        let mut analysis = Analysis::default();
        let mut agents = BTreeSet::new();
        let mut models = BTreeSet::new();
        let mut indices = Vec::new();
        let mut recent = Vec::new();
        let mut scope = &self.visible[..query.end];
        if query.recent {
            if query.end == self.visible.len() {
                recent.extend(self.latest.iter().rev().map(|&(_, i)| i));
                scope = &recent;
            } else if scope.len() > 500 {
                // 暂停后新到的记录和迟到的旧记录均不得挤入原来的五百条。
                recent.extend_from_slice(scope);
                recent.select_nth_unstable_by_key(500, |&i| {
                    std::cmp::Reverse((self.rows[i].time_ms, i))
                });
                scope = &recent[..500];
            }
        }
        let names: HashMap<_, _> = AgentKind::ALL
            .into_iter()
            .map(|kind| (kind.id(), kind.name()))
            .collect();
        let hints = if query.search.is_empty() {
            HashMap::new()
        } else {
            self.model_hints()
        };
        let target = query.model.split_once(" · ").filter(|_| query.split);
        for &i in scope {
            let r = &self.rows[i];
            if r.recorded_at < query.since
                || (query.until > 0 && r.recorded_at >= query.until)
                || (!query.day.is_empty() && query.day != r.day)
            {
                continue;
            }
            agents.insert(r.agent.as_str());
            if !query.agent.is_empty() && query.agent != r.agent {
                continue;
            }
            let group = r.group(query.split);
            models.insert(group);
            if (!query.session.is_empty() && query.session != r.session)
                || (!query.model.is_empty()
                    && query.model != group.0
                    && target.is_none_or(|(name, source)| group != (name, Some(source))))
                || query.band.as_ref().is_some_and(|band| !band.matches(r))
                || !r.matches_text(&query.search, &names, &hints)
                || !analysis.issues.matches(r, &query.issue)
            {
                continue;
            }
            indices.push(i);
        }
        analysis.agents = agents.into_iter().map(str::to_owned).collect();
        analysis.models = models.into_iter().map(group_label).collect();
        analysis.totals = summarize(indices.iter().map(|&i| &self.rows[i]), query.split);
        // 追溯条按时间顺序覆盖整个会话，不受当前页码和表格排序影响。
        if !query.session.is_empty() && !indices.is_empty() {
            indices.sort_unstable_by_key(|&i| (self.rows[i].time_ms, i));
            for bin in indices.chunks(indices.len().div_ceil(48)) {
                let first = &self.rows[bin[0]];
                let mut point = TracePoint {
                    time: first.time_ms,
                    index: first.index,
                    count: bin.len(),
                    ..Default::default()
                };
                for &i in bin {
                    let row = &self.rows[i];
                    point.tokens += row.usage.total_tokens();
                    point.errors += usize::from(row.failed());
                    point.slow += usize::from(row.slow());
                }
                analysis.trace.push(point);
            }
        }
        if query.sort == "time" || query.sort.is_empty() {
            if query.until > 0 || !query.day.is_empty() {
                indices
                    .sort_unstable_by_key(|&i| (self.rows[i].recorded_at, self.rows[i].time_ms, i));
            } else if query.session.is_empty() {
                indices.sort_unstable_by_key(|&i| (self.rows[i].time_ms, i));
            }
            if query.descending {
                indices.reverse();
            }
        } else {
            indices.sort_unstable_by(|&a, &b| {
                let x = self.rows[a].sort_value(&query.sort);
                let y = self.rows[b].sort_value(&query.sort);
                let cmp = match (x, y) {
                    (Some(x), Some(y)) => x.total_cmp(&y),
                    (Some(_), None) => return Ordering::Less,
                    (None, Some(_)) => return Ordering::Greater,
                    (None, None) => Ordering::Equal,
                }
                .then(a.cmp(&b));
                if query.descending {
                    cmp.reverse()
                } else {
                    cmp
                }
            });
        }
        Matches {
            query,
            indices,
            analysis,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::{pricing::Service, Usage};

    fn append(history: &mut History, at: i64, agent: &str) {
        let index = history.rows.len();
        history.rows.push(Request {
            recorded_at: at,
            time_ms: at * 1000 - 2000,
            end: Some(at * 1000),
            source: super::super::RequestSource {
                agent: agent.into(),
                session: "same-id".into(),
                model: "one".into(),
                provider: Some(if index % 2 == 1 { "a" } else { "b" }.into()),
                ..Default::default()
            }
            .into(),
            status: (index == 8).then_some(429),
            duration_ms: Some(if index == 8 { SLOW_MS } else { 2_000 }),
            usage: Usage {
                messages: 1,
                input: 30,
                cache_read: 50,
                cache_write: 20,
                output: 10,
                cost: (index != 1).then_some(0.25),
                ..Default::default()
            },
            ..Default::default()
        });
        history.index_visible(index);
    }

    #[test]
    fn drill_down_matches_only_the_selected_effort_and_rate() {
        let mut history = History::default();
        for (t, effort, service) in [
            (1, Some("high"), Service::Priority),
            (2, Some("high"), Service::Standard),
            (3, Some("low"), Service::Priority),
            (4, None, Service::Priority),
        ] {
            append(&mut history, t, "antigravity");
            let row = history.rows.last_mut().unwrap();
            std::sync::Arc::get_mut(&mut row.source).unwrap().effort = effort.map(str::to_owned);
            row.rate =
                crate::monitor::pricing::quote("gemini-4-carbon", &row.usage, t, service, false)
                    .ok();
        }
        for (effort, expected) in [(Some("high"), 1), (None, 4)] {
            let query = serde_json::from_value(serde_json::json!({
                "end": history.len(),
                "band": { "effort": effort, "rate": history.rows[0].rate }
            }))
            .unwrap();
            let page = history.query(query, 0, None);
            assert_eq!(page.count, 1);
            assert_eq!(page.rows[0].recorded_at, expected);
        }
    }

    #[test]
    fn status_and_pricing_search_use_both_languages() {
        let mut h = History::default();
        append(&mut h, 1, "codex");
        append(&mut h, 2, "codex");
        h.rows[1].activity = Activity::Limited;
        for (term, expected) in [
            ("logged", 1),
            ("已记录", 1),
            ("已限流", 1),
            ("Rate Limited", 1),
            ("unpriced", 2),
        ] {
            let query = Query {
                search: term.into(),
                end: h.len(),
                ..Default::default()
            };
            assert_eq!(h.query(query, 0, None).count, expected, "{term}");
        }
    }

    #[test]
    fn session_trace_is_agent_scoped_and_locates_the_containing_page() {
        let mut h = History::default();
        for t in 0..117 {
            append(&mut h, t, "codex");
        }
        append(&mut h, 40, "pi");
        let mut q = Query {
            end: h.len(),
            session: "same-id".into(),
            agent: "codex".into(),
            ..Default::default()
        };
        let p = h.query(q.clone(), 0, Some(102));
        assert_eq!(
            (p.count, p.page, p.rows.len(), p.rows[2].index),
            (117, 2, 17, 102)
        );
        assert!(p.analysis.trace.len() <= 48);
        assert_eq!(p.analysis.trace.iter().map(|b| b.count).sum::<usize>(), 117);
        let totals = p.analysis.totals;
        assert_eq!(
            (totals.input, totals.read, totals.output, totals.total),
            (11700, 5850, 1170, 12870)
        );
        assert_eq!(
            (totals.priced, totals.billable, totals.cost),
            (116, 117, Some(29.0))
        );
        q.issue = "slow".into();
        let page = h.query(q, 2, None);
        let issues = page.analysis.issues;
        assert_eq!(
            (page.count, page.page, page.rows[0].status),
            (1, 0, Some(429))
        );
        assert_eq!((issues.failed, issues.limited, issues.unpriced), (1, 1, 1));
        assert_eq!(page.analysis.trace[0].errors, 1);
        h.rows[9].activity = Activity::Retry;
        let retry = h.query(
            Query {
                end: h.len(),
                issue: "retry".into(),
                ..Default::default()
            },
            0,
            None,
        );
        assert_eq!(
            (
                retry.count,
                retry.rows[0].index,
                retry.analysis.issues.failed
            ),
            (1, 9, 2)
        );
    }

    #[test]
    fn time_filter_uses_recorded_usage_and_does_not_leak_into_adjacent_minutes() {
        let mut h = History::default();
        for at in [59, 60, 61, 119, 120] {
            append(&mut h, at, "codex");
        }
        let mut q = Query {
            end: h.len(),
            since: 60,
            until: 120,
            search: "CODEX".into(),
            ..Default::default()
        };
        assert_eq!(h.query(q.clone(), 0, None).count, 3);
        q.model = "one · a".into();
        q.split = true;
        let page = h.query(q.clone(), 0, None);
        assert_eq!((page.count, page.rows[0].time_ms), (2, 58_000));
        h.select(Some(["pi".to_owned()].into()));
        assert_eq!(h.query(q, 0, None).count, 0);
    }

    #[test]
    fn frozen_recent_pages_ignore_new_appends_and_late_backfills() {
        let mut h = History::default();
        for at in 1..=501 {
            append(&mut h, at, "pi");
        }
        let q = Query {
            end: 501,
            recent: true,
            descending: true,
            ..Default::default()
        };
        assert_eq!(h.query(q.clone(), 0, None).rows[0].recorded_at, 501);
        append(&mut h, 900, "pi");
        append(&mut h, 0, "pi");
        let now = h.query(
            Query {
                end: 503,
                ..q.clone()
            },
            0,
            None,
        );
        assert_eq!(now.rows[0].recorded_at, 900);
        let paused = h.query(q, 99, None);
        assert_eq!(
            (
                paused.count,
                paused.page,
                paused.rows.last().unwrap().recorded_at
            ),
            (500, 9, 2)
        );
    }
}
