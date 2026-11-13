import { useState } from "react";
import { useLocation } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { Globe, X } from "lucide-react";
import { ADMIN_BASE } from "../lib/adminBase";
import { api, type VisitorInfo } from "../lib/api";
import { countryName } from "../lib/flags";
import { useSite } from "../lib/hooks";
import { useI18n } from "../lib/i18n";
import { cx } from "./ui";

type Mode = "shown" | "masked" | "hidden";
const KEY = "vespera-visitor";

function saved(): Mode {
  try {
    const v = localStorage.getItem(KEY);
    if (v === "masked" || v === "hidden") return v;
  } catch {
    /* ignore */
  }
  return "shown";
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
 * "Your IP: … | region | network" in the bottom left corner of every page of the
 * panel, for whoever is looking at it. A click on the address masks it, and the
 * whole bar folds into its icon.
 */
export function VisitorBadge() {
  const { t, lang } = useI18n();
  const site = useSite();
  const loc = useLocation();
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
  const place = [v.city, v.region, countryName(v.country, lang) || v.country_name].filter(Boolean).filter((x, i, a) => a.indexOf(x) === i).join(", ");
  const network = [v.asn, v.org].filter(Boolean).join(" ");
  // Past the sidebar on admin pages.
  const admin = !!ADMIN_BASE && (loc.pathname === ADMIN_BASE || loc.pathname.startsWith(`${ADMIN_BASE}/`));
  const surface =
    "border border-line bg-panel/80 shadow-lg shadow-black/5 backdrop-blur-xl backdrop-saturate-150 " +
    "[@media(prefers-reduced-transparency:reduce)]:bg-panel [@media(prefers-reduced-transparency:reduce)]:backdrop-blur-none";
  // Both forms leave and arrive through the corner they sit in.
  const spring = { type: "spring", bounce: 0, duration: 0.35 } as const;
  const corner = { opacity: 0, scale: 0.92, y: 8 };
  const sep = <span className="shrink-0 text-faint/60">|</span>;

  return (
    <div className={cx("pointer-events-none fixed bottom-4 left-4 z-40 max-w-[calc(100vw-2rem)]", admin && "lg:left-64 lg:max-w-[calc(100vw-17rem)]")}>
      <AnimatePresence mode="wait" initial={false}>
        {mode === "hidden" ? (
          <motion.button
            key="icon"
            type="button"
            title={t("Show my IP address")}
            onClick={() => setMode("shown")}
            initial={corner}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={corner}
            transition={spring}
            style={{ transformOrigin: "bottom left" }}
            className={cx("pointer-events-auto flex size-9 items-center justify-center rounded-full text-info transition-transform duration-100 active:scale-95", surface)}
          >
            <Globe className="size-4" />
          </motion.button>
        ) : (
          <motion.div
            key="bar"
            initial={corner}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={corner}
            transition={spring}
            style={{ transformOrigin: "bottom left" }}
            className={cx("pointer-events-auto flex h-10 items-center gap-2.5 rounded-full pr-1.5 pl-3.5 text-sm", surface)}
          >
            <Globe className="size-4 shrink-0 text-info" />
            <span className="shrink-0 text-muted">{t("Your IP:")}</span>
            <button
              type="button"
              onClick={() => setMode(mode === "shown" ? "masked" : "shown")}
              title={mode === "shown" ? t("Hide the address") : t("Show the address")}
              className="num min-w-0 truncate font-mono font-semibold transition-opacity active:opacity-60"
            >
              {mode === "shown" ? v.ip : maskIp(v.ip)}
            </button>
            {place && (
              <>
                {sep}
                <span className="shrink-0 text-muted">{place}</span>
              </>
            )}
            {network && (
              <>
                {sep}
                <span className="hidden min-w-0 truncate text-muted sm:inline" title={network}>
                  {network}
                </span>
              </>
            )}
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
