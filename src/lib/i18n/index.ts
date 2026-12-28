import { derived } from "svelte/store";
import { locale, type Locale } from "./language.js";
import { en } from "./en.js";
import { zhHans } from "./zh-Hans.js";
import type { Messages } from "./messages.js";

/** 用量看板和图表共用的双语文案。 */
export const CATALOG: Record<Locale, Messages> = { en, "zh-Hans": zhHans };
export const tr = derived(locale, (language) => CATALOG[language]);
