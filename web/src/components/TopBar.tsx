import { AccentMenu } from "./AccentMenu";
import { Link } from "react-router";
import { AnimatePresence, motion } from "motion/react";
import { Activity, Languages, LayoutDashboard, LogIn, Moon, RefreshCw, Sun } from "lucide-react";
import { useMe, useNow, useSite, useTheme } from "../lib/hooks";
import { useI18n } from "../lib/i18n";
import { live as liveStore, useLive } from "../lib/live";
import { IconButton, cx } from "./ui";
import { SkinLayer } from "./SiteBackground";

export function Logo({ className }: { className?: string }) {
  const site = useSite();
  const v = site.data?.logo_version ?? 0;
  if (v > 0) return <img src={`/logo?v=${v}`} alt="" className={cx("size-7 rounded-lg object-contain", className)} />;
  return (
    <svg viewBox="0 0 32 32" className={cx("size-7", className)} aria-hidden>
      <rect width="32" height="32" rx="8" className="fill-fg" />
      <path d="M16 5l2.6 8.4L27 16l-8.4 2.6L16 27l-2.6-8.4L5 16l8.4-2.6z" fill="var(--accent)" />
    </svg>
  );
}

/** Small attribution / version footer for public pages. */
export function SiteFooter() {
  const site = useSite();
  return (
    <footer className="site-footer mx-auto flex max-w-[88rem] flex-wrap items-center justify-center gap-x-3 gap-y-1 px-4 pb-6 text-[11px] text-faint">
      <span>
        Powered by{" "}
        <a href="https://github.com/CIXMEDTECH/Vespera" target="_blank" rel="noopener" className="hover:text-muted">
          Vespera
        </a>{" "}
        {site.data?.version}
      </span>
      {(site.data?.geoip_credits ?? []).map((c) => (
        <a key={c.name} href={c.url} target="_blank" rel="noopener" className="hover:text-muted">
          IP Geolocation by {c.name}
        </a>
      ))}
    </footer>
  );
}

export function ThemeLangButtons() {
  const [theme, toggle] = useTheme();
  const { lang, setLang, t } = useI18n();
  return (
    <>
      <IconButton title={t("Language")} onClick={() => setLang(lang === "zh" ? "en" : "zh")}>
        <Languages className="size-4" />
      </IconButton>
      <AccentMenu />
      <IconButton title={t("Theme")} onClick={toggle}>
        {theme === "dark" ? <Sun className="size-4" /> : <Moon className="size-4" />}
      </IconButton>
    </>
  );
}

/** Realtime connection state: connecting, live, or reconnecting with a retry button. */
export function ConnectionPill() {
  const { phase, synced, retryAt } = useLive();
  const { t } = useI18n();
  const now = useNow(1000) * 1000;
  const live = phase === "live" && synced;
  const wait = Math.max(0, Math.ceil((retryAt - now) / 1000));
  const label = live
    ? t("Live")
    : phase === "reconnecting"
      ? wait > 0
        ? t("Reconnecting in {s}s", { s: wait })
        : t("Reconnecting…")
      : t("Connecting…");
  return (
    <motion.span
      layout
      transition={{ type: "spring", stiffness: 500, damping: 40 }}
      className={cx(
        "conn-pill inline-flex h-6 shrink-0 items-center gap-1.5 overflow-hidden rounded-full border px-2 text-[11px] font-medium whitespace-nowrap",
        live ? "border-ok/25 bg-ok/10 text-ok" : phase === "reconnecting" ? "border-warn/30 bg-warn/10 text-warn" : "border-info/25 bg-info/10 text-info",
      )}
      role="status"
      aria-live="polite"
    >
      <span className="relative inline-flex size-1.5">
        <span className={cx("absolute inline-flex size-full animate-ping rounded-full opacity-60", live ? "bg-ok" : phase === "reconnecting" ? "bg-warn" : "bg-info")} />
        <span className={cx("relative inline-flex size-1.5 rounded-full", live ? "bg-ok" : phase === "reconnecting" ? "bg-warn" : "bg-info")} />
      </span>
      <AnimatePresence mode="wait" initial={false}>
        <motion.span
          key={label}
          initial={{ opacity: 0, y: 4 }}
          animate={{ opacity: 1, y: 0 }}
          exit={{ opacity: 0, y: -4 }}
          transition={{ duration: 0.15 }}
        >
          {label}
        </motion.span>
      </AnimatePresence>
      {phase === "reconnecting" && (
        <button
          type="button"
          onClick={() => liveStore.retryNow()}
          title={t("Retry now")}
          className="-mr-1 inline-flex size-4 items-center justify-center rounded-full hover:bg-warn/20"
        >
          <RefreshCw className="size-3" />
        </button>
      )}
    </motion.span>
  );
}

/** Thin indeterminate bar under the header while the realtime feed is not live. */
function ConnectingBar() {
  const { phase, synced } = useLive();
  const show = !(phase === "live" && synced);
  return (
    <AnimatePresence>
      {show && (
        <motion.div
          className="absolute inset-x-0 -bottom-px h-0.5 overflow-hidden"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0, transition: { duration: 0.4 } }}
        >
          <motion.div
            className={cx("h-full w-1/3 rounded-full", phase === "reconnecting" ? "bg-warn" : "bg-accent")}
            animate={{ x: ["-100%", "300%"] }}
            transition={{ duration: 1.2, ease: "easeInOut", repeat: Infinity }}
          />
        </motion.div>
      )}
    </AnimatePresence>
  );
}

export function TopBar() {
  const site = useSite();
  const me = useMe();
  const { t } = useI18n();
  return (
    <>
      <SkinLayer />
      <header className="topbar sticky top-0 z-30 border-b border-line bg-bg/85 backdrop-blur-md">
        <ConnectingBar />
        <div className="mx-auto flex h-14 max-w-[88rem] items-center gap-3 px-4 sm:px-6 lg:px-8">
          <Link to="/" className="flex min-w-0 items-center gap-2.5">
            <Logo />
            <span className="topbar-title truncate text-[15px] font-semibold tracking-tight">{site.data?.site_name ?? "Vespera"}</span>
          </Link>
          <ConnectionPill />
          <div className="ml-auto flex items-center gap-1">
            <Link
              to="/latency"
              title={t("Latency overview")}
              className="topbar-btn inline-flex h-8 items-center gap-1.5 rounded-md px-2.5 text-xs font-medium text-muted hover:bg-panel-2 hover:text-fg"
            >
              <Activity className="size-3.5" />
              <span className="hidden sm:inline">{t("Latency")}</span>
            </Link>
            <ThemeLangButtons />
            {me.data ? (
              // A full page load: only pages under the admin path are told where it is.
              <a
                href={me.data.admin_path}
                className="topbar-btn ml-1 inline-flex h-8 items-center gap-1.5 rounded-md border border-line bg-panel px-3 text-xs font-medium hover:bg-panel-2"
              >
                <LayoutDashboard className="size-3.5" />
                {t("Admin")}
              </a>
            ) : (
              <Link
                to="/login"
                className="topbar-btn ml-1 inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium text-muted hover:bg-panel-2 hover:text-fg"
              >
                <LogIn className="size-3.5" />
                {t("Login")}
              </Link>
            )}
          </div>
        </div>
      </header>
    </>
  );
}
