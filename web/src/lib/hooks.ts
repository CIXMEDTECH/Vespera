import { useEffect, useState } from "react";
import { useNavigate } from "react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, ApiError, type AdminNode, type Me, type PublicNode, type SiteInfo, type SystemInfo } from "./api";
import { live } from "./live";

export function useSite() {
  return useQuery({ queryKey: ["site"], queryFn: () => api.get<SiteInfo>("/api/public/info"), staleTime: 60_000 });
}

/** Every node as the admin sees it; `refetchMs` keeps a page that shows their state fresh. */
export function useAdminNodes(refetchMs?: number) {
  return useQuery({ queryKey: ["admin-nodes"], queryFn: () => api.get<AdminNode[]>("/api/admin/nodes"), refetchInterval: refetchMs });
}

/** This build and its update status; admins only. */
export function useSystem() {
  return useQuery({ queryKey: ["system"], queryFn: () => api.get<SystemInfo>("/api/admin/system"), staleTime: 60_000 });
}

/** `v0.1.0-beta.8.2 (66ACE8C)`; builds outside a release have no build id. */
export function buildLabel(s: Pick<SystemInfo, "version" | "git_sha">): string {
  const build = s.git_sha && s.git_sha !== "unknown" ? ` (${s.git_sha.toUpperCase()})` : "";
  return `v${s.version}${build}`;
}

/** Whether this viewer may run latency tests. */
export function useCanPingTest(): boolean {
  const me = useMe();
  const site = useSite();
  return !!me.data || site.data?.card_ping_test_public === true;
}

/** Signs out. A fully private panel reloads, so nothing of the site stays on screen. */
export function useSignOut() {
  const qc = useQueryClient();
  const nav = useNavigate();
  const site = useSite();
  return async () => {
    await api.post("/api/auth/logout");
    if (site.data?.strict_private) {
      window.location.assign("/login");
      return;
    }
    await qc.invalidateQueries();
    live.reconnect();
    nav("/");
  };
}

export function useMe() {
  return useQuery({
    queryKey: ["me"],
    queryFn: async () => {
      try {
        return await api.get<Me>("/api/auth/me");
      } catch (e) {
        if (e instanceof ApiError && e.status === 401) return null;
        throw e;
      }
    },
    staleTime: 60_000,
  });
}

export function usePublicNodes() {
  const qc = useQueryClient();
  const nav = useNavigate();
  useEffect(() => live.onMeta(() => qc.invalidateQueries({ queryKey: ["public-nodes"] })), [qc]);
  const q = useQuery({
    queryKey: ["public-nodes"],
    queryFn: () => api.get<PublicNode[]>("/api/public/nodes"),
    retry: (n, e) => !(e instanceof ApiError && e.status === 401) && n < 1,
  });
  // Private site: guests are sent to the login page.
  const unauthorized = q.error instanceof ApiError && q.error.status === 401;
  useEffect(() => {
    if (unauthorized) nav("/login", { replace: true });
  }, [unauthorized, nav]);
  return q;
}

/** Ticks every `ms` so relative times re-render. */
export function useNow(ms = 1000): number {
  const [now, setNow] = useState(() => Date.now() / 1000);
  useEffect(() => {
    if (!ms) return;
    const id = window.setInterval(() => setNow(Date.now() / 1000), ms);
    return () => window.clearInterval(id);
  }, [ms]);
  return now;
}

/** What the viewer picked: light, dark, or whatever their device is in. */
export type ThemeMode = "auto" | "light" | "dark";

const THEME_KEY = "vespera-theme";
const systemDark = () => window.matchMedia("(prefers-color-scheme: dark)");

function savedMode(): ThemeMode {
  try {
    const v = localStorage.getItem(THEME_KEY);
    if (v === "light" || v === "dark") return v;
  } catch {
    /* ignore */
  }
  return "auto";
}

/** Dark or not for a mode. "auto" is the site's default mode when it has one, else the device's. */
function isDark(mode: ThemeMode): boolean {
  if (mode !== "auto") return mode === "dark";
  const site = document.querySelector('meta[name="vespera-color-mode"]')?.getAttribute("content");
  if (site === "light" || site === "dark") return site === "dark";
  return systemDark().matches;
}

function paint(mode: ThemeMode) {
  const dark = isDark(mode);
  if (document.documentElement.classList.contains("dark") === dark) return;
  document.documentElement.classList.toggle("dark", dark);
  window.dispatchEvent(new Event("vespera-theme"));
}

// Day turns to night on the device: follow, unless the viewer chose a side.
systemDark().addEventListener("change", () => paint(savedMode()));

/** The viewer's mode and a function that moves on to the next: auto, light, dark. */
export function useTheme(): [ThemeMode, () => void] {
  const [mode, setMode] = useState<ThemeMode>(savedMode);
  const cycle = () => {
    const next: ThemeMode = mode === "auto" ? "light" : mode === "light" ? "dark" : "auto";
    try {
      if (next === "auto") localStorage.removeItem(THEME_KEY);
      else localStorage.setItem(THEME_KEY, next);
    } catch {
      /* ignore */
    }
    setMode(next);
    paint(next);
  };
  return [mode, cycle];
}

export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand("copy");
    ta.remove();
    return ok;
  }
}
