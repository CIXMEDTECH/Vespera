import { NavLink, Navigate, Route, Routes, useLocation, useNavigate } from "react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { Activity, Bell, ExternalLink, LogOut, Palette, Server, Settings as Cog, UserRound } from "lucide-react";
import { api, type SetupInfo } from "../../lib/api";
import { useMe, useSite } from "../../lib/hooks";
import { useI18n } from "../../lib/i18n";
import { live } from "../../lib/live";
import { Logo, ThemeLangButtons } from "../../components/TopBar";
import { IconButton, Spinner, cx } from "../../components/ui";
import Nodes from "./Nodes";
import PingTasks from "./PingTasks";
import Alerts from "./Alerts";
import SettingsPage from "./Settings";
import Setup from "./Setup";
import AccountPage from "./Account";
import ThemesPage from "./Themes";

export default function AdminLayout() {
  const { t } = useI18n();
  const me = useMe();
  const site = useSite();
  const nav = useNavigate();
  const qc = useQueryClient();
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
  if (!me.data) return <Navigate to="/login" replace />;
  if (setup.data && !setup.data.done) return <Setup info={setup.data} />;

  const logout = async () => {
    await api.post("/api/auth/logout");
    await qc.invalidateQueries();
    live.reconnect();
    nav("/");
  };

  const items = [
    { to: "/admin", label: t("Nodes"), icon: Server, end: true },
    { to: "/admin/ping", label: t("Ping tasks"), icon: Activity },
    { to: "/admin/alerts", label: t("Notifications"), icon: Bell },
    { to: "/admin/themes", label: t("Themes"), icon: Palette },
    { to: "/admin/settings", label: t("Settings"), icon: Cog },
    { to: "/admin/account", label: t("Account"), icon: UserRound },
  ];

  return (
    <div className="min-h-screen lg:flex">
      <aside className="sticky top-0 z-30 border-b border-line bg-panel lg:h-screen lg:w-56 lg:shrink-0 lg:border-r lg:border-b-0">
        <div className="flex h-14 items-center gap-2.5 px-4">
          <Logo />
          <span className="truncate text-sm font-semibold">{site.data?.site_name ?? "Vespera"}</span>
          <div className="ml-auto flex items-center lg:hidden">
            <ThemeLangButtons />
            <IconButton onClick={logout} title={t("Logout")}>
              <LogOut className="size-4" />
            </IconButton>
          </div>
        </div>
        <nav className="flex gap-1 overflow-x-auto px-3 pb-2 lg:flex-col lg:px-3 lg:pb-0">
          {items.map((it) => (
            <NavLink
              key={it.to}
              to={it.to}
              end={it.end}
              className={({ isActive }) =>
                cx(
                  "relative flex h-9 shrink-0 items-center gap-2.5 rounded-md px-3 text-sm whitespace-nowrap transition-colors",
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
                      transition={{ type: "spring", stiffness: 500, damping: 40 }}
                    />
                  )}
                  <it.icon className="relative size-4" />
                  <span className="relative">{it.label}</span>
                </>
              )}
            </NavLink>
          ))}
        </nav>
        <div className="absolute right-0 bottom-0 left-0 hidden border-t border-line p-3 lg:block">
          <a href="/" className="flex h-8 items-center gap-2 rounded-md px-2 text-xs text-muted hover:bg-panel-2 hover:text-fg">
            <ExternalLink className="size-3.5" />
            {t("View site")}
          </a>
          <div className="mt-1 flex items-center gap-1">
            <span className="truncate px-2 text-xs text-faint">{me.data.username}</span>
            <div className="ml-auto flex">
              <ThemeLangButtons />
              <IconButton onClick={logout} title={t("Logout")}>
                <LogOut className="size-4" />
              </IconButton>
            </div>
          </div>
        </div>
      </aside>
      <main className="min-w-0 flex-1 px-4 py-6 sm:px-6 lg:px-8">
        <div className="mx-auto max-w-6xl">
          <AnimatePresence mode="wait" initial={false}>
            <motion.div
              // Sub-pages of a section (e.g. /admin/alerts/ssh) animate on their own.
              key={loc.pathname.split("/")[2] ?? ""}
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -4 }}
              transition={{ duration: 0.16, ease: "easeOut" }}
            >
              <Routes location={loc}>
                <Route index element={<Nodes />} />
                <Route path="ping" element={<PingTasks />} />
                <Route path="ssh" element={<Navigate to="/admin/alerts/ssh" replace />} />
                <Route path="alerts/*" element={<Alerts />} />
                <Route path="themes" element={<ThemesPage />} />
                <Route path="settings" element={<SettingsPage />} />
                <Route path="account" element={<AccountPage />} />
                <Route path="*" element={<Navigate to="/admin" replace />} />
              </Routes>
            </motion.div>
          </AnimatePresence>
        </div>
      </main>
    </div>
  );
}

export function PageHeader({ title, sub, right }: { title: string; sub?: string; right?: React.ReactNode }) {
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
