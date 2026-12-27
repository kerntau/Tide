use chrono::{DateTime, Local, Timelike};

pub(crate) fn bucket_key_for_local(local: &DateTime<Local>, period: &str) -> String {
    match period {
        "5h" | "day" => local.format("%Y-%m-%dT%H:00:00%z").to_string(),
        "week" | "month" => local.format("%Y-%m-%d").to_string(),
        "year" => local.format("%Y-%m").to_string(),
        _ => local.format("%Y-%m-%d").to_string(),
    }
}

/// The local hour `local` falls in, with its UTC offset: every period's
/// bucket is a whole local hour or coarser, so rows with the same hour key
/// share a [`bucket_key_for_local`].
pub(crate) fn local_hour_key(local: &DateTime<Local>) -> (chrono::NaiveDateTime, i32) {
    let naive = local.naive_local();
    (
        naive
            .date()
            .and_hms_opt(naive.hour(), 0, 0)
            .unwrap_or(naive),
        local.offset().local_minus_utc(),
    )
}

/// [`bucket_key_for_local`] memoized per local hour, so a run of rows formats
/// its bucket once instead of once per row.
#[derive(Default)]
pub(crate) struct BucketKeys(rustc_hash::FxHashMap<(chrono::NaiveDateTime, i32), String>);

impl BucketKeys {
    pub(crate) fn get(&mut self, local: &DateTime<Local>, period: &str) -> &str {
        self.0
            .entry(local_hour_key(local))
            .or_insert_with(|| bucket_key_for_local(local, period))
    }
}

pub(crate) fn bucket_label_for_key(sort_key: &str, period: &str) -> String {
    match period {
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
