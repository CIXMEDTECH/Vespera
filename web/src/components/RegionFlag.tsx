import { useState } from "react";
import { Globe } from "lucide-react";
import { countryName, flagUrl } from "../lib/flags";
import { useI18n } from "../lib/i18n";
import { cx } from "./ui";

const SIZES = { sm: "h-3 w-[18px]", md: "h-4 w-6", lg: "h-6 w-9" };

/** Country flag with the localized country name as tooltip; a globe when the country is unknown and `fallback` is set. */
export function RegionFlag({
  code,
  withCode,
  size = "sm",
  fallback,
}: {
  code: string | null | undefined;
  withCode?: boolean;
  size?: keyof typeof SIZES;
  fallback?: boolean;
}) {
  const { lang, t } = useI18n();
  const url = flagUrl(code);
  const [broken, setBroken] = useState(false);
  if (!url || broken) {
    if (!fallback) return null;
    return (
      <span title={t("Unknown region")} className={cx("inline-flex shrink-0 items-center justify-center text-faint", SIZES[size])}>
        <Globe className="size-full" />
      </span>
    );
  }
  return (
    <span title={countryName(code, lang)} className="inline-flex shrink-0 items-center gap-1.5 leading-none">
      <img
        src={url}
        alt={code ?? ""}
        loading="lazy"
        onError={() => setBroken(true)}
        className={cx("rounded-[2px] object-cover shadow-[0_0_0_0.5px_rgba(0,0,0,0.18)]", SIZES[size])}
      />
      {withCode && <span className="font-mono text-[10px] text-faint">{code?.toUpperCase()}</span>}
    </span>
  );
}
