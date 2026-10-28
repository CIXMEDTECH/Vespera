import {
  Activity,
  Bell,
  Database,
  FileClock,
  Globe,
  House,
  Info,
  LayoutTemplate,
  MonitorSmartphone,
  Palette,
  PlugZap,
  Server,
  Settings2,
  ShieldCheck,
  Terminal,
  UserRound,
  type LucideIcon,
} from "lucide-react";

export interface MenuItem {
  /** English label; translated at render time. */
  label: string;
  to: string;
  icon: LucideIcon;
  /** Only active on an exact match. */
  end?: boolean;
  children?: MenuItem[];
  /** Pinned to the bottom of the sidebar. */
  bottom?: boolean;
}

export const MENU: MenuItem[] = [
  { label: "Nodes", to: "/admin", icon: Server, end: true },
  { label: "Ping tasks", to: "/admin/ping", icon: Activity },
  {
    label: "Notifications",
    to: "/admin/alerts",
    icon: Bell,
    children: [
      { label: "Rules & channels", to: "/admin/alerts", icon: Bell, end: true },
      { label: "SSH logins", to: "/admin/alerts/ssh", icon: Terminal },
    ],
  },
  {
    label: "Appearance",
    to: "/admin/themes",
    icon: Palette,
    children: [
      { label: "Themes", to: "/admin/themes", icon: Palette },
      { label: "Home page", to: "/admin/settings/appearance", icon: LayoutTemplate },
    ],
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

/** Whether `path` is inside a menu item (or one of its children). */
export function matches(item: MenuItem, path: string): boolean {
  if (item.children) return item.children.some((c) => matches(c, path));
  if (item.end) return path === item.to || path === `${item.to}/`;
  return path === item.to || path.startsWith(`${item.to}/`);
}
