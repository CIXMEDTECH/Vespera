import { Suspense, lazy, useEffect, useState } from "react";
import { Link, NavLink, Navigate, Route, Routes, useLocation } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { ChevronRight, LogOut, Menu, X } from "lucide-react";
import { adminPath } from "../../lib/adminBase";
import { api, type SetupInfo } from "../../lib/api";
import { buildLabel, useMe, useSignOut, useSite, useSystem } from "../../lib/hooks";
import { SPRING_PRESS } from "../../lib/glass";
import { useI18n } from "../../lib/i18n";
import { AccentMenu } from "../../components/AccentMenu";
import { Logo, ThemeLangButtons } from "../../components/TopBar";
import { IconButton, Spinner, cx } from "../../components/ui";
import Login from "../Login";
import Dashboard from "./Dashboard";
import Setup from "./Setup";
import { matches, useMenu, type MenuItem } from "./menu";

const Nodes = lazy(() => import("./Nodes"));
const NodeReport = lazy(() => import("./NodeReport"));
const PingTasks = lazy(() => import("./PingTasks"));
const Notify = lazy(() => import("./notify"));
const StatusPages = lazy(() => import("./StatusPages"));
const AccountPage = lazy(() => import("./Account"));
const ThemesPage = lazy(() => import("./Themes"));
const ThemeSettings = lazy(() => import("./ThemeSettings"));
const ThemeGlobal = lazy(() => import("./settings/ThemeGlobal"));
const AuditPage = lazy(() => import("./Audit"));
const AboutPage = lazy(() => import("./About"));
const SiteSettings = lazy(() => import("./settings/Site"));
const AgentSettings = lazy(() => import("./settings/Agent"));
const DatabaseSettings = lazy(() => import("./settings/Database"));
const GeoIpSettings = lazy(() => import("./settings/GeoIp"));
const BackupSettings = lazy(() => import("./settings/Backup"));
const Performance = lazy(() => import("./settings/Performance"));
const PluginsPage = lazy(() => import("./Plugins"));
const PluginMarket = lazy(() => import("./PluginMarket"));
const PluginSettings = lazy(() => import("./PluginSettings"));
const PluginPage = lazy(() => import("./PluginPage"));

/** Sections whose sub-pages animate on their own when switching between them. */
const NESTED = ["settings", "notify", "themes", "plugins"];

export default function AdminLayout() {
  const me = useMe();
  const logout = useSignOut();
  const loc = useLocation();
  const setup = useQuery({
    queryKey: ["setup"],
    queryFn: () => api.get<SetupInfo>("/api/admin/setup"),
    enabled: !!me.data,
    staleTime: Infinity,
  });

  if (me.isLoading || (me.data && setup.isLoading))
    return (
      <div className="flex h-screen items-center justify-center">
        <Spinner />
      </div>
    );
  // Signing in happens right here, so the admin path works without knowing /login.
  if (!me.data) return <Login />;
  if (setup.data && !setup.data.done) return <Setup info={setup.data} />;


  return (
    <div className="min-h-screen lg:flex">
      <aside className="admin-rail sticky top-0 z-30 hidden h-screen w-60 shrink-0 flex-col border-r border-line bg-panel lg:flex">
        <SidebarBrand />
        <SideNav />
        <SidebarFooter username={me.data.username} onLogout={logout} />
      </aside>
      <MobileBar username={me.data.username} onLogout={logout} />
      <main className="min-w-0 flex-1 px-4 py-6 sm:px-6 lg:px-8">
        <div className="mx-auto max-w-6xl">
          <AnimatePresence mode="wait" initial={false}>
            <motion.div
              // Sub-pages of a section (e.g. notify/ssh) animate on their own.
              key={loc.pathname.split("/").slice(2, NESTED.includes(loc.pathname.split("/")[2]) ? 4 : 3).join("/")}
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -4 }}
              transition={{ duration: 0.16, ease: "easeOut" }}
            >
              {/* Pages loaded on demand show a spinner here, not instead of the whole layout. */}
              <Suspense
                fallback={
                  <div className="flex justify-center py-20">
                    <Spinner />
                  </div>
                }
              >
              <Routes location={loc}>
                <Route index element={<Dashboard />} />
                <Route path="nodes" element={<Nodes />} />
                <Route path="nodes/:uuid/report" element={<NodeReport />} />
                <Route path="ping" element={<PingTasks />} />
                <Route path="status-pages" element={<StatusPages />} />
                <Route path="ssh" element={<Navigate to={adminPath("notify/ssh")} replace />} />
                <Route path="alerts" element={<Navigate to={adminPath("notify/rules")} replace />} />
                <Route path="alerts/ssh" element={<Navigate to={adminPath("notify/ssh")} replace />} />
                <Route path="notify/*" element={<Notify />} />
                <Route path="themes" element={<ThemesPage />} />
                <Route path="appearance" element={<ThemeGlobal />} />
                <Route path="plugins" element={<PluginsPage />} />
                <Route path="plugins/market" element={<PluginMarket />} />
                <Route path="plugins/:id/settings" element={<PluginSettings />} />
                <Route path="plugins/:id/page/:index" element={<PluginPage />} />
                <Route path="themes/:short/settings" element={<ThemeSettings />} />
                <Route path="settings" element={<Navigate to={adminPath("settings/site")} replace />} />
                <Route path="settings/site" element={<SiteSettings />} />
                <Route path="settings/appearance" element={<Navigate to={adminPath("themes/default/settings")} replace />} />
                <Route path="settings/agent" element={<AgentSettings />} />
                <Route path="settings/database" element={<DatabaseSettings />} />
                <Route path="settings/performance" element={<Performance />} />
                <Route path="settings/geoip" element={<GeoIpSettings />} />
                <Route path="settings/backup" element={<BackupSettings />} />
                <Route path="account/*" element={<AccountPage />} />
                <Route path="audit" element={<AuditPage />} />
                <Route path="about" element={<AboutPage />} />
                <Route path="*" element={<Navigate to={adminPath()} replace />} />
              </Routes>
              </Suspense>
            </motion.div>
          </AnimatePresence>
        </div>
      </main>
    </div>
  );
}

function SidebarBrand({ onNavigate }: { onNavigate?: () => void }) {
  const { t } = useI18n();
  const site = useSite();
  const system = useSystem();
  const s = system.data;
  return (
    <div className="shrink-0 pb-1">
      <a href="/" title={t("View site")} className="flex h-12 items-center gap-2.5 px-4 transition-opacity hover:opacity-75">
        <Logo />
        <span className="truncate text-sm font-semibold">{site.data?.site_name ?? "Vespera"}</span>
      </a>
      {s && (
        <div className="flex h-5 items-center gap-2 px-4">
          <span className="num min-w-0 truncate font-mono text-[10px] text-faint" title={s.build_time || undefined}>
            {buildLabel(s)}
          </span>
          {s.update.has_update && (
            <Link
              to={adminPath("about")}
              onClick={onNavigate}
              title={t("Version {version} is available", { version: s.update.latest ?? "" })}
              className="ml-auto flex shrink-0 items-center gap-1 rounded-full bg-accent/15 px-1.5 py-px text-[10px] font-medium text-accent transition-colors hover:bg-accent/25"
            >
              <span className="size-1.5 rounded-full bg-accent" />
              {t("Update")}
            </Link>
          )}
        </div>
      )}
    </div>
  );
}

function SidebarFooter({ username, onLogout }: { username: string; onLogout: () => void }) {
  const { t } = useI18n();
  return (
    <div className="shrink-0 border-t border-line p-3">
      <div className="flex items-center gap-1">
        <span className="truncate px-2 text-xs text-faint">{username}</span>
        <div className="ml-auto flex gap-2">
          <AccentMenu />
          <ThemeLangButtons />
          <IconButton onClick={onLogout} title={t("Logout")}>
            <LogOut className="size-4" />
          </IconButton>
        </div>
      </div>
    </div>
  );
}

/** Two-level navigation; a group opens while one of its pages is shown. */
function SideNav({ onNavigate }: { onNavigate?: () => void }) {
  const loc = useLocation();
  const menu = useMenu();
  const top = menu.filter((m) => !m.bottom);
  const bottom = menu.filter((m) => m.bottom);
  return (
    // The padding leaves room for the ring of the active item, which the scroll box would clip.
    <nav className="admin-nav flex min-h-0 flex-1 flex-col overflow-y-auto px-3 pt-1 pb-3">
      <div className="space-y-2">
        {top.map((m) => (m.children ? <NavGroup key={m.label} item={m} path={loc.pathname} onNavigate={onNavigate} /> : <NavItem key={m.to} item={m} onNavigate={onNavigate} />))}
      </div>
      <div className="mt-auto space-y-2 pt-3">
        {bottom.map((m) => (
          <NavItem key={m.to} item={m} onNavigate={onNavigate} />
        ))}
      </div>
    </nav>
  );
}

function NavItem({ item, nested, onNavigate }: { item: MenuItem; nested?: boolean; onNavigate?: () => void }) {
  const { t } = useI18n();
  return (
    <NavLink
      to={item.to}
      end={item.end}
      onClick={onNavigate}
      className={({ isActive }) =>
        cx(
          "relative flex h-10 items-center gap-2.5 rounded-md px-3 text-sm whitespace-nowrap transition-colors",
          nested && "h-8 pl-9 text-[13px]",
          isActive ? "font-medium text-fg" : "text-muted hover:bg-panel-2/70 hover:text-fg",
        )
      }
    >
      {({ isActive }) => (
        <>
          {isActive && (
            <motion.span
              layoutId="admin-nav"
              className="absolute inset-0 rounded-md bg-panel-2 ring-1 ring-line"
              transition={SPRING_PRESS}
            />
          )}
          {!nested && <item.icon className="relative size-4" />}
          <span className="relative truncate">{item.raw ? item.label : t(item.label)}</span>
        </>
      )}
    </NavLink>
  );
}

function NavGroup({ item, path, onNavigate }: { item: MenuItem; path: string; onNavigate?: () => void }) {
  const { t } = useI18n();
  const active = matches(item, path);
  const [open, setOpen] = useState(active);
  useEffect(() => {
    if (active) setOpen(true);
  }, [active]);
  return (
    <div>
      <button
        type="button"
        onClick={() => setOpen(!open)}
        aria-expanded={open}
        className={cx(
          "flex h-10 w-full items-center gap-2.5 rounded-md px-3 text-sm whitespace-nowrap transition-colors",
          active ? "text-fg" : "text-muted hover:bg-panel-2/70 hover:text-fg",
        )}
      >
        <item.icon className="size-4" />
        <span className={cx(active && "font-medium")}>{t(item.label)}</span>
        <motion.span animate={{ rotate: open ? 90 : 0 }} transition={{ duration: 0.15 }} className="ml-auto inline-flex text-faint">
          <ChevronRight className="size-3.5" />
        </motion.span>
      </button>
      <AnimatePresence initial={false}>
        {open && (
          <motion.div
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={{ duration: 0.18, ease: "easeOut" }}
            className="relative overflow-hidden"
          >
            <span className="absolute top-1 bottom-1 left-[1.3rem] w-px bg-line" />
            <div className="space-y-2 py-0.5">
              {item.children!.map((c) => (
                <NavItem key={c.to} item={c} nested onNavigate={onNavigate} />
              ))}
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

/** Top bar with a drawer for the navigation below the `lg` breakpoint. */
function MobileBar({ username, onLogout }: { username: string; onLogout: () => void }) {
  const { t } = useI18n();
  const site = useSite();
  const loc = useLocation();
  const [open, setOpen] = useState(false);
  const menu = useMenu();
  const current = menu.flatMap((m) => m.children ?? [m]).find((m) => matches(m, loc.pathname));
  useEffect(() => {
    document.body.style.overflow = open ? "hidden" : "";
    return () => {
      document.body.style.overflow = "";
    };
  }, [open]);
  return (
    <>
      <header className="mobile-topbar sticky top-0 z-30 flex h-14 items-center gap-2 border-b border-line bg-panel/90 px-3 backdrop-blur lg:hidden">
        <IconButton onClick={() => setOpen(true)} title={t("Menu")}>
          <Menu className="size-5" />
        </IconButton>
        <a href="/" title={t("View site")} className="shrink-0">
          <Logo className="size-6" />
        </a>
        <span className="min-w-0 truncate text-sm font-semibold">{current ? (current.raw ? current.label : t(current.label)) : (site.data?.site_name ?? "Vespera")}</span>
        <div className="ml-auto flex items-center gap-2">
          <ThemeLangButtons />
        </div>
      </header>
      <AnimatePresence>
        {open && (
          <div className="fixed inset-0 z-50 lg:hidden">
            <motion.div
              className="absolute inset-0 bg-black/40 backdrop-blur-[2px]"
              onClick={() => setOpen(false)}
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
            />
            <motion.aside
              initial={{ x: "-100%" }}
              animate={{ x: 0 }}
              exit={{ x: "-100%" }}
              transition={{ type: "spring", stiffness: 420, damping: 40 }}
              className="mobile-drawer absolute inset-y-0 left-0 flex w-72 max-w-[85vw] flex-col border-r border-line bg-panel shadow-2xl"
            >
              <div className="flex items-center pr-2">
                <div className="min-w-0 flex-1">
                  <SidebarBrand onNavigate={() => setOpen(false)} />
                </div>
                <IconButton onClick={() => setOpen(false)} title={t("Close")}>
                  <X className="size-4" />
                </IconButton>
              </div>
              <SideNav onNavigate={() => setOpen(false)} />
              <SidebarFooter username={username} onLogout={onLogout} />
            </motion.aside>
          </div>
        )}
      </AnimatePresence>
    </>
  );
}

export function PageHeader({ title, sub, right }: { title: string; sub?: React.ReactNode; right?: React.ReactNode }) {
  return (
    <div className="mb-5 flex flex-wrap items-end justify-between gap-3">
      <div>
        <h1 className="text-lg font-semibold tracking-tight">{title}</h1>
        {sub && <p className="mt-0.5 text-sm text-muted">{sub}</p>}
      </div>
      {right && <div className="flex items-center gap-2">{right}</div>}
    </div>
  );
}
