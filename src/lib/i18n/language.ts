import { derived, fromStore } from "svelte/store";
import { settings } from "../stores/settings.js";
import { applyLanguage, resolveLocale, type Locale } from "./locale.js";

const key = "tide-language";
export const locale = derived<typeof settings, Locale>(settings, ($s) => resolveLocale($s.language));
const current = fromStore(locale);

/** 供组件和格式化函数同步读取语言，切换时仅更新依赖该值的视图。 */
export function isEnglish(): boolean {
  return current.current === "en";
}

/** 日期、时间和数字使用当前语言，时区沿用本机设置。 */
export function intlLocale(): string {
  return isEnglish() ? "en-US" : "zh-CN";
}

function apply(locale: Locale) {
  applyLanguage(locale);
  settings.update((s) => s.language === locale ? s : { ...s, language: locale });
}

/** 在挂载窗口前读取偏好，另一窗口修改后立即同步。 */
export function initLanguage() {
  const read = () => apply(localStorage.getItem(key) === "en" ? "en" : "zh-Hans");
  read();
  window.addEventListener("storage", (event) => {
    if (event.key === key || event.key === null) read();
  });
}

/** 保存用户主动选择的语言，不改变币种、主题或监控范围。 */
export function changeLanguage(next: Locale) {
  localStorage.setItem(key, next);
  apply(next);
}
