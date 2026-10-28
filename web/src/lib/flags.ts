/** URL of the flag image for an ISO 3166 country code (see the flags plugin in vite.config.ts). */
export function flagUrl(code: string | null | undefined): string | null {
  if (!code || !/^[a-z]{2}$/i.test(code)) return null;
  return `/flags/${code.toUpperCase()}.svg`;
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
