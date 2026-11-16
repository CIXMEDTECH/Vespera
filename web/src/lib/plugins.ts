import { useQuery } from "@tanstack/react-query";
import { Bell, CalendarDays, ChartColumn, FileText, Globe, Hand, Image, Mail, Puzzle, Send, Server, Settings2, Shield, Wrench, type LucideIcon } from "lucide-react";
import { api, type PluginInfo } from "./api";

export function usePlugins() {
  return useQuery({ queryKey: ["plugins"], queryFn: () => api.get<PluginInfo[]>("/api/admin/plugins"), staleTime: 30_000 });
}

/** Icons a manifest can name; anything else gets the puzzle piece. */
const ICONS: Record<string, LucideIcon> = {
  bell: Bell,
  calendar: CalendarDays,
  image: Image,
  "bar-chart": ChartColumn,
  chart: ChartColumn,
  file: FileText,
  globe: Globe,
  hand: Hand,
  mail: Mail,
  send: Send,
  server: Server,
  settings: Settings2,
  shield: Shield,
  wrench: Wrench,
};

export function pluginIcon(name: string | undefined): LucideIcon {
  return (name && ICONS[name]) || Puzzle;
}

/** What each permission lets a plugin do, in the words shown before approving it. */
export const PERMISSION_TEXT: Record<string, string> = {
  nodes: "Read the list of nodes, their live status and traffic totals",
  "nodes:ip": "Read the IP addresses of nodes",
  "nodes:billing": "Read what each node costs and when it renews",
  events: "Be told when nodes go offline or come back, and of every notification sent",
  "events:security": "Be told of SSH logins, failed SSH attempts and admin logins, with usernames and source addresses",
  notify: "Send notifications through your channels (at most 30 an hour)",
  http: "Connect to the sites listed below",
  "http:private": "Connect to private addresses, including this server's own network",
  routes: "Offer pages and actions of its own, to signed-in admins only",
  "routes:public": "Be open to anyone at the addresses listed below",
};

/** Permissions worth a second look. */
export const SENSITIVE = ["nodes:ip", "events:security", "http:private", "routes:public"];
