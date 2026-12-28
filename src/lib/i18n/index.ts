import { derived } from "svelte/store";
import { locale } from "./language.js";
import { CATALOG } from "./catalog.js";
import type { Messages } from "./messages.js";

export {
  DEFAULT_LANGUAGE,
  SUPPORTED_LANGUAGES,
  applyLanguage,
  detectSystemLocale,
  resolveLocale,
  type LanguageSetting,
  type Locale,
} from "./locale.js";
export type { Messages } from "./messages.js";
export { CATALOG, getMessages, toLocale } from "./catalog.js";

export { locale };

export const tr = derived<typeof locale, Messages>(locale, ($loc) => CATALOG[$loc]);
