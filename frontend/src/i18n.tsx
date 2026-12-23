import { createContext, useContext } from "react";
import type { InterfaceLanguage } from "./lib/types";

/**
 * Match the Rust catalog's normalization so display typography (ellipsis,
 * em dash, curly quotes) still resolves against the English source keys.
 */
export function normalizeKey(text: string): string {
  let out = "";
  let lastSpace = false;
  for (const ch of text) {
    if (ch === "\u2026") {
      out += "...";
      lastSpace = false;
      continue;
    }
    const mapped = ch
      .replace(/[\u2018\u2019\u2032]/g, "'")
      .replace(/[\u201C\u201D\u2033]/g, '"')
      .replace(/[\u2010-\u2014\u2212]/g, "-")
      .replace(/[\u00A0\u202F]/g, " ");
    if (mapped === " ") {
      if (lastSpace) continue;
      lastSpace = true;
    } else {
      lastSpace = false;
    }
    out += mapped;
  }
  return out.trim();
}

export type Translator = (english: string) => string;

export interface I18nValue {
  language: InterfaceLanguage;
  t: Translator;
}

export const I18nContext = createContext<I18nValue>({
  language: "en",
  t: (english) => english,
});

export function useT(): Translator {
  return useContext(I18nContext).t;
}

export function useLanguage(): InterfaceLanguage {
  return useContext(I18nContext).language;
}
