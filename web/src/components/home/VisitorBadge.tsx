import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { Eye, EyeOff, MapPin, X } from "lucide-react";
import { api, type VisitorInfo } from "../../lib/api";
import { countryName } from "../../lib/flags";
import { useSite } from "../../lib/hooks";
import { useI18n } from "../../lib/i18n";
import { RegionFlag } from "../RegionFlag";

type Mode = "shown" | "masked" | "hidden";
const KEY = "vespera-visitor";

function saved(): Mode {
  try {
    const v = localStorage.getItem(KEY);
    if (v === "shown" || v === "hidden") return v;
  } catch {
    /* ignore */
  }
  // Masked until asked: screenshots and shared screens should not give an address away.
  return "masked";
}

/** `203.0.**.**`, `2001:db8:**`: enough to recognize, not enough to find. */
export function maskIp(ip: string): string {
  if (ip.includes(":")) {
    return `${ip.split(":").filter(Boolean).slice(0, 2).join(":")}:**`;
  }
  const p = ip.split(".");
  return p.length === 4 ? `${p[0]}.${p[1]}.**.**` : "**";
}

/**
 * The visitor's own IP address, region and network, floating in the bottom left
 * corner. The address is masked until clicked, and the whole badge folds away.
 */
export function VisitorBadge() {
  const { t, lang } = useI18n();
  const site = useSite();
  const [mode, setModeState] = useState<Mode>(saved);
  const q = useQuery({
    queryKey: ["visitor"],
    queryFn: () => api.get<VisitorInfo>("/api/public/visitor"),
    enabled: site.data?.visitor_info === true,
    staleTime: Infinity,
    retry: false,
  });
  const v = q.data;
  if (!site.data?.visitor_info || !v) return null;

  const setMode = (m: Mode) => {
    setModeState(m);
    try {
      localStorage.setItem(KEY, m);
    } catch {
      /* ignore */
    }
  };
  const place = [v.city, v.region, countryName(v.country, lang) || v.country_name].filter(Boolean).filter((x, i, a) => a.indexOf(x) === i);
  const network = [v.asn, v.org].filter(Boolean).join(" · ");
  const surface =
    "border border-line bg-panel/80 shadow-lg shadow-black/5 backdrop-blur-xl backdrop-saturate-150 " +
    "motion-reduce:transition-none [@media(prefers-reduced-transparency:reduce)]:bg-panel [@media(prefers-reduced-transparency:reduce)]:backdrop-blur-none";
  // Both forms leave and arrive through the corner they sit in.
  const spring = { type: "spring", bounce: 0, duration: 0.35 } as const;
  const corner = { opacity: 0, scale: 0.9, y: 8 };

  return (
    <div className="pointer-events-none fixed bottom-4 left-4 z-40 max-w-[calc(100vw-2rem)]">
      <AnimatePresence mode="wait" initial={false}>
        {mode === "hidden" ? (
          <motion.button
            key="pill"
            type="button"
            title={t("Show my IP address")}
            onClick={() => setMode("masked")}
            initial={corner}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={corner}
            transition={spring}
            style={{ transformOrigin: "bottom left" }}
            className={`pointer-events-auto flex size-9 items-center justify-center rounded-full text-muted transition-transform duration-100 hover:text-fg active:scale-95 ${surface}`}
          >
            <MapPin className="size-4" />
          </motion.button>
        ) : (
          <motion.div
            key="card"
            initial={corner}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={corner}
            transition={spring}
            style={{ transformOrigin: "bottom left" }}
            className={`pointer-events-auto flex items-center gap-3 rounded-2xl py-2.5 pr-2 pl-3.5 ${surface}`}
          >
            <RegionFlag code={v.country} size="md" fallback />
            <div className="min-w-0">
              <button
                type="button"
                onClick={() => setMode(mode === "shown" ? "masked" : "shown")}
                title={mode === "shown" ? t("Hide the address") : t("Show the address")}
                className="group flex max-w-full items-center gap-1.5 text-left"
              >
                <span className="num truncate font-mono text-sm font-medium">{mode === "shown" ? v.ip : maskIp(v.ip)}</span>
                {mode === "shown" ? (
                  <EyeOff className="size-3.5 shrink-0 text-faint group-hover:text-muted" />
                ) : (
                  <Eye className="size-3.5 shrink-0 text-faint group-hover:text-muted" />
                )}
              </button>
              {(place.length > 0 || network) && (
                <div className="mt-0.5 max-w-64 truncate text-[11px] text-muted">
                  {place.join(", ")}
                  {place.length > 0 && network && <span className="text-faint"> · </span>}
                  {network}
                </div>
              )}
            </div>
            <button
              type="button"
              title={t("Hide")}
              onClick={() => setMode("hidden")}
              className="flex size-7 shrink-0 items-center justify-center rounded-full text-faint transition-colors hover:bg-panel-2 hover:text-fg active:scale-95"
            >
              <X className="size-3.5" />
            </button>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
