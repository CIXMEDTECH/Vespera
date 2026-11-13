/**
 * The viewer's own accent color, picked from the menu in the top bar. It is kept in
 * this browser and wins over the site's accent; "default" gives the site's back.
 */

/** Name (the i18n key) and color, in the order of the menu. */
export const ACCENTS: [string, string][] = [
  ["Gray", "#8d8d8d"],
  ["Gold", "#978365"],
  ["Bronze", "#a18072"],
  ["Brown", "#ad7f58"],
  ["Yellow", "#f5d90a"],
  ["Amber", "#ffc53d"],
  ["Orange", "#f76b15"],
  ["Tomato", "#e54d2e"],
  ["Red", "#e5484d"],
  ["Ruby", "#e54666"],
  ["Crimson", "#e93d82"],
  ["Pink", "#d6409f"],
  ["Plum", "#ab4aba"],
  ["Purple", "#8e4ec6"],
  ["Violet", "#6e56cf"],
  ["Iris", "#5b5bd6"],
  ["Indigo", "#3e63dd"],
  ["Blue", "#0090ff"],
  ["Cyan", "#00a2c7"],
  ["Teal", "#12a594"],
  ["Jade", "#29a383"],
  ["Green", "#30a46c"],
  ["Grass", "#46a758"],
  ["Lime", "#99d52a"],
  ["Mint", "#4ccfb5"],
  ["Sky", "#3fc5f0"],
];

const KEY = "vespera-accent";
const HEX = /^#[0-9a-f]{6}$/;

/** The picked color, or `null` for the site's own. */
export function savedAccent(): string | null {
  try {
    const v = localStorage.getItem(KEY);
    return v && HEX.test(v) ? v : null;
  } catch {
    return null;
  }
}

/** Text on the accent: dark on bright colors, white on the rest. The boot script in index.html draws the same line. */
function onAccent(hex: string): string {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
  return (r * 299 + g * 587 + b * 114) / 1000 > 160 ? "#17130a" : "#ffffff";
}

/** Put a color on the page, or take the viewer's choice off again. */
export function paintAccent(hex: string | null) {
  const style = document.documentElement.style;
  if (hex) {
    style.setProperty("--accent", hex);
    style.setProperty("--accent-fg", onAccent(hex));
  } else {
    style.removeProperty("--accent");
    style.removeProperty("--accent-fg");
  }
}

export function setAccent(hex: string | null) {
  try {
    if (hex) localStorage.setItem(KEY, hex);
    else localStorage.removeItem(KEY);
  } catch {
    /* ignore */
  }
  paintAccent(hex);
  // Charts and the like read the color when they draw.
  window.dispatchEvent(new Event("vespera-theme"));
}
