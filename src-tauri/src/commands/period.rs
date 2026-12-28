use crate::models::{PeriodRange, PeriodRangeKind};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, TimeZone};

/// Normalize a (base_year, base_month) pair shifted by `offset` months into a valid (year, month).
pub(crate) fn resolve_month_offset(base_year: i32, base_month: u32, offset: i32) -> (i32, u32) {
    let mut y = base_year;
    let mut m = base_month as i32 + offset;
    while m <= 0 {
        y -= 1;
        m += 12;
    }
    while m > 12 {
        y += 1;
        m -= 12;
    }
    (y, m as u32)
}

/// Return the first day of the month following (year, month).
/// Returns None if the resulting date is out of range.
pub(crate) fn first_of_next_month(year: i32, month: u32) -> Option<NaiveDate> {
    if month == 12 {
        NaiveDate::from_ymd_opt(year.checked_add(1)?, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)
    }
}

/// 与本地统计使用相同的午夜边界，处理夏令时切换。
pub(crate) fn local_midnight(date: NaiveDate) -> DateTime<Local> {
    let naive = date.and_hms_opt(0, 0, 0).unwrap_or_default();
    match Local.from_local_datetime(&naive) {
        chrono::LocalResult::Single(dt) | chrono::LocalResult::Ambiguous(dt, _) => dt,
        // ponytail: DST spring-forward can skip midnight; one hour later still
        // lands on the intended calendar day for date-period bounds.
        chrono::LocalResult::None => Local
            .from_local_datetime(&(naive + Duration::hours(1)))
            .earliest()
            .unwrap_or_else(Local::now),
    }
}

/// Resolved date range and label for a (period, offset) pair.
/// Single source of truth — computed once and threaded through the pipeline.
pub(crate) struct PeriodBounds {
    pub start: NaiveDate,
    pub period_label: String,
    /// Dates behind `period_label`; `None` for the 5h view and ad-hoc ranges.
    pub period_range: Option<PeriodRange>,
    /// Inclusive start instant. Calendar periods: local midnight of `start`.
    pub range_start: DateTime<Local>,
    /// Exclusive end instant; current to-date and rolling windows end now.
    pub range_end: DateTime<Local>,
}

impl PeriodBounds {
    /// Calendar period `[start, end)`; the label is written from `range`.
    fn from_dates(start: NaiveDate, end: NaiveDate, range: PeriodRange) -> Self {
        Self {
            range_start: local_midnight(start),
            range_end: local_midnight(end),
            start,
            period_label: format_period_range(range),
            period_range: Some(range),
        }
    }

    /// Instant range whose label is written from `range`.
    fn from_range_dated(
        range_start: DateTime<Local>,
        range_end: DateTime<Local>,
        range: PeriodRange,
    ) -> Self {
        Self {
            period_range: Some(range),
            ..Self::from_range(range_start, range_end, format_period_range(range))
        }
    }

    pub(crate) fn from_range(
        range_start: DateTime<Local>,
        range_end: DateTime<Local>,
        period_label: String,
    ) -> Self {
        let start = range_start.date_naive();
        Self {
            start,
            period_label,
            period_range: None,
            range_start,
            range_end,
        }
    }

    /// 日志只有整秒精度，左闭右开的两端都需要向上取整。
    pub(crate) fn request_window(&self) -> (i64, i64) {
        let ceil =
            |ts: DateTime<Local>| ts.timestamp() + i64::from(ts.timestamp_subsec_nanos() > 0);
        (ceil(self.range_start), ceil(self.range_end))
    }

    #[cfg(test)]
    pub fn contains_timestamp(&self, ts: DateTime<Local>) -> bool {
        ts >= self.range_start && ts < self.range_end
    }
}

/// 自选时段与请求明细共用左闭右开的秒级边界。图表粒度只影响展示，不改变筛选范围。
pub(crate) fn custom_bounds(
    (since, until): (i64, i64),
    now: DateTime<Local>,
) -> Result<(&'static str, PeriodBounds), String> {
    let invalid = "无效的统计时段";
    if since < 0 || since >= until || since > now.timestamp() {
        return Err(invalid.into());
    }
    let instant = |ts| Local.timestamp_opt(ts, 0).single().ok_or(invalid);
    let start = instant(since)?;
    let end = instant(until)?.min(now);
    let period = match until - since {
        0..=5400 => "minute",
        5401..=28800 => "quarter",
        28801..=172800 => "day",
        172801..=8035200 => "month",
        _ => "year",
    };
    Ok((period, PeriodBounds::from_range(start, end, String::new())))
}

/// 根据本机时间确定用量看板的统计区间。
pub(crate) fn resolve_period_bounds(period: &str, offset: i32) -> Result<PeriodBounds, String> {
    resolve_period_bounds_at(period, offset, Local::now())
}

pub(crate) fn resolve_period_bounds_at(
    period: &str,
    offset: i32,
    now: DateTime<Local>,
) -> Result<PeriodBounds, String> {
    let today = now.date_naive();
    let mut bounds = match period {
        "5h" => {
            let window = Duration::hours(5);
            let range_end = now + window * offset;
            let range_start = range_end - window;
            Ok(PeriodBounds::from_range(
                range_start,
                range_end,
                String::new(),
            ))
        }
        "day" => {
            let target = today + Duration::days(offset as i64);
            Ok(PeriodBounds::from_dates(
                target,
                target + Duration::days(1),
                PeriodRange {
                    kind: PeriodRangeKind::Day,
                    start: target,
                    end: target,
                },
            ))
        }
        "week" => {
            let days_since_start = now.weekday().num_days_from_monday();
            let current_monday = today - Duration::days(days_since_start as i64);
            let target_monday = current_monday + Duration::days((offset * 7) as i64);
            let end = target_monday + Duration::days(7);
            let target_sunday = end - Duration::days(1);
            Ok(PeriodBounds::from_dates(
                target_monday,
                end,
                PeriodRange {
                    kind: PeriodRangeKind::Span,
                    start: target_monday,
                    end: target_sunday,
                },
            ))
        }
        "month" => {
            let (year, month) = resolve_month_offset(now.year(), now.month(), offset);
            let start = NaiveDate::from_ymd_opt(year, month, 1)
                .ok_or_else(|| format!("Invalid month: year={year}, month={month}"))?;
            let end = first_of_next_month(year, month)
                .ok_or_else(|| format!("Invalid next month: year={year}, month={month}"))?;
            Ok(PeriodBounds::from_dates(
                start,
                end,
                PeriodRange {
                    kind: PeriodRangeKind::Month,
                    start,
                    end: end - Duration::days(1),
                },
            ))
        }
        "year" => {
            let target_year = now
                .year()
                .checked_add(offset)
                .ok_or_else(|| format!("Year offset overflow: {offset}"))?;
            let start = NaiveDate::from_ymd_opt(target_year, 1, 1)
                .ok_or_else(|| format!("Invalid year: {target_year}"))?;
            let next_year = target_year
                .checked_add(1)
                .ok_or_else(|| format!("Year+1 overflow: {target_year}"))?;
            let end = NaiveDate::from_ymd_opt(next_year, 1, 1)
                .ok_or_else(|| format!("Invalid next year: {next_year}"))?;
            Ok(PeriodBounds::from_dates(
                start,
                end,
                PeriodRange {
                    kind: PeriodRangeKind::Year,
                    start,
                    end: end - Duration::days(1),
                },
            ))
        }
        _ => Err(format!("Unknown period: {period}")),
    }?;
    if period != "5h" && offset == 0 {
        // Up to now: a span from the period's first day, or just today when
        // the period starts today (a Monday, the 1st, Jan 1), so the label
        // never reads "Nov 30 – 30".
        let start = bounds.start;
        let kind = if start == today {
            PeriodRangeKind::Day
        } else {
            PeriodRangeKind::Span
        };
        bounds = PeriodBounds::from_range_dated(
            bounds.range_start,
            now,
            PeriodRange {
                kind,
                start,
                end: today,
            },
        );
    }
    Ok(bounds)
}

/// English label for `range`; the UI words the same dates in other languages.
pub(crate) fn format_period_range(range: PeriodRange) -> String {
    match range.kind {
        PeriodRangeKind::Day => format_day_label(range.start),
        PeriodRangeKind::Span => format_week_label(range.start, range.end),
        PeriodRangeKind::Month => format_month_label(range.start),
        PeriodRangeKind::Year => format_year_label(range.start.year()),
        PeriodRangeKind::Range => format!(
            "{} \u{2013} {}",
            range.start.format("%b %-d, %Y"),
            range.end.format("%b %-d, %Y")
        ),
    }
}

pub(crate) fn format_day_label(date: NaiveDate) -> String {
    date.format("%B %-d, %Y").to_string()
}

pub(crate) fn format_week_label(monday: NaiveDate, sunday: NaiveDate) -> String {
    if monday.year() != sunday.year() {
        format!(
            "{} \u{2013} {}",
            monday.format("%b %-d, %Y"),
            sunday.format("%b %-d, %Y")
        )
    } else if monday.month() != sunday.month() {
        format!(
            "{} \u{2013} {}",
            monday.format("%b %-d"),
            sunday.format("%b %-d, %Y")
        )
    } else {
        format!(
            "{} \u{2013} {}",
            monday.format("%b %-d"),
            sunday.format("%-d, %Y")
        )
    }
}

pub(crate) fn format_month_label(first_of_month: NaiveDate) -> String {
    first_of_month.format("%B %Y").to_string()
}

pub(crate) fn format_year_label(year: i32) -> String {
    year.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(year: i32, month: u32, day: u32, hour: u32, min: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(year, month, day, hour, min, 0)
            .single()
            .unwrap()
    }

    #[test]
    fn custom_ranges_clip_to_now_and_keep_exclusive_end() {
        let now = local(2026, 12, 2, 12, 0);
        let t = now.timestamp();
        for (span, scale) in [
            (60, "minute"),
            (5401, "quarter"),
            (36000, "day"),
            (259200, "month"),
            (8640000, "year"),
        ] {
            let (period, range) = custom_bounds((t - span - 1, t - 1), now).unwrap();
            assert_eq!(period, scale);
            assert_eq!(range.request_window(), (t - span - 1, t - 1));
        }
        assert_eq!(
            custom_bounds((t - 30, t + 60), now)
                .unwrap()
                .1
                .request_window(),
            (t - 30, t)
        );
        for pair in [(t, t), (t, t - 1), (t + 1, t + 60), (-1, t), (0, i64::MAX)] {
            assert!(custom_bounds(pair, now).is_err());
        }
    }

    #[test]
    fn to_date_starts_at_calendar_boundary_and_ends_now() {
        let now = local(2026, 9, 16, 12, 30);
        for (period, start) in [
            ("day", local(2026, 9, 16, 0, 0)),
            ("week", local(2026, 9, 14, 0, 0)),
            ("month", local(2026, 9, 1, 0, 0)),
            ("year", local(2026, 1, 1, 0, 0)),
        ] {
            let b = resolve_period_bounds_at(period, 0, now).unwrap();
            assert_eq!(b.range_start, start, "{period}");
            assert_eq!(b.range_end, now, "{period}");
            assert!(!b.contains_timestamp(now));
        }
        let prev = resolve_period_bounds_at("week", -1, now).unwrap();
        assert_eq!(prev.range_start, local(2026, 9, 7, 0, 0));
        assert_eq!(prev.range_end, local(2026, 9, 14, 0, 0));
    }
    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn range(kind: PeriodRangeKind, start: NaiveDate, end: NaiveDate) -> Option<PeriodRange> {
        Some(PeriodRange { kind, start, end })
    }

    #[test]
    fn period_range_carries_the_dates_behind_each_label() {
        // Tuesday, Dec 2 2026.
        let now = local(2026, 12, 2, 15, 0);
        let at = |period: &str, offset: i32| resolve_period_bounds_at(period, offset, now).unwrap();

        let today = at("day", 0);
        assert_eq!(
            today.period_range,
            range(PeriodRangeKind::Day, date(2026, 12, 2), date(2026, 12, 2))
        );
        assert_eq!(today.period_label, "December 2, 2026");

        // The current week, month and year run up to today as a span.
        let week = at("week", 0);
        assert_eq!(
            week.period_range,
            range(PeriodRangeKind::Span, date(2026, 11, 30), date(2026, 12, 2))
        );
        assert_eq!(week.period_label, "Nov 30 \u{2013} Dec 2, 2026");
        let month = at("month", 0);
        assert_eq!(
            month.period_range,
            range(PeriodRangeKind::Span, date(2026, 12, 1), date(2026, 12, 2))
        );
        assert_eq!(month.period_label, "Dec 1 \u{2013} 2, 2026");
        let year = at("year", 0);
        assert_eq!(
            year.period_range,
            range(PeriodRangeKind::Span, date(2026, 1, 1), date(2026, 12, 2))
        );
        assert_eq!(year.period_label, "Jan 1 \u{2013} Dec 2, 2026");

        // Past periods keep their whole calendar range.
        let past_day = at("day", -1);
        assert_eq!(
            past_day.period_range,
            range(PeriodRangeKind::Day, date(2026, 12, 1), date(2026, 12, 1))
        );
        let last_week = at("week", -1);
        assert_eq!(
            last_week.period_range,
            range(
                PeriodRangeKind::Span,
                date(2026, 11, 23),
                date(2026, 11, 29)
            )
        );
        assert_eq!(last_week.period_label, "Nov 23 \u{2013} 29, 2026");
        let last_month = at("month", -1);
        assert_eq!(
            last_month.period_range,
            range(
                PeriodRangeKind::Month,
                date(2026, 11, 1),
                date(2026, 11, 30)
            )
        );
        assert_eq!(last_month.period_label, "November 2026");
        let last_year = at("year", -1);
        assert_eq!(
            last_year.period_range,
            range(PeriodRangeKind::Year, date(2025, 1, 1), date(2025, 12, 31))
        );
        assert_eq!(last_year.period_label, "2025");

        assert_eq!(at("5h", 0).period_range, None);
    }

    #[test]
    fn period_range_spans_a_new_year_and_a_monday_start() {
        // Week of Dec 29 2025 – Jan 4 2026.
        let now = local(2026, 1, 7, 9, 0);
        let week = resolve_period_bounds_at("week", -1, now).unwrap();
        assert_eq!(
            week.period_range,
            range(PeriodRangeKind::Span, date(2025, 12, 29), date(2026, 1, 4))
        );
        assert_eq!(week.period_label, "Dec 29, 2025 \u{2013} Jan 4, 2026");

        // On a Monday the current week is just today, written as one day.
        let monday = local(2026, 11, 30, 9, 0);
        let wtd = resolve_period_bounds_at("week", 0, monday).unwrap();
        assert_eq!(
            wtd.period_range,
            range(PeriodRangeKind::Day, date(2026, 11, 30), date(2026, 11, 30))
        );
        assert_eq!(wtd.period_label, "November 30, 2026");

        // Likewise the month on the 1st and the year on Jan 1.
        let first = local(2026, 12, 1, 9, 0);
        let mtd = resolve_period_bounds_at("month", 0, first).unwrap();
        assert_eq!(mtd.period_label, "December 1, 2026");
        let new_year = local(2026, 1, 1, 9, 0);
        let ytd = resolve_period_bounds_at("year", 0, new_year).unwrap();
        assert_eq!(
            ytd.period_range,
            range(PeriodRangeKind::Day, date(2026, 1, 1), date(2026, 1, 1))
        );
        // The bounds still cover the whole day so far.
        assert_eq!(ytd.range_start, local(2026, 1, 1, 0, 0));
    }

    #[test]
    fn period_range_serializes_as_plain_dates_and_old_payloads_still_load() {
        let json = serde_json::to_value(PeriodRange {
            kind: PeriodRangeKind::Span,
            start: date(2026, 11, 24),
            end: date(2026, 11, 30),
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({"kind": "span", "start": "2026-11-24", "end": "2026-11-30"})
        );

        // A payload cached before the field existed.
        let mut old = serde_json::to_value(crate::models::UsagePayload::default()).unwrap();
        old.as_object_mut().unwrap().remove("period_range");
        let loaded: crate::models::UsagePayload = serde_json::from_value(old).unwrap();
        assert_eq!(loaded.period_range, None);
    }

    #[test]
    fn five_h_windows_are_adjacent_across_midnight() {
        let now = local(2026, 8, 15, 1, 0);
        let current = resolve_period_bounds_at("5h", 0, now).unwrap();
        let previous = resolve_period_bounds_at("5h", -1, now).unwrap();
        let boundary = local(2026, 8, 14, 20, 0);
        assert_eq!(current.range_end, now);
        assert_eq!(current.range_start, boundary);
        assert_eq!(previous.range_end, boundary);
        assert_eq!(previous.range_start, local(2026, 8, 14, 15, 0));
        assert!(current.contains_timestamp(boundary));
        assert!(!previous.contains_timestamp(boundary));
        assert!(!current.contains_timestamp(now));
    }
}
