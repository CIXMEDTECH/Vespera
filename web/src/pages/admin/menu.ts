import {
  Activity,
  ArchiveRestore,
  BarChart3,
  Bell,
  BellOff,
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
import { adminPath } from "../../lib/adminBase";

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
  { label: "Dashboard", to: adminPath(), icon: LayoutDashboard, end: true },
  { label: "Nodes", to: adminPath("nodes"), icon: Server },
  { label: "Ping tasks", to: adminPath("ping"), icon: Activity },
  { label: "Status pages", to: adminPath("status-pages"), icon: Gauge },
  {
    label: "Notifications",
    to: adminPath("notify"),
    icon: Bell,
    children: [
      { label: "Channels", to: adminPath("notify/channels"), icon: BellRing },
      { label: "Event rules", to: adminPath("notify/rules"), icon: ListChecks },
      { label: "Maintenance windows", to: adminPath("notify/maintenance"), icon: CalendarClock },
      { label: "Muted nodes", to: adminPath("notify/mutes"), icon: BellOff },
      { label: "Traffic reports", to: adminPath("notify/reports"), icon: BarChart3 },
      { label: "SSH logins", to: adminPath("notify/ssh"), icon: KeyRound },
    ],
  },
  {
    label: "Appearance",
    to: adminPath("themes"),
    icon: Palette,
    children: [
      // Also covers each theme's settings page.
      { label: "Themes", to: adminPath("themes"), icon: Palette },
      { label: "Global theme settings", to: adminPath("appearance"), icon: SwatchBook },
    ],
  },
  {
    label: "System",
    to: adminPath("settings/site"),
    icon: Settings2,
    children: [
      { label: "Site", to: adminPath("settings/site"), icon: House },
      { label: "Agent", to: adminPath("settings/agent"), icon: PlugZap },
      { label: "Database", to: adminPath("settings/database"), icon: Database },
      { label: "Performance", to: adminPath("settings/performance"), icon: Gauge },
      { label: "GeoIP", to: adminPath("settings/geoip"), icon: Globe },
      { label: "Backup & restore", to: adminPath("settings/backup"), icon: ArchiveRestore },
    ],
  },
  {
    label: "Account security",
    to: adminPath("account"),
    icon: ShieldCheck,
    children: [
      { label: "Account", to: adminPath("account"), icon: UserRound, end: true },
      { label: "Sessions", to: adminPath("account/sessions"), icon: MonitorSmartphone },
      { label: "Audit log", to: adminPath("audit"), icon: FileClock },
    ],
  },
  { label: "About", to: adminPath("about"), icon: Info, bottom: true },
];

/** Whether `path` is inside a menu item (or one of its children). */
export function matches(item: MenuItem, path: string): boolean {
  if (item.children) return item.children.some((c) => matches(c, path));
  if (item.end) return path === item.to || path === `${item.to}/`;
  return path === item.to || path.startsWith(`${item.to}/`);
}
