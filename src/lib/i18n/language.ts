import { fromStore, readonly, writable } from "svelte/store";

export type Locale = "zh-Hans" | "en";

const key = "tide-language";
const selected = writable<Locale>("zh-Hans");
/** 窗口只订阅语言，变更统一经过偏好同步。 */
export const locale = readonly(selected);
const current = fromStore(locale);

/** 供组件和格式化函数同步读取语言，切换时仅更新依赖该值的视图。 */
export function isEnglish(): boolean {
  return current.current === "en";
}

/** 日期、时间和数字使用当前语言，时区沿用本机设置。 */
export function intlLocale(): string {
  return isEnglish() ? "en-US" : "zh-CN";
}

function apply(next: Locale) {
  document.documentElement.lang = next;
  selected.set(next);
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
