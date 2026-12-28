import { desktopEnglish } from "./desktop.en.js";
import { alertText, localModelLabel, msg } from "./desktop.js";
import { formatCompact, formatTokens } from "../utils/tokenCount.js";
import { fmtAgo } from "../monitor/types.js";
import { modelRoute, priceBand } from "../monitor/requestLog.js";
import type { RequestRow } from "../monitor/types.js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { get } from "svelte/store";
import { formatPeriodLabel } from "../utils/format.js";
import { changeLanguage, initLanguage, locale } from "./language.js";
import { CATALOG, tr } from "./index.js";

const stored = new Map<string, string>();
beforeEach(() => {
  stored.clear();
  vi.stubGlobal("document", { documentElement: { lang: "" } });
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => stored.get(key) ?? null,
    setItem: (key: string, value: string) => stored.set(key, value),
  });
});

afterEach(() => {
  changeLanguage("zh-Hans");
  vi.unstubAllGlobals();
});

describe("桌面与悬浮球语言偏好", () => {
  it("主动切换会保存语言并同步更新页面和看板", () => {
    changeLanguage("en");
    expect(stored.get("tide-language")).toBe("en");
    expect(document.documentElement.lang).toBe("en");
    expect(get(tr).popover.tabToday).toBe("Today");
    changeLanguage("zh-Hans");
    expect(document.documentElement.lang).toBe("zh-Hans");
    expect(get(tr).popover.tabToday).toBe("今日");
  });

  it("启动读取已保存语言，跨窗变更只处理语言和清空事件", () => {
    const events = new EventTarget();
    vi.stubGlobal("window", events);
    const signal = (key: string | null) => events.dispatchEvent(Object.assign(new Event("storage"), { key }));
    stored.set("tide-language", "en");
    initLanguage();
    expect(get(locale)).toBe("en");
    stored.set("tide-language", "zh-Hans");
    signal("desktop-theme");
    expect(get(locale)).toBe("en");
    signal("tide-language");
    expect(get(locale)).toBe("zh-Hans");
    changeLanguage("en");
    stored.clear();
    signal(null);
    expect(get(locale)).toBe("zh-Hans");
    expect(stored.size).toBe(0);
  });
});

// ── Catalog integrity ───────────────────────────────────────────────

type Leaf = string | ((...args: never[]) => string);

/** Flatten a catalog into `path → leaf`. Throws on any value that is not a string, function or plain object. */
function leaves(node: unknown, prefix = ""): Map<string, Leaf> {
  const out = new Map<string, Leaf>();
  if (node === null || typeof node !== "object" || Array.isArray(node)) {
    throw new Error(`${prefix || "<root>"} is not a namespace object`);
  }
  for (const [key, value] of Object.entries(node)) {
    const path = prefix ? `${prefix}.${key}` : key;
    if (typeof value === "string" || typeof value === "function") {
      out.set(path, value as Leaf);
    } else if (value !== null && typeof value === "object" && !Array.isArray(value)) {
      for (const [p, v] of leaves(value, path)) out.set(p, v);
    } else {
      throw new Error(`${path} has unsupported type ${Array.isArray(value) ? "array" : typeof value}`);
    }
  }
  return out;
}

describe("i18n catalogs", () => {
  const en = leaves(CATALOG.en);
  const zh = leaves(CATALOG["zh-Hans"]);

  it("have the same leaf paths in every locale", () => {
    expect([...zh.keys()].filter((p) => !en.has(p))).toEqual([]);
    expect([...en.keys()].filter((p) => !zh.has(p))).toEqual([]);
    expect(en.size).toBeGreaterThan(0);
  });

  it("use the same leaf type and arity for each path", () => {
    const mismatched = [...en].filter(([path, value]) => {
      const other = zh.get(path);
      return typeof other !== typeof value ||
        (typeof value === "function" && typeof other === "function" && value.length !== other.length);
    }).map(([path]) => path);
    expect(mismatched).toEqual([]);
  });

  it("have no empty strings", () => {
    const empty = [...en, ...zh]
      .filter(([, value]) => typeof value === "string" && value.trim() === "")
      .map(([path]) => path);
    expect(empty).toEqual([]);
  });

  it("translate every zh-Hans string instead of copying the English", () => {
    const copied = [...zh]
      .filter(([path, value]) => typeof value === "string" && value === en.get(path))
      .map(([path]) => path);
    expect(copied).toEqual([]);
  });
});

// ── Date bar ────────────────────────────────────────────────────────

describe("date bar text comes from period_range", () => {
  const EN = CATALOG.en;
  const ZH = CATALOG["zh-Hans"];
  const label = (kind: "day" | "span" | "month" | "year" | "range", start: string, end: string, t = EN) =>
    formatPeriodLabel({ period_label: "(rust)", period_range: { kind, start, end } }, t);

  // Same inputs and outputs as the Rust tests in `commands/period.rs`.
  it("writes English exactly as Rust writes period_label", () => {
    expect(label("day", "2026-12-02", "2026-12-02")).toBe("December 2, 2026");
    expect(label("span", "2026-11-30", "2026-12-02")).toBe("Nov 30 – Dec 2, 2026");
    expect(label("span", "2026-12-01", "2026-12-02")).toBe("Dec 1 – 2, 2026");
    expect(label("span", "2026-01-01", "2026-12-02")).toBe("Jan 1 – Dec 2, 2026");
    expect(label("span", "2026-11-23", "2026-11-29")).toBe("Nov 23 – 29, 2026");
    expect(label("span", "2025-12-29", "2026-01-04")).toBe("Dec 29, 2025 – Jan 4, 2026");
    expect(label("month", "2026-11-01", "2026-11-30")).toBe("November 2026");
    expect(label("year", "2025-01-01", "2025-12-31")).toBe("2025");
    expect(label("range", "2024-05-25", "2025-05-25")).toBe("May 25, 2024 – May 25, 2025");
    expect(label("span", "2026-09-07", "2026-09-13")).toBe("Sep 7 – 13, 2026");
  });

  it("writes zh-Hans dates with the year kept on every span", () => {
    expect(label("day", "2026-12-02", "2026-12-02", ZH)).toBe("2026年12月2日");
    expect(label("span", "2026-11-24", "2026-11-30", ZH)).toBe("2026年11月24日 – 30日");
    expect(label("span", "2026-11-30", "2026-12-02", ZH)).toBe("2026年11月30日 – 12月2日");
    expect(label("span", "2025-12-29", "2026-01-04", ZH)).toBe("2025年12月29日 – 2026年1月4日");
    expect(label("month", "2026-11-01", "2026-11-30", ZH)).toBe("2026年11月");
    expect(label("year", "2025-01-01", "2025-12-31", ZH)).toBe("2025年");
    expect(label("range", "2024-05-25", "2025-05-25", ZH)).toBe("2024年5月25日 – 2025年5月25日");
  });

  it("falls back to period_label without a usable range", () => {
    expect(formatPeriodLabel({ period_label: "December 2026", period_range: null }, ZH)).toBe("December 2026");
    expect(formatPeriodLabel({ period_label: "December 2026" }, ZH)).toBe("December 2026");
    expect(formatPeriodLabel({ period_label: "x", period_range: { kind: "day", start: "bad", end: "bad" } }, ZH)).toBe("x");
    // Well-formed but impossible dates fall back too, instead of throwing.
    for (const bad of ["2026-13-01", "2026-00-10", "2026-02-30", "2026-11-00"]) {
      expect(formatPeriodLabel({ period_label: "x", period_range: { kind: "span", start: bad, end: bad } }, EN)).toBe("x");
      expect(formatPeriodLabel({ period_label: "x", period_range: { kind: "day", start: bad, end: bad } }, ZH)).toBe("x");
    }
  });
});

describe("chart bucket labels", () => {
  const EN = CATALOG.en.chart.bucketLabel;
  const ZH = CATALOG["zh-Hans"].chart.bucketLabel;

  it("keeps the English label from Rust", () => {
    expect(EN("3PM", "15")).toBe("3PM");
    expect(EN("Dec 1", "2026-12-01")).toBe("Dec 1");
  });

  it("words every sort_key format in Chinese", () => {
    expect(ZH("12AM", "00")).toBe("0时");
    expect(ZH("9AM", "09")).toBe("9时");
    // The hour as written, not converted to this machine's time zone.
    expect(ZH("3PM", "2026-12-04T15:00:00+0800")).toBe("15时");
    expect(ZH("3pm", "2026-12-04T15:07:21.123-05:00")).toBe("15时");
    expect(ZH("Dec 1", "2026-12-01")).toBe("12月1日");
    expect(ZH("Dec", "2026-12")).toBe("12月");
  });

  it("leaves device names and unknown keys alone", () => {
    expect(ZH("01", "01")).toBe("01");
    expect(ZH("2026-12", "2026-12")).toBe("2026-12");
    expect(ZH("my-mac", "my-mac")).toBe("my-mac");
    expect(ZH("Dec 1", undefined)).toBe("Dec 1");
    expect(ZH("Dec 1", "other")).toBe("Dec 1");
  });
});

describe("chart shareAria", () => {
  it("words pie chart shareAria for both cost and token modes", () => {
    const en = CATALOG.en.chart;
    const zh = CATALOG["zh-Hans"].chart;
    expect(en.shareAria(false, en.nounModel)).toBe("Cost share by model");
    expect(en.shareAria(true, en.nounProject)).toBe("Token share by project");
    expect(zh.shareAria(false, zh.nounModel)).toBe("按模型的费用占比");
    expect(zh.shareAria(true, zh.nounProject)).toBe("按项目的 Token 占比");
  });
});

describe("桌面版双语显示", () => {
  it("英文保留每个插值参数，包含单数和复数", () => {
    const slots = (s: string) => s.match(/\{\d+\}/g)?.sort() ?? [];
    for (const [key, translation] of Object.entries(desktopEnglish)) {
      for (const text of typeof translation === "string" ? [translation] : translation) {
        expect(slots(text), key).toEqual(slots(key));
        expect(text.trim(), key).not.toBe("");
        expect(text, key).not.toMatch(/\p{Script=Han}/u);
      }
    }
  });

  it("切换语言同步更新单位和计费文案，保留模型与供应商原文", () => {
    const rate = { tier: "standard", threshold: 200000, service: "fast" } as RequestRow["rate"];
    const route = { requested: "模型甲", actual: "模型乙" } as RequestRow;
    expect(formatTokens(1_650_000_000)).toBe("16.5亿");
    changeLanguage("en");
    expect(msg("{0} 个活跃会话", 1)).toBe("1 active session");
    expect(msg("{0} 个活跃会话", 2)).toBe("2 active sessions");
    expect(formatCompact(999_980)).toBe("1M");
    expect(formatTokens(1_650_000_000)).toBe("1.65B");
    expect(fmtAgo(60, 120)).toBe("1m ago");
    expect(priceBand(rate)).toBe("Short context · Fast");
    expect(modelRoute(route)[0]).toEqual({ label: "Requested model", model: "模型甲" });
    expect(localModelLabel("模型甲 · 未知供应商")).toBe("模型甲 · Unknown provider");
    expect(alertText({ kind: "no_activity" })).toContain("10 minutes");
    changeLanguage("zh-Hans");
    expect(priceBand(rate)).toBe("短上下文 · 快速");
    expect(msg("{0} 个活跃会话", 2)).toBe("2 个活跃会话");
  });
});
