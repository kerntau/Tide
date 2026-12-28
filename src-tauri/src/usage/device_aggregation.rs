use chrono::{DateTime, Local, Timelike};

/// 需要按时间细分的图表格宽。自然日与月份的长度不固定。
pub(crate) fn bucket_minutes(period: &str) -> Option<u32> {
    match period {
        "minute" => Some(1),
        "quarter" => Some(15),
        "day" | "5h" => Some(60),
        _ => None,
    }
}

/// 保持原始时区偏移，避免夏令时回拨时把重复的本地小时合并。
pub(crate) fn bucket_start(local: &DateTime<Local>, minutes: u32) -> DateTime<Local> {
    *local
        - chrono::Duration::seconds(i64::from(local.minute() % minutes * 60 + local.second()))
        - chrono::Duration::nanoseconds(i64::from(local.nanosecond()))
}

pub(crate) fn bucket_key_for_local(local: &DateTime<Local>, period: &str) -> String {
    if let Some(minutes) = bucket_minutes(period) {
        return bucket_start(local, minutes)
            .format("%Y-%m-%dT%H:%M:00%z")
            .to_string();
    }
    match period {
        "week" | "month" => local.format("%Y-%m-%d").to_string(),
        "year" => local.format("%Y-%m").to_string(),
        _ => local.format("%Y-%m-%d").to_string(),
    }
}

/// 缓存粒度不可粗于图表。日、月汇总也按小时复用日期格式化结果。
pub(crate) fn local_time_key(
    local: &DateTime<Local>,
    period: &str,
) -> (chrono::NaiveDateTime, i32) {
    let width = bucket_minutes(period).unwrap_or(60);
    let minute = local.minute() / width * width;
    let wall = local
        .date_naive()
        .and_hms_opt(local.hour(), minute, 0)
        .unwrap_or_default();
    (wall, local.offset().local_minus_utc())
}

#[derive(Default)]
pub(crate) struct BucketKeys(rustc_hash::FxHashMap<(chrono::NaiveDateTime, i32), String>);

impl BucketKeys {
    pub(crate) fn get(&mut self, local: &DateTime<Local>, period: &str) -> &str {
        self.0
            .entry(local_time_key(local, period))
            .or_insert_with(|| bucket_key_for_local(local, period))
    }
}

pub(crate) fn bucket_label_for_key(sort_key: &str, period: &str) -> String {
    match period {
        "minute" | "quarter" => return sort_key.get(11..16).unwrap_or(sort_key).to_owned(),
        "5h" | "day" => {
            if let Ok(at) = DateTime::parse_from_str(sort_key, "%Y-%m-%dT%H:%M:%S%z") {
                return crate::usage::parser::format_hour(at.hour());
            }
        }
        "week" | "month" => {
            if let Ok(d) = chrono::NaiveDate::parse_from_str(sort_key, "%Y-%m-%d") {
                return d.format("%b %-d").to_string();
            }
        }
        "year" => {
            if let Ok(d) =
                chrono::NaiveDate::parse_from_str(&format!("{}-01", sort_key), "%Y-%m-%d")
            {
                return d.format("%b").to_string();
            }
        }
        _ => {}
    }
    sort_key.to_string()
}
