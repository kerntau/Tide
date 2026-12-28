import { describe, expect, it } from "vitest";

import { localWindow, shiftDay, windowFields } from "./timeWindow.js";
import type { ChartBucket } from "../types/index.js";
import { chartRequestWindow, filterVisibleChartBuckets, getXAxisTicks, shouldHideFutureBucket } from "./chartBuckets.js";

function bucket(label: string, sortKey?: string): ChartBucket {
  return {
    label,
    sort_key: sortKey,
    total: 0,
    segments: [],
  };
}

describe("chartBuckets", () => {
  it("hides future hourly buckets for the live day view", () => {
    const now = new Date(2026, 3, 5, 11, 30, 0);
    const buckets = [
      bucket("8AM", "08"),
      bucket("11AM", "11"),
      bucket("12PM", "12"),
      bucket("2PM", "14"),
    ];

    expect(filterVisibleChartBuckets(buckets, "day", 0, now).map((entry) => entry.label)).toEqual([
      "8AM",
      "11AM",
    ]);
  });

  it("hides future daily buckets for the live month view", () => {
    const now = new Date(2026, 3, 5, 11, 30, 0);
    const buckets = [
      bucket("Apr 1", "2026-04-01"),
      bucket("Apr 5", "2026-04-05"),
      bucket("Apr 6", "2026-04-06"),
      bucket("Apr 12", "2026-04-12"),
    ];

    expect(filterVisibleChartBuckets(buckets, "month", 0, now).map((entry) => entry.label)).toEqual([
      "Apr 1",
      "Apr 5",
    ]);
  });

  it("hides future monthly buckets for the live year view", () => {
    const now = new Date(2026, 3, 5, 11, 30, 0);
    const buckets = [
      bucket("Jan", "2026-01"),
      bucket("Apr", "2026-04"),
      bucket("May", "2026-05"),
      bucket("Dec", "2026-12"),
    ];

    expect(filterVisibleChartBuckets(buckets, "year", 0, now).map((entry) => entry.label)).toEqual([
      "Jan",
      "Apr",
    ]);
  });

  it("hides future rolling buckets for the live 5h view", () => {
    const now = new Date("2026-04-05T11:30:00-04:00");
    const buckets = [
      bucket("9:00", "2026-04-05T09:00:00-04:00"),
      bucket("11:00", "2026-04-05T11:00:00-04:00"),
      bucket("12:00", "2026-04-05T12:00:00-04:00"),
    ];

    expect(filterVisibleChartBuckets(buckets, "5h", 0, now).map((entry) => entry.label)).toEqual([
      "9:00",
      "11:00",
    ]);
  });

  it("keeps future-looking buckets for older offsets and unknown sort keys", () => {
    const now = new Date(2026, 3, 5, 11, 30, 0);
    const buckets = [
      bucket("Apr 5", "2026-04-05"),
      bucket("Apr 20", "2026-04-20"),
      bucket("Other"),
    ];

    expect(filterVisibleChartBuckets(buckets, "month", 1, now).map((entry) => entry.label)).toEqual([
      "Apr 5",
      "Apr 20",
      "Other",
    ]);
    expect(shouldHideFutureBucket("not-a-date", "month", 0, now)).toBe(false);
  });

  it("时段刻度随宽度变化，保留首尾并与柱中心或折线数据点对齐", () => {
    const visibleBuckets = [
      bucket("Apr 1"),
      bucket("Apr 2"),
      bucket("Apr 3"),
      bucket("Apr 4"),
      bucket("Apr 5"),
      bucket("Apr 6"),
    ];

    expect(getXAxisTicks(visibleBuckets, 210, true)).toEqual([
      { label: "Apr 1", position: 0 }, { label: "Apr 4", position: 0.6 }, { label: "Apr 6", position: 1 },
    ]);
    expect(getXAxisTicks([bucket("Apr 1"), bucket("Apr 5")], 120, false)).toEqual([
      { label: "Apr 1", position: 0.25 }, { label: "Apr 5", position: 0.75 },
    ]);
    expect(getXAxisTicks([bucket("Apr 5")], 0, true)).toEqual([{ label: "Apr 5", position: 0.5 }]);
    expect(getXAxisTicks([], 800, false)).toEqual([]);
  });
});

describe("看板时段追溯", () => {
  it("自选范围包含结束分钟，按本地时间跨年并拒绝倒置的起止时间", () => {
    const range = localWindow("2026-12-31", "2027-01-01", "23:55", "00:04")!;
    expect(range[1] - range[0]).toBe(600);
    expect(windowFields(range)).toEqual({ first: "2026-12-31", last: "2027-01-01", from: "23:55", to: "00:04" });
    expect(localWindow("2026-12-31", "2026-12-31", "12:30", "12:29")).toBeNull();
    expect(shiftDay("2024-03-01", -1)).toBe("2024-02-29");
    expect(windowFields(localWindow("2024-02-29", "2024-02-29")!).to).toBe("23:59");
  });

  it("分钟和刻钟追溯按真实边界截断，左右相邻区间没有重叠", () => {
    const key = "2026-12-28T12:15:00+0800";
    const start = Date.parse("2026-12-28T12:15:00+08:00") / 1000;
    expect(chartRequestWindow(key, [start - 10, start + 900], 1)).toEqual([start, start + 60]);
    expect(chartRequestWindow(key, [start + 60, start + 1000], 15)).toEqual([start + 60, start + 900]);
    expect(chartRequestWindow(key, [start + 60, start + 120], 1)).toBeNull();
  });

  it("使用原生时区偏移区分回拨的两个小时，并裁切五小时窗口的首尾", () => {
    const first = Date.parse("2026-11-01T01:00:00-04:00") / 1000;
    const range: [number, number] = [first + 37, first + 4280];
    expect(chartRequestWindow("2026-11-01T01:00:00-0400", range)).toEqual([first + 37, first + 3600]);
    expect(chartRequestWindow("2026-11-01T01:00:00-0500", range)).toEqual([first + 3600, first + 4280]);
    expect(shouldHideFutureBucket("2026-11-01T01:00:00-0500", "day", 0, new Date(first * 1000))).toBe(true);
  });

  it("按本地月、日边界定位，不把下月第一秒算进去", () => {
    const begin = new Date(2026, 11, 1).getTime() / 1000;
    const midnight = new Date(2027, 0, 1).getTime() / 1000;
    const range: [number, number] = [begin, midnight + 120];
    expect(chartRequestWindow("2026-12", range)).toEqual([begin, midnight]);
    expect(chartRequestWindow("2027-01-01", range)).toEqual([midnight, midnight + 120]);
    expect(chartRequestWindow("2027-02-30", range)).toBeNull();
    expect(chartRequestWindow(undefined, range)).toBeNull();
  });
});
