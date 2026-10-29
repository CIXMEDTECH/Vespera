import { useEffect, type ReactNode } from "react";
import { useSite } from "../lib/hooks";
import { useSkin } from "../lib/skin";

/** Applies the active skin and draws the page background; rendered once by every public page. */
export function SkinLayer() {
  const { skin } = useSkin();
  return (
    <SiteBackground
      fallback={
        skin === "aurora" ? (
          <div aria-hidden className="aurora-bg">
            <i />
            <i />
            <i />
          </div>
        ) : null
      }
    />
  );
}

/**
 * The background image of the global theme settings, behind a public page.
 * Without one, renders `fallback` (a skin's own backdrop), if any.
 */
export function SiteBackground({ fallback }: { fallback?: ReactNode }) {
  const site = useSite();
  const has = Boolean(site.data?.bg_light || site.data?.bg_dark);
  useEffect(() => {
    if (!has) return;
    document.documentElement.classList.add("has-site-bg");
    return () => document.documentElement.classList.remove("has-site-bg");
  }, [has]);
  if (!has) return fallback ?? null;
  return (
    <div aria-hidden className="site-bg">
      <div className="site-bg-image" />
      <div className="site-bg-dim" />
    </div>
  );
}
