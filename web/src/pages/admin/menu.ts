import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  Activity,
  ArchiveRestore,
  BarChart3,
  Bell,
  BellRing,
  Database,
  FileClock,
  Gauge,
  Globe,
  House,
  Info,
  KeyRound,
  LayoutDashboard,
  LayoutTemplate,
  ListChecks,
  MonitorSmartphone,
  Palette,
  PlugZap,
  Server,
  Settings2,
  ShieldCheck,
  UserRound,
  type LucideIcon,
} from "lucide-react";
import { api, localText, type ThemeList } from "../../lib/api";
import { useI18n } from "../../lib/i18n";

export interface MenuItem {
  /** English label; translated at render time. */
  label: string;
  /** Already localized label, used instead of `label` (e.g. a theme's own menu name). */
  text?: string;
  to: string;
  icon: LucideIcon;
  /** Only active on an exact match. */
  end?: boolean;
  children?: MenuItem[];
  /** Pinned to the bottom of the sidebar. */
  bottom?: boolean;
}

export const MENU: MenuItem[] = [
  { label: "Dashboard", to: "/admin", icon: LayoutDashboard, end: true },
  { label: "Nodes", to: "/admin/nodes", icon: Server },
  { label: "Ping tasks", to: "/admin/ping", icon: Activity },
  {
    label: "Notifications",
    to: "/admin/notify",
    icon: Bell,
    children: [
      { label: "Channels", to: "/admin/notify/channels", icon: BellRing },
      { label: "Event rules", to: "/admin/notify/rules", icon: ListChecks },
      { label: "Load alerts", to: "/admin/notify/load", icon: Gauge },
      { label: "Traffic reports", to: "/admin/notify/reports", icon: BarChart3 },
      { label: "SSH logins", to: "/admin/notify/ssh", icon: KeyRound },
    ],
  },
  {
    label: "Appearance",
    to: "/admin/themes",
    icon: Palette,
    // The active theme's settings page is added by `useMenu`.
    children: [{ label: "Themes", to: "/admin/themes", icon: Palette, end: true }],
  },
  {
    label: "System",
    to: "/admin/settings/site",
    icon: Settings2,
    children: [
      { label: "Site", to: "/admin/settings/site", icon: House },
      { label: "Agent", to: "/admin/settings/agent", icon: PlugZap },
      { label: "Database", to: "/admin/settings/database", icon: Database },
      { label: "GeoIP", to: "/admin/settings/geoip", icon: Globe },
      { label: "Backup & restore", to: "/admin/settings/backup", icon: ArchiveRestore },
    ],
  },
  {
    label: "Account security",
    to: "/admin/account",
    icon: ShieldCheck,
    children: [
      { label: "Account", to: "/admin/account", icon: UserRound, end: true },
      { label: "Sessions", to: "/admin/account/sessions", icon: MonitorSmartphone },
      { label: "Audit log", to: "/admin/audit", icon: FileClock },
    ],
  },
  { label: "About", to: "/admin/about", icon: Info, bottom: true },
];

/** The menu with a link to the active theme's settings, when it has any. */
export function useMenu(): MenuItem[] {
  const { t, lang } = useI18n();
  const themes = useQuery({ queryKey: ["themes"], queryFn: () => api.get<ThemeList>("/api/admin/themes"), staleTime: 60_000 });
  return useMemo(() => {
    const active = themes.data?.active ?? "default";
    const m = themes.data?.themes.find((x) => x.short === active);
    let item: MenuItem | null = null;
    if (active === "default")
      item = { label: "Theme settings", text: t("Built-in theme settings"), to: "/admin/themes/default/settings", icon: LayoutTemplate };
    else if (m?.configuration.some((c) => c.type !== "title"))
      item = {
        label: "Theme settings",
        text: localText(m.menu_name, lang) || t("{theme} settings", { theme: m.name }),
        to: `/admin/themes/${m.short}/settings`,
        icon: LayoutTemplate,
      };
    return MENU.map((g) => (g.label === "Appearance" && item ? { ...g, children: [...g.children!, item] } : g));
  }, [themes.data, t, lang]);
}

/** Whether `path` is inside a menu item (or one of its children). */
export function matches(item: MenuItem, path: string): boolean {
  if (item.children) return item.children.some((c) => matches(c, path));
  if (item.end) return path === item.to || path === `${item.to}/`;
  return path === item.to || path.startsWith(`${item.to}/`);
}
