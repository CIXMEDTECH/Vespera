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

/** `V0.1.0-BETA.8 · BUILD 3F2A1C9`; builds outside a release have no build id. */
export function buildLabel(s: Pick<SystemInfo, "version" | "git_sha">): string {
  const build = s.git_sha && s.git_sha !== "unknown" ? ` · BUILD ${s.git_sha}` : "";
  return `V${s.version}${build}`.toUpperCase();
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
    const id = window.setInterval(() => setNow(Date.now() / 1000), ms);
    return () => window.clearInterval(id);
  }, [ms]);
  return now;
}

export type Theme = "light" | "dark";

export function useTheme(): [Theme, () => void] {
  const [theme, setTheme] = useState<Theme>(() => (document.documentElement.classList.contains("dark") ? "dark" : "light"));
  const toggle = () => {
    const next = theme === "dark" ? "light" : "dark";
    document.documentElement.classList.toggle("dark", next === "dark");
    try {
      localStorage.setItem("vespera-theme", next);
    } catch {
      /* ignore */
    }
    setTheme(next);
    window.dispatchEvent(new Event("vespera-theme"));
  };
  return [theme, toggle];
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
