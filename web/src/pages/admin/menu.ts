import {
  Activity,
  ArchiveRestore,
  BarChart3,
  Bell,
  BellRing,
  CalendarClock,
  Database,
  FileClock,
  Gauge,
  Globe,
  House,
  Info,
  KeyRound,
  LayoutDashboard,
  ListChecks,
  MonitorSmartphone,
  Palette,
  PlugZap,
  Server,
  Settings2,
  ShieldCheck,
  SwatchBook,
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
  { label: "Dashboard", to: "/admin", icon: LayoutDashboard, end: true },
  { label: "Nodes", to: "/admin/nodes", icon: Server },
  { label: "Ping tasks", to: "/admin/ping", icon: Activity },
  { label: "Status pages", to: "/admin/status-pages", icon: Gauge },
  {
    label: "Notifications",
    to: "/admin/notify",
    icon: Bell,
    children: [
      { label: "Channels", to: "/admin/notify/channels", icon: BellRing },
      { label: "Event rules", to: "/admin/notify/rules", icon: ListChecks },
      { label: "Maintenance windows", to: "/admin/notify/maintenance", icon: CalendarClock },
      { label: "Traffic reports", to: "/admin/notify/reports", icon: BarChart3 },
      { label: "SSH logins", to: "/admin/notify/ssh", icon: KeyRound },
    ],
  },
  {
    label: "Appearance",
    to: "/admin/themes",
    icon: Palette,
    children: [
      // Also covers each theme's settings page.
      { label: "Themes", to: "/admin/themes", icon: Palette },
      { label: "Global theme settings", to: "/admin/appearance", icon: SwatchBook },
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

/** Whether `path` is inside a menu item (or one of its children). */
export function matches(item: MenuItem, path: string): boolean {
  if (item.children) return item.children.some((c) => matches(c, path));
  if (item.end) return path === item.to || path === `${item.to}/`;
  return path === item.to || path.startsWith(`${item.to}/`);
}
