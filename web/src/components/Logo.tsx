import { useEffect, useId } from "react";
import { useSite } from "../lib/hooks";
import { cx } from "./ui";

type Rgb = [number, number, number];

function parseColor(raw: string): Rgb {
  const s = raw.trim();
  if (/^#[0-9a-f]{6}$/i.test(s)) {
    return [parseInt(s.slice(1, 3), 16), parseInt(s.slice(3, 5), 16), parseInt(s.slice(5, 7), 16)];
  }
  const m = s.match(/rgba?\((\d+)[,\s]+(\d+)[,\s]+(\d+)/i);
  if (m) return [Number(m[1]), Number(m[2]), Number(m[3])];
  return [50, 145, 255];
}

function mixRgb(a: Rgb, b: Rgb, weightA: number): string {
  const w = Math.max(0, Math.min(1, weightA));
  const ch = (i: number) => Math.round(a[i] * w + b[i] * (1 - w));
  return `rgb(${ch(0)},${ch(1)},${ch(2)})`;
}

function mixRgba(a: Rgb, b: Rgb, weightA: number, alpha: number): string {
  const w = Math.max(0, Math.min(1, weightA));
  const ch = (i: number) => Math.round(a[i] * w + b[i] * (1 - w));
  return `rgba(${ch(0)},${ch(1)},${ch(2)},${alpha})`;
}

function buildFaviconSvg(accent: Rgb, dark: boolean): string {
  const white: Rgb = [255, 255, 255];
  const bgTop = dark ? mixRgb(accent, [26, 33, 50], 0.24) : mixRgb(accent, white, 0.52);
  const bgMid = dark ? mixRgb(accent, [14, 19, 30], 0.13) : mixRgb(accent, [7, 18, 38], 0.94);
  const bgBot = dark ? mixRgb(accent, [6, 8, 13], 0.07) : mixRgb(accent, [7, 18, 38], 0.68);
  const rim = dark ? mixRgba(accent, white, 0.52, 0.45) : "rgba(255,255,255,0.5)";
  const dome = dark ? mixRgba(accent, white, 0.18, 0.16) : "rgba(255,255,255,0.3)";
  const hz = dark ? mixRgb(accent, white, 0.82) : "rgba(255,255,255,0.65)";
  const hzGlow = dark ? mixRgb(accent, white, 1) : mixRgb(accent, white, 0.3);
  const wlTop = dark ? mixRgb(accent, white, 0.56) : "rgba(255,255,255,0.95)";
  const wlBot = dark ? mixRgb(accent, [21, 32, 54], 0.78) : mixRgba(accent, white, 0.22, 0.76);
  const wrTop = dark ? mixRgb(accent, white, 0.28) : "#ffffff";
  const wrBot = dark ? mixRgb(accent, [34, 50, 80], 0.68) : mixRgba(accent, white, 0.08, 0.92);
  const edge = dark ? mixRgba(accent, white, 0.65, 0.55) : "rgba(255,255,255,0.75)";
  const star = dark ? mixRgb(accent, white, 0.18) : "#ffffff";
  const starGlow = dark ? mixRgb(accent, white, 1) : "rgba(255,255,255,0.65)";

  return (
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">` +
    `<defs>` +
    `<linearGradient id="bg" x1=".15" y1="0" x2=".85" y2="1">` +
    `<stop offset="0" stop-color="${bgTop}"/><stop offset=".48" stop-color="${bgMid}"/><stop offset="1" stop-color="${bgBot}"/>` +
    `</linearGradient>` +
    `<linearGradient id="dm" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${dome}"/><stop offset="1" stop-color="white" stop-opacity="0"/></linearGradient>` +
    `<radialGradient id="hg" cx=".5" cy=".5" r=".5"><stop offset="0" stop-color="${hzGlow}" stop-opacity=".42"/><stop offset="1" stop-color="${hzGlow}" stop-opacity="0"/></radialGradient>` +
    `<radialGradient id="sg" cx=".5" cy=".5" r=".5"><stop offset="0" stop-color="${starGlow}" stop-opacity=".68"/><stop offset=".55" stop-color="${starGlow}" stop-opacity=".18"/><stop offset="1" stop-color="${starGlow}" stop-opacity="0"/></radialGradient>` +
    `<linearGradient id="wl" x1=".2" y1="0" x2=".8" y2="1"><stop offset="0" stop-color="${wlTop}"/><stop offset="1" stop-color="${wlBot}"/></linearGradient>` +
    `<linearGradient id="wr" x1=".8" y1="0" x2=".2" y2="1"><stop offset="0" stop-color="${wrTop}"/><stop offset="1" stop-color="${wrBot}"/></linearGradient>` +
    `</defs>` +
    `<rect x="2" y="2" width="60" height="60" rx="16" fill="url(#bg)"/>` +
    `<path d="M2 18C2 9.16 9.16 2 18 2h28c8.84 0 16 7.16 16 16v7Q32 34 2 25Z" fill="url(#dm)"/>` +
    `<ellipse cx="32" cy="48.5" rx="22" ry="7" fill="url(#hg)"/>` +
    `<path d="M10.5 47.5Q32 40 53.5 47.5" fill="none" stroke="${hz}" stroke-width="1.8" stroke-linecap="round" opacity=".78"/>` +
    `<path d="M14.5 18.5h6.1q1.8 0 2.6 1.7l10.6 24.4q.6 1.4-.7 2.5-1.1.9-2.3.1-1.3-.8-2.1-2.4L13.6 21.2q-1-2.7.9-2.7Z" fill="url(#wl)" stroke="${edge}" stroke-width=".6"/>` +
    `<path d="M49.5 18.5h-6.1q-1.8 0-2.6 1.7L30.2 44.6q-.6 1.4.7 2.5 1.1.9 2.3.1 1.3-.8 2.1-2.4l15.1-23.6q1-2.7-.9-2.7Z" fill="url(#wr)" stroke="${edge}" stroke-width=".6"/>` +
    `<circle cx="32" cy="16.5" r="12" fill="url(#sg)"/>` +
    `<path d="M32 7.5c.7 6 2.5 8.3 8.5 9-6 .7-7.8 3-8.5 9-.7-6-2.5-8.3-8.5-9 6-.7 7.8-3 8.5-9Z" fill="${star}"/>` +
    `<rect x="2.6" y="2.6" width="58.8" height="58.8" rx="15.4" fill="none" stroke="${rim}" stroke-width="1.2"/>` +
    `</svg>`
  );
}

let customLogoActive = false;

function syncFavicon() {
  if (customLogoActive || typeof document === "undefined") return;
  const link = document.querySelector<HTMLLinkElement>('link[rel~="icon"]');
  if (!link) return;
  const root = document.documentElement;
  const accent = parseColor(getComputedStyle(root).getPropertyValue("--accent"));
  const dark = root.classList.contains("dark");
  link.href = `data:image/svg+xml,${encodeURIComponent(buildFaviconSvg(accent, dark))}`;
}

let listening = false;
function ensureFaviconListener() {
  if (listening || typeof window === "undefined") return;
  listening = true;
  window.addEventListener("vespera-theme", syncFavicon);
}

/**
 * Dynamic Vespera brand mark ("evening star above folded glass V wings and twilight horizon").
 * Automatically adapts to `--accent` and light/dark mode unless a custom site logo is uploaded.
 */
export function Logo({ className }: { className?: string }) {
  const site = useSite();
  const uid = useId().replace(/:/g, "");
  const v = site.data?.logo_version ?? 0;

  useEffect(() => {
    customLogoActive = v > 0;
    ensureFaviconListener();
    if (v > 0) {
      const link = document.querySelector<HTMLLinkElement>('link[rel~="icon"]');
      if (link) link.href = `/favicon.svg?v=${v}`;
    } else {
      syncFavicon();
    }
  }, [v]);

  if (v > 0) return <img src={`/logo?v=${v}`} alt="" className={cx("size-8 rounded-lg object-contain", className)} />;

  const bg = `vl-bg-${uid}`;
  const dm = `vl-dm-${uid}`;
  const hg = `vl-hg-${uid}`;
  const sg = `vl-sg-${uid}`;
  const wl = `vl-wl-${uid}`;
  const wr = `vl-wr-${uid}`;

  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      viewBox="0 0 64 64"
      aria-hidden="true"
      className={cx("vespera-logo size-8 shrink-0", className)}
    >
      <defs>
        <linearGradient id={bg} x1=".15" y1="0" x2=".85" y2="1">
          <stop offset="0" stopColor="var(--logo-bg-top)" />
          <stop offset=".48" stopColor="var(--logo-bg-mid)" />
          <stop offset="1" stopColor="var(--logo-bg-bot)" />
        </linearGradient>
        <linearGradient id={dm} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="var(--logo-dome)" />
          <stop offset="1" stopColor="#ffffff" stopOpacity="0" />
        </linearGradient>
        <radialGradient id={hg} cx=".5" cy=".5" r=".5">
          <stop offset="0" stopColor="var(--logo-horizon-glow)" stopOpacity=".42" />
          <stop offset="1" stopColor="var(--logo-horizon-glow)" stopOpacity="0" />
        </radialGradient>
        <radialGradient id={sg} cx=".5" cy=".5" r=".5">
          <stop offset="0" stopColor="var(--logo-star-glow)" stopOpacity=".68" />
          <stop offset=".55" stopColor="var(--logo-star-glow)" stopOpacity=".18" />
          <stop offset="1" stopColor="var(--logo-star-glow)" stopOpacity="0" />
        </radialGradient>
        <linearGradient id={wl} x1=".2" y1="0" x2=".8" y2="1">
          <stop offset="0" stopColor="var(--logo-wing-l-top)" />
          <stop offset="1" stopColor="var(--logo-wing-l-bot)" />
        </linearGradient>
        <linearGradient id={wr} x1=".8" y1="0" x2=".2" y2="1">
          <stop offset="0" stopColor="var(--logo-wing-r-top)" />
          <stop offset="1" stopColor="var(--logo-wing-r-bot)" />
        </linearGradient>
      </defs>
      <rect x="2" y="2" width="60" height="60" rx="16" fill={`url(#${bg})`} />
      <path d="M2 18C2 9.16 9.16 2 18 2h28c8.84 0 16 7.16 16 16v7Q32 34 2 25Z" fill={`url(#${dm})`} />
      <ellipse cx="32" cy="48.5" rx="22" ry="7" fill={`url(#${hg})`} />
      <path d="M10.5 47.5Q32 40 53.5 47.5" fill="none" stroke="var(--logo-horizon)" strokeWidth="1.8" strokeLinecap="round" opacity=".8" />
      <g className="vespera-logo-glyph">
        <path
          d="M14.5 18.5h6.1q1.8 0 2.6 1.7l10.6 24.4q.6 1.4-.7 2.5-1.1.9-2.3.1-1.3-.8-2.1-2.4L13.6 21.2q-1-2.7.9-2.7Z"
          fill={`url(#${wl})`}
          stroke="var(--logo-wing-edge)"
          strokeWidth=".6"
        />
        <path
          d="M49.5 18.5h-6.1q-1.8 0-2.6 1.7L30.2 44.6q-.6 1.4.7 2.5 1.1.9 2.3.1 1.3-.8 2.1-2.4l15.1-23.6q1-2.7-.9-2.7Z"
          fill={`url(#${wr})`}
          stroke="var(--logo-wing-edge)"
          strokeWidth=".6"
        />
        <circle cx="32" cy="16.5" r="12" fill={`url(#${sg})`} />
        <path d="M32 7.5c.7 6 2.5 8.3 8.5 9-6 .7-7.8 3-8.5 9-.7-6-2.5-8.3-8.5-9 6-.7 7.8-3 8.5-9Z" fill="var(--logo-star)" />
      </g>
      <rect x="2.6" y="2.6" width="58.8" height="58.8" rx="15.4" fill="none" stroke="var(--logo-rim)" strokeWidth="1.2" />
    </svg>
  );
}
