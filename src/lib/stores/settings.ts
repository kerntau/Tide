import { writable } from "svelte/store";
import type { LanguageSetting } from "../i18n/locale.js";

/** 看板需要的显示偏好。持久化由桌面主窗口负责。 */
export function normalizeSettings({ language = "zh-Hans" }: { language?: LanguageSetting } = {}) {
  return {
    language,
    theme: "light" as "light" | "dark",
    currency: "USD" as "USD" | "CNY",
    costAlertThreshold: 0,
    hiddenModels: [] as string[],
    showCardDetails: true,
    rollingPeriods: false,
  };
}

export const settings = writable(normalizeSettings());
