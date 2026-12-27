//! 2026-12-27 核对的官方 API 文本单价（每百万 Token）。金额统一以美元聚合。
//! 不接受客户端估价、渠道倍率或同系列兜底。缺少型号时仍计用量，不推测价格。

use super::Usage;
use chrono::{Datelike, Timelike, Utc};
use serde::{Deserialize, Serialize};

const CNY_PER_USD: f64 = include!("cnyRate.json");

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Tier {
    Standard,
    Long,
    Peak,
    OffPeak,
}

/// 保留命中的原币单价，供请求详情解释费用。写入量已从普通输入中分离。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) struct Rate {
    input: f64,
    output: f64,
    read: f64,
    write: f64,
    long_write: f64,
    cny: bool,
    fast: bool,
    tier: Tier,
}

impl Rate {
    fn base(input: f64, output: f64, read: f64) -> Self {
        // 自动缓存没有单列写价时，发生写入的未命中输入只按普通输入计一次。
        Self {
            input,
            output,
            read,
            write: input,
            long_write: input,
            cny: false,
            fast: false,
            tier: Tier::Standard,
        }
    }

    fn writes(mut self, short: f64, long: f64) -> Self {
        self.write = short;
        self.long_write = long;
        self
    }

    fn scale(mut self, input: f64, output: f64) -> Self {
        self.input *= input;
        self.output *= output;
        self.read *= input;
        self.write *= input;
        self.long_write *= input;
        self
    }

    fn claude(input: f64, output: f64, read: f64) -> Self {
        Self::base(input, output, read).writes(input * 1.25, input * 2.0)
    }

    fn kimi(input: f64, output: f64, read: f64) -> Self {
        Self {
            cny: true,
            ..Self::base(input, output, read).writes(input, input * 2.0)
        }
    }

    /// 长时缓存写入是总写入的子集。输出已包含推理 Token。
    pub(crate) fn cost(self, usage: &Usage, long: u64) -> f64 {
        let long = long.min(usage.cache_write);
        let value = usage.input as f64 * self.input
            + usage.output as f64 * self.output
            + usage.cache_read as f64 * self.read
            + (usage.cache_write - long) as f64 * self.write
            + long as f64 * self.long_write;
        value / 1_000_000.0 / if self.cny { CNY_PER_USD } else { 1.0 }
    }
}

/// 不按型号前缀猜测版本。仅移除日志里的上下文、推理强度和明确的快照日期。
pub(super) fn model_id(name: &str) -> String {
    let lower = name.trim().to_ascii_lowercase();
    let mut id = lower.strip_suffix("[1m]").unwrap_or(&lower);
    if id.starts_with("claude-")
        || id.starts_with("gemini-")
        || id.starts_with("gpt-")
        || id.starts_with("deepseek-")
    {
        if let Some((base, "low" | "medium" | "high" | "xhigh" | "max" | "minimal")) =
            id.rsplit_once('-')
        {
            if !id.ends_with("codex-max") {
                id = base;
            }
        }
        id = id.strip_suffix("-tiered").unwrap_or(id);
    }
    if id.starts_with("claude-") {
        if let Some((base, date)) = id.rsplit_once('-') {
            if date.len() == 8 && chrono::NaiveDate::parse_from_str(date, "%Y%m%d").is_ok() {
                id = base;
            }
        }
    }
    if id.starts_with("gpt-") && id.len() > 11 && id.is_char_boundary(id.len() - 11) {
        let (base, suffix) = id.split_at(id.len() - 11);
        if suffix.starts_with('-')
            && chrono::NaiveDate::parse_from_str(&suffix[1..], "%Y-%m-%d").is_ok()
        {
            id = base;
        }
    }
    id.to_owned()
}

// https://api-docs.deepseek.com/quick_start/pricing/
// 仅周一至周五的两个 UTC 时段。国务院公布的放假区间整日按空闲价，周末调休仍不进入高峰。
fn peak(ts: i64) -> Option<bool> {
    let t = chrono::DateTime::<Utc>::from_timestamp(ts, 0)?;
    if t.weekday().number_from_monday() > 5 || !matches!(t.hour(), 1..=3 | 6..=9) {
        return Some(false);
    }
    let date = t.month() * 100 + t.day();
    Some(!match t.year() {
        2026 => {
            matches!(date, 101..=103 | 215..=223 | 404..=406 | 501..=505 | 619..=621 | 925..=927 | 1001..=1007)
        }
        2027 => {
            matches!(date, 101..=103 | 205..=213 | 403..=405 | 501..=505 | 609 | 915 | 1001..=1007)
        }
        _ => matches!(date, 101 | 501 | 1001..=1003),
    })
}

/// 只在单条响应上判断阶梯，不能把多条历史请求相加后再套长上下文费率。
pub(super) fn quote(model: &str, usage: &Usage, ts: i64, fast: bool) -> Option<Rate> {
    let input = usage
        .input
        .saturating_add(usage.cache_read)
        .saturating_add(usage.cache_write);
    let id = model.strip_suffix("-fast").unwrap_or(model);
    let mut rate = match id {
        // https://developers.openai.com/api/docs/pricing
        "gpt-6.3-astra" | "gpt-6.2-astra" => Rate::base(8.0, 40.0, 0.4).writes(10.0, 20.0),
        "gpt-6-astra" => Rate::base(10.0, 50.0, 1.0).writes(12.5, 25.0),
        "gpt-6.2-sol" | "gpt-6.1-sol" => Rate::base(2.0, 10.0, 0.1).writes(2.5, 5.0),
        "gpt-6-sol" => Rate::base(2.0, 10.0, 0.2).writes(2.5, 5.0),
        "gpt-6.1-terra" => Rate::base(1.0, 5.0, 0.05).writes(1.25, 2.5),
        "gpt-6-luna" => Rate::base(0.1, 0.5, 0.01).writes(0.125, 0.25),
        "gpt-5.6-sol" => Rate::base(5.0, 30.0, 0.5).writes(6.25, 12.5),
        "gpt-5.6-terra" => Rate::base(2.0, 12.0, 0.2).writes(2.5, 5.0),
        "gpt-5.6-luna" => Rate::base(0.2, 1.2, 0.02).writes(0.25, 0.5),
        "gpt-5.5" => Rate::base(5.0, 30.0, 0.5),
        "gpt-5.4" => Rate::base(2.5, 15.0, 0.25),
        "gpt-5.4-mini" => Rate::base(0.75, 4.5, 0.075),
        "gpt-5.4-nano" => Rate::base(0.2, 1.25, 0.02),
        "gpt-5.2" | "gpt-5.2-codex" | "gpt-5.3-codex" => Rate::base(1.75, 14.0, 0.175),
        "gpt-5" | "gpt-5.1" | "gpt-5-codex" | "gpt-5.1-codex" | "gpt-5.1-codex-max" => {
            Rate::base(1.25, 10.0, 0.125)
        }
        "gpt-5-mini" | "gpt-5.1-codex-mini" => Rate::base(0.25, 2.0, 0.025),
        "gpt-5-nano" => Rate::base(0.05, 0.4, 0.005),
        "gpt-4.1" | "o3" => Rate::base(2.0, 8.0, 0.5),
        "gpt-4o" => Rate::base(2.5, 10.0, 1.25),
        "o4-mini" => Rate::base(1.1, 4.4, 0.275),
        // https://platform.claude.com/docs/en/about-claude/pricing
        "claude-fable-5-2" | "claude-mythos-5-2" => Rate::claude(8.0, 40.0, 0.2),
        "claude-fable-5-1" | "claude-mythos-5-1" => Rate::claude(10.0, 50.0, 0.25),
        "claude-fable-5" | "claude-mythos-5" => Rate::claude(10.0, 50.0, 1.0),
        "claude-opus-5-6" | "claude-opus-5-5" => Rate::claude(4.0, 20.0, 0.2),
        "claude-opus-5" | "claude-opus-4-8" | "claude-opus-4-7" | "claude-opus-4-6"
        | "claude-opus-4-5" => Rate::claude(5.0, 25.0, 0.5),
        "claude-opus-4-1" | "claude-opus-4" => Rate::claude(15.0, 75.0, 1.5),
        "claude-sonnet-5-6" | "claude-sonnet-5-5" => Rate::claude(2.0, 10.0, 0.1),
        "claude-sonnet-5" => Rate::claude(2.0, 10.0, 0.2),
        "claude-sonnet-4-6" | "claude-sonnet-4-5" | "claude-sonnet-4" => {
            Rate::claude(3.0, 15.0, 0.3)
        }
        "claude-haiku-4-5" => Rate::claude(1.0, 5.0, 0.1),
        "claude-haiku-5-5" => Rate::claude(0.1, 0.5, 0.01),
        // https://ai.google.dev/gemini-api/docs/pricing
        "gemini-4-carbon" => Rate::base(4.0, 20.0, 0.2),
        "gemini-4-neon" => Rate::base(3.0, 15.0, 0.15),
        "gemini-4-hydrogen" | "gemini-helium" => Rate::base(1.5, 7.5, 0.075),
        "gemini-3.8-flash" | "gemini-3.6-flash" => {
            // 官方优惠截至 2026 年 12 月 31 日，以 UTC 日界线切换。
            if ts < 1_798_761_600 {
                Rate::base(0.75, 3.75, 0.075)
            } else {
                Rate::base(1.5, 7.5, 0.15)
            }
        }
        "gemini-3.1-pro-preview" => Rate::base(2.0, 12.0, 0.2),
        "gemini-2.5-pro" => Rate::base(1.25, 10.0, 0.125),
        "gemini-2.5-flash" => Rate::base(0.30, 2.5, 0.03),
        "gemini-2.5-flash-lite" => Rate::base(0.10, 0.40, 0.01),
        // https://api-docs.deepseek.com/quick_start/pricing/
        "deepseek-flash"
        | "deepseek-v4-flash"
        | "deepseek-v4-flash-vision-exp"
        | "deepseek-v4.1-flash"
        | "deepseek-v4.1-flash-1017"
        | "deepseek-v4.1-flash-1214" => Rate::base(0.15, 0.60, 0.003),
        "deepseek-v4-pro" | "deepseek-v4-pro-0813" => Rate::base(0.66, 1.98, 0.022),
        // https://www.minimax.io/blog/minimax-m31f 以及 https://www.minimax.io/blog/m4
        "minimax-m3.1-flash" => Rate::base(0.15, 0.6, 0.015),
        "minimax-m4" => Rate::base(0.80, 3.10, 0.05),
        // https://www.kimi.com/resources/kimi-k3-1-pro-pricing
        "kimi-k3.1-pro" => Rate::kimi(13.0, 68.0, 1.3),
        "kimi-k3.1-pro-highspeed" => Rate::kimi(26.0, 136.0, 1.3),
        "kimi-k3" => Rate::kimi(20.0, 100.0, 2.0),
        "kimi-k2.7-code" => Rate::kimi(6.5, 27.0, 1.3),
        "kimi-k2.7-code-highspeed" => Rate::kimi(13.0, 54.0, 2.6),
        "kimi-k2.6" => Rate::kimi(6.5, 27.0, 1.1),
        // https://docs.z.ai/guides/overview/pricing
        "glm-5.4" | "glm-5.3" | "glm-5.2" | "glm-5.1" => Rate::base(1.4, 4.4, 0.26),
        "glm-5" => Rate::base(1.0, 3.2, 0.2),
        "glm-4.7" | "glm-4.6" | "glm-4.5" => Rate::base(0.6, 2.2, 0.11),
        // https://www.alibabacloud.com/help/en/model-studio/qwen3-8-max （国际区，默认隐式缓存）
        "qwen3.8-max" => Rate::base(2.0, 6.0, 0.25).writes(2.5, 2.5),
        _ => return None,
    };

    if id.starts_with("deepseek-") {
        if peak(ts)? {
            rate = rate.scale(2.0, 2.0);
            rate.tier = Tier::Peak;
        } else {
            rate.tier = Tier::OffPeak;
        }
    } else if input > 272_000
        && (id.starts_with("gpt-6")
            || id.starts_with("gpt-5.6-")
            || matches!(id, "gpt-5.5" | "gpt-5.4"))
    {
        rate = rate.scale(2.0, 1.5);
        rate.tier = Tier::Long;
    } else if id == "claude-haiku-5-5" && input > 100_000 {
        rate = rate.scale(5.0, 5.0);
        rate.tier = Tier::Long;
    } else if matches!(id, "gemini-2.5-pro" | "gemini-3.1-pro-preview") && input > 200_000 {
        rate = rate.scale(2.0, 1.5);
        rate.tier = Tier::Long;
    }

    if fast || id != model {
        let multiplier = match id {
            "gpt-6.3-astra" | "gpt-6.2-astra" | "gpt-6.2-sol" | "gpt-6.1-terra" | "gpt-6-luna"
            | "claude-opus-5" | "claude-opus-5-5" | "claude-opus-5-6" | "claude-fable-5-2"
            | "claude-mythos-5-2" => 2.0,
            _ => return None,
        };
        rate = rate.scale(multiplier, multiplier);
        rate.fast = true;
    }
    Some(rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_context_uses_full_input_and_ignores_reasoning_subset() {
        let mut usage = Usage {
            input: 10_000,
            output: 1_000,
            reasoning: 900,
            cache_read: 261_000,
            cache_write: 1_000,
            ..Default::default()
        };
        let cost = |u: &Usage| quote("gpt-6.3-astra", u, 0, false).unwrap().cost(u, 500);
        assert!((cost(&usage) - 0.2394).abs() < 1e-12);
        usage.input += 1;
        assert!((cost(&usage) - 0.458816).abs() < 1e-12);
    }

    #[test]
    fn version_and_cache_duration_determine_rate() {
        let u = Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 1_000_000,
            cache_write: 2_000_000,
            ..Default::default()
        };
        let cost = |name: &str| quote(&model_id(name), &u, 0, false).map(|r| r.cost(&u, 1_000_000));
        assert_eq!(cost("claude-opus-4-1-20250805"), Some(140.25));
        assert_eq!(cost("Claude-Opus-5-5-medium"), Some(37.2));
        assert_eq!(cost("claude-fable-5-2"), Some(74.2));
        assert_eq!(cost("claude-fable-5-2-fast"), Some(148.4));
        assert_eq!(cost("claude-sonnet-5[1m]"), Some(18.7));
        assert!((cost("kimi-k3.1-pro").unwrap() * CNY_PER_USD - 121.3).abs() < 1e-9);
        for unknown in [
            "mythos-custom-123[1m]",
            "gpt-5.99",
            "claude-opus-private",
            "deepseek-unknown",
        ] {
            assert_eq!(cost(unknown), None);
        }
    }

    #[test]
    fn time_based_rates_follow_the_response_timestamp() {
        let rate = |day: &str| {
            let ts = chrono::DateTime::parse_from_rfc3339(day)
                .unwrap()
                .timestamp();
            quote("deepseek-v4.1-flash-1017", &Usage::default(), ts, false)
                .unwrap()
                .input
        };
        assert_eq!(rate("2026-12-25T01:00:00Z"), 0.30);
        assert_eq!(rate("2026-12-25T04:00:00Z"), 0.15);
        assert_eq!(rate("2026-12-25T06:00:00Z"), 0.30);
        assert_eq!(rate("2026-12-26T06:00:00Z"), 0.15);
        assert_eq!(rate("2027-01-01T06:00:00Z"), 0.15);
        let id = model_id("gemini-4-neon-tiered-xhigh");
        assert_eq!(quote(&id, &Usage::default(), 0, false).unwrap().read, 0.15);
    }
}
