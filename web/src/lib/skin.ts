import { useEffect } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "./api";
import { useSite } from "./hooks";

/** Skins of the built-in UI besides the default look; they restyle the public pages only. */
export const SKINS = ["ios6", "aurora"] as const;
export type Skin = (typeof SKINS)[number];

export type ThemeConfig = Record<string, unknown>;

/** The active theme's options, with defaults filled in (`/api/public/theme`). */
export function useThemeConfig() {
  return useQuery({
    queryKey: ["public-theme"],
    queryFn: () => api.get<{ short: string; config: ThemeConfig }>("/api/public/theme"),
    staleTime: 60_000,
  });
}

function initialSkin(): Skin | null {
  const v = document.querySelector<HTMLMetaElement>('meta[name="vespera-skin"]')?.content;
  return SKINS.includes(v as Skin) ? (v as Skin) : null;
}

/** CSS variables and data attributes a skin's options set on `<html>`. */
function skinAttrs(skin: Skin, c: ThemeConfig): { data: Record<string, string>; vars: Record<string, string> } {
  const on = (k: string, d = true) => ((c[k] ?? d) ? "on" : "off");
  const num = (k: string, d: number, min: number, max: number) => {
    const n = Number(c[k]);
    return Math.min(max, Math.max(min, Number.isFinite(n) ? n : d));
  };
  if (skin === "ios6") {
    const color = String(c.navbar_color ?? "");
    return {
      data: { iosNavbar: String(c.navbar ?? "blue"), iosBg: String(c.background ?? "stripes"), iosGloss: on("gloss"), iosEmboss: on("emboss") },
      vars: /^#[0-9a-f]{6}$/i.test(color) ? { "--ios-navbar": color } : {},
    };
  }
  return {
    data: { auroraPreset: String(c.preset ?? "emerald"), auroraAnimated: on("animated_bg"), auroraOverview: on("overview") },
    vars: {
      "--aurora-blur": `${num("blur", 14, 0, 40)}px`,
      "--aurora-alpha": String(num("card_opacity", 74, 40, 95) / 100),
    },
  };
}

/** The built-in skin of the public pages, if one is active, and its options. */
export function useActiveSkin(): { skin: Skin | null; config: ThemeConfig } {
  const site = useSite();
  const cfg = useThemeConfig();
  const theme = site.data?.theme;
  const skin = theme === undefined ? initialSkin() : SKINS.includes(theme as Skin) ? (theme as Skin) : null;
  return { skin, config: (cfg.data?.short === skin ? cfg.data?.config : undefined) ?? {} };
}

/**
 * Applies the active skin to `<html>` while mounted (once per public page), so
 * admin pages reached by in-app navigation keep the default look.
 */
export function useSkin(): { skin: Skin | null; config: ThemeConfig } {
  const theme = useSite().data?.theme;
  const { skin, config } = useActiveSkin();
  const key = JSON.stringify(config);
  useEffect(() => {
    if (!skin) return;
    const root = document.documentElement;
    const { data, vars } = skinAttrs(skin, JSON.parse(key) as ThemeConfig);
    root.dataset.skin = skin;
    Object.assign(root.dataset, data);
    for (const [k, v] of Object.entries(vars)) root.style.setProperty(k, v);
    return () => {
      delete root.dataset.skin;
      for (const k of Object.keys(data)) delete root.dataset[k];
      for (const k of Object.keys(vars)) root.style.removeProperty(k);
    };
  }, [skin, key]);
  // The boot script may have set a skin that is no longer active.
  useEffect(() => {
    if (theme !== undefined && !skin) delete document.documentElement.dataset.skin;
  }, [theme, skin]);
  return { skin, config };
}
