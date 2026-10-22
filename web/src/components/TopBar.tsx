import { Link } from "react-router";
import { Languages, LayoutDashboard, LogIn, Moon, Sun } from "lucide-react";
import { useMe, useSite, useTheme } from "../lib/hooks";
import { useI18n } from "../lib/i18n";
import { useLive } from "../lib/live";
import { IconButton, cx } from "./ui";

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
    <footer className="mx-auto flex max-w-7xl flex-wrap items-center justify-center gap-x-3 gap-y-1 px-4 pb-8 text-[11px] text-faint">
      <span>
        Powered by{" "}
        <a href="https://github.com/cidmex/Vespera" target="_blank" rel="noopener" className="hover:text-muted">
          Vespera
        </a>{" "}
        {site.data?.version}
      </span>
      {site.data?.geoip_attribution && (
        <a href="https://db-ip.com" target="_blank" rel="noopener" className="hover:text-muted">
          IP Geolocation by DB-IP
        </a>
      )}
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
      <IconButton title={t("Theme")} onClick={toggle}>
        {theme === "dark" ? <Sun className="size-4" /> : <Moon className="size-4" />}
      </IconButton>
    </>
  );
}

export function TopBar() {
  const site = useSite();
  const me = useMe();
  const { connected } = useLive();
  const { t } = useI18n();
  return (
    <header className="sticky top-0 z-30 border-b border-line bg-bg/85 backdrop-blur-md">
      <div className="mx-auto flex h-14 max-w-7xl items-center gap-3 px-4 sm:px-6">
        <Link to="/" className="flex min-w-0 items-center gap-2.5">
          <Logo />
          <span className="truncate text-[15px] font-semibold tracking-tight">{site.data?.site_name ?? "Vespera"}</span>
        </Link>
        <span
          title={connected ? "live" : "reconnecting"}
          className={cx("size-1.5 rounded-full", connected ? "bg-ok" : "bg-warn animate-pulse")}
        />
        <div className="ml-auto flex items-center gap-1">
          <ThemeLangButtons />
          {me.data ? (
            <Link
              to="/admin"
              className="ml-1 inline-flex h-8 items-center gap-1.5 rounded-md border border-line bg-panel px-3 text-xs font-medium hover:bg-panel-2"
            >
              <LayoutDashboard className="size-3.5" />
              {t("Admin")}
            </Link>
          ) : (
            <Link
              to="/login"
              className="ml-1 inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium text-muted hover:bg-panel-2 hover:text-fg"
            >
              <LogIn className="size-3.5" />
              {t("Login")}
            </Link>
          )}
        </div>
      </div>
    </header>
  );
}
