import type { Settings } from "./api";

export type ColorMode = "light" | "dark";

/** What the built-in theme uses when nothing is picked. */
export const DEFAULT_ACCENT: Record<ColorMode, string> = { light: "#3291ff", dark: "#3291ff" };

export const ACCENT_PRESETS: Record<ColorMode, string[]> = {
  light: ["#3291ff", "#d9480f", "#d6336c", "#7048e8", "#3b5bdb", "#1c7ed6", "#0c8599", "#2f9e44", "#5c6773"],
  dark: ["#3291ff", "#ff922b", "#f783ac", "#9775fa", "#748ffc", "#4dabf7", "#3bc9db", "#69db7c", "#adb5bd"],
};

/** Pale papers and deep inks: far enough from white and black to read as a color. */
export const BG_PRESETS: Record<ColorMode, string[]> = {
  light: ["#f6f3ec", "#f3f4f7", "#eef3f9", "#edf5f3", "#eff5ec", "#f5f0f7", "#f9efee", "#f4f4f2"],
  dark: ["#13110d", "#0c0e13", "#0b111a", "#0a1414", "#0d140e", "#130f19", "#170f10", "#111111"],
};

const HEX = /^#[0-9a-f]{6}$/i;

/** Relative luminance, 0 (black) to 1 (white). The server draws the same lines. */
export function luminance(hex: string): number {
  const ch = (i: number) => {
    const v = parseInt(hex.slice(i, i + 2), 16) / 255;
    return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * ch(1) + 0.7152 * ch(3) + 0.0722 * ch(5);
}

/** Whether a background leaves the mode's text readable. */
export function bgFits(mode: ColorMode, hex: string): boolean {
  if (!HEX.test(hex)) return false;
  return mode === "light" ? luminance(hex) >= 0.6 : luminance(hex) <= 0.12;
}

function modeVars(mode: ColorMode, accent: string, bg: string): string {
  const a = HEX.test(accent) ? accent : DEFAULT_ACCENT[mode];
  const fg = luminance(a) > 0.4 ? "#17130a" : "#ffffff";
  // `initial` brings the theme's own background back.
  return `--accent:${a};--accent-fg:${fg};--vespera-bg-color:${bgFits(mode, bg) ? bg : "initial"};`;
}

type Colors = Pick<Settings, "accent_light" | "accent_dark" | "bg_color_light" | "bg_color_dark">;

/**
 * Show these colors on the page right away. The server writes the saved ones
 * into the page only when it is loaded, so this also carries a save until then.
 */
export function applyThemeColors(s: Colors) {
  const id = "vespera-theme-live";
  let el = document.getElementById(id) as HTMLStyleElement | null;
  if (!el) {
    el = document.createElement("style");
    el.id = id;
    document.head.appendChild(el);
  }
  el.textContent =
    `:root:not(.dark){${modeVars("light", s.accent_light, s.bg_color_light)}}` +
    `:root.dark{${modeVars("dark", s.accent_dark, s.bg_color_dark)}}`;
  window.dispatchEvent(new Event("vespera-theme"));
}
