/** Regional-indicator emoji for an ISO 3166 country code, e.g. "JP" -> 🇯🇵. */
export function flag(code: string | null | undefined): string {
  if (!code || !/^[a-z]{2}$/i.test(code)) return "";
  return String.fromCodePoint(...[...code.toUpperCase()].map((c) => 0x1f1e6 + c.charCodeAt(0) - 65));
}

/** Localized country name, falling back to the code. */
export function countryName(code: string | null | undefined, lang: string): string {
  if (!code) return "";
  try {
    return new Intl.DisplayNames([lang === "zh" ? "zh-CN" : "en"], { type: "region" }).of(code.toUpperCase()) ?? code;
  } catch {
    return code;
  }
}
