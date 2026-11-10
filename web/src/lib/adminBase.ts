/**
 * Where the admin UI lives. The server names it only on pages under that path
 * (and to signed-in admins through `/api/auth/me`), so on public pages it is unknown.
 */
const meta = document.querySelector('meta[name="vespera-admin-base"]')?.getAttribute("content") || null;

/** `/admin` unless it was moved; `null` on pages outside of it. The dev server has no meta. */
export const ADMIN_BASE: string | null = meta ?? (import.meta.env.DEV ? "/admin" : null);

/** A path inside the admin UI: `adminPath("nodes")` is `/admin/nodes`. */
export function adminPath(rel = ""): string {
  const base = ADMIN_BASE ?? "/admin";
  return rel ? `${base}/${rel.replace(/^\/+/, "")}` : base;
}
