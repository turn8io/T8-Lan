// Lichtgewicht i18n zonder library. Zes talen; standaard de taal van Windows
// (navigator.language in WebView2 = de weergavetaal), door de gebruiker te overrulen
// via Instellingen. Onbekende systeemtaal valt terug op Engels.

import { de } from "./de";
import { en } from "./en";
import { es } from "./es";
import { fr } from "./fr";
import { it } from "./it";
import { nl, type TKey } from "./nl";

export type { TKey };
export type Lang = "nl" | "en" | "de" | "fr" | "it" | "es";
export type LangSetting = "auto" | Lang;

export const LANGUAGES: { code: LangSetting; label: string }[] = [
  { code: "auto", label: "Auto" },
  { code: "nl", label: "Nederlands" },
  { code: "en", label: "English" },
  { code: "de", label: "Deutsch" },
  { code: "fr", label: "Français" },
  { code: "it", label: "Italiano" },
  { code: "es", label: "Español" },
];

const DICTS: Record<Lang, Record<TKey, string>> = { nl, en, de, fr, it, es };

/** Systeemtaal van Windows (WebView2 geeft de weergavetaal door), of Engels. */
function systemLang(): Lang {
  const tag = (navigator.language || "en").toLowerCase();
  const primary = tag.split(/[-_]/)[0];
  return (primary in DICTS ? primary : "en") as Lang;
}

/** De effectieve taal voor een instelling ("auto" = systeemtaal). */
export function resolveLang(setting: LangSetting | undefined | null): Lang {
  if (!setting || setting === "auto") return systemLang();
  return setting in DICTS ? setting : "en";
}

let current: Lang = systemLang();

/** Stel de actieve taal in; App remount daarna de shell zodat alle teksten verversen. */
export function setLanguage(lang: Lang) {
  current = lang;
}

export function currentLang(): Lang {
  return current;
}

export function t(key: TKey): string {
  return DICTS[current][key] ?? en[key] ?? key;
}
