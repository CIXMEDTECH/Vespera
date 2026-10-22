import { countryName, flag } from "../lib/flags";
import { useI18n } from "../lib/i18n";

/** Country flag emoji with the localized country name as tooltip. */
export function RegionFlag({ code, withCode }: { code: string | null | undefined; withCode?: boolean }) {
  const { lang } = useI18n();
  const f = flag(code);
  if (!f) return null;
  return (
    <span title={countryName(code, lang)} className="inline-flex shrink-0 items-center gap-1 text-[13px] leading-none">
      {f}
      {withCode && <span className="font-mono text-[10px] text-faint">{code}</span>}
    </span>
  );
}
