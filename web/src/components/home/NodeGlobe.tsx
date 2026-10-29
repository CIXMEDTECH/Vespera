import { useEffect, useMemo, useRef, useState } from "react";
import createGlobe from "cobe";
import { X } from "lucide-react";
import type { PublicNode } from "../../lib/api";
import { countryCenter } from "../../lib/geo";
import { countryName } from "../../lib/flags";
import { useI18n } from "../../lib/i18n";
import { nodeStatus, type LiveState } from "../../lib/live";
import { RegionFlag } from "../RegionFlag";
import { cx } from "../ui";

interface Region {
  code: string;
  total: number;
  online: number;
}

/** "#rrggbb" (from a CSS variable) as the 0–1 RGB triple cobe wants. */
function cssColor(name: string, fallback: [number, number, number]): [number, number, number] {
  const v = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  const m = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(v);
  return m ? [parseInt(m[1], 16) / 255, parseInt(m[2], 16) / 255, parseInt(m[3], 16) / 255] : fallback;
}

/** Globe angles that bring a location to the front. */
function facing([lat, lon]: [number, number]): [number, number] {
  return [Math.PI - ((lon * Math.PI) / 180 - Math.PI / 2), (lat * Math.PI) / 180];
}

function useDark(): boolean {
  const [dark, setDark] = useState(() => document.documentElement.classList.contains("dark"));
  useEffect(() => {
    const on = () => setDark(document.documentElement.classList.contains("dark"));
    window.addEventListener("vespera-theme", on);
    return () => window.removeEventListener("vespera-theme", on);
  }, []);
  return dark;
}

/**
 * Nodes on a globe, one marker per country, with a list of the countries next
 * to it. Picking a country filters the node list (`region` / `onRegion`).
 */
export default function NodeGlobe({
  nodes,
  live,
  now,
  rotate,
  region,
  onRegion,
}: {
  nodes: PublicNode[];
  live: LiveState;
  now: number;
  rotate: boolean;
  region: string | null;
  onRegion: (code: string | null) => void;
}) {
  const { t, lang } = useI18n();
  const dark = useDark();
  const canvas = useRef<HTMLCanvasElement>(null);
  const angles = useRef({ phi: 0.6, theta: 0.25 });
  const target = useRef<[number, number] | null>(null);
  const drag = useRef<{ x: number; y: number; phi: number; theta: number } | null>(null);

  const regions = useMemo(() => {
    const by = new Map<string, Region>();
    for (const n of nodes) {
      const code = (n.region ?? "").toUpperCase();
      if (!code) continue;
      const r = by.get(code) ?? { code, total: 0, online: 0 };
      r.total++;
      if (nodeStatus(live, n.uuid, now) === "online") r.online++;
      by.set(code, r);
    }
    return [...by.values()].sort((a, b) => b.total - a.total || a.code.localeCompare(b.code));
  }, [nodes, live, now]);
  const markerKey = regions.map((r) => `${r.code}:${r.total}:${r.online > 0 ? 1 : 0}`).join(",");

  useEffect(() => {
    target.current = region ? (countryCenter(region) ? facing(countryCenter(region)!) : null) : null;
  }, [region]);

  useEffect(() => {
    const el = canvas.current;
    if (!el) return;
    const on = cssColor("--aurora-marker", [0.2, 0.83, 0.6]);
    const off = cssColor("--bad", [0.94, 0.34, 0.36]);
    const markers = markerKey
      ? markerKey.split(",").flatMap((e) => {
          const [code, total, up] = e.split(":");
          const at = countryCenter(code);
          return at ? [{ location: at, size: Math.min(0.1, 0.035 + Math.log2(Number(total)) * 0.015), color: up === "1" ? on : off }] : [];
        })
      : [];
    let width = el.offsetWidth;
    const resize = () => (width = el.offsetWidth);
    window.addEventListener("resize", resize);
    const still = !rotate || window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const globe = createGlobe(el, {
      devicePixelRatio: Math.min(2, window.devicePixelRatio || 1),
      width: width * 2,
      height: width * 2,
      phi: angles.current.phi,
      theta: angles.current.theta,
      // A night-side globe in both modes: it reads well on light and dark glass.
      dark: 1,
      diffuse: 1.2,
      mapSamples: 16000,
      mapBrightness: 6,
      baseColor: dark ? [0.22, 0.25, 0.3] : [0.34, 0.38, 0.45],
      markerColor: on,
      glowColor: dark ? cssColor("--aurora-glow-dark", [0.15, 0.3, 0.3]) : [0.86, 0.9, 0.95],
      markers,
      onRender: (state) => {
        const a = angles.current;
        if (target.current && !drag.current) {
          const [p, th] = target.current;
          // Shortest way around to the target longitude.
          const dp = ((((p - a.phi) % (2 * Math.PI)) + 3 * Math.PI) % (2 * Math.PI)) - Math.PI;
          a.phi += dp * 0.08;
          a.theta += (th - a.theta) * 0.08;
        } else if (!drag.current && !still) {
          a.phi += 0.003;
        }
        state.phi = a.phi;
        state.theta = a.theta;
        state.width = width * 2;
        state.height = width * 2;
      },
    });
    el.style.opacity = "1";
    return () => {
      globe.destroy();
      window.removeEventListener("resize", resize);
    };
  }, [markerKey, dark, rotate]);

  const total = nodes.length;
  const located = regions.reduce((s, r) => s + r.total, 0);
  return (
    <div className="aurora-globe grid gap-3 lg:grid-cols-[minmax(0,1fr)_300px]">
      <div className="aurora-glass relative flex items-center justify-center overflow-hidden rounded-2xl p-3">
        <div className="absolute top-3 left-3 z-10 flex gap-1.5 text-[11px] font-medium">
          <span className="aurora-chip">
            <span className="size-1.5 rounded-full bg-ok" />
            {regions.reduce((s, r) => s + r.online, 0)} {t("Online")}
          </span>
          {located < total && <span className="aurora-chip text-faint">{t("{n} without location", { n: total - located })}</span>}
        </div>
        <canvas
          ref={canvas}
          className="aspect-square w-full max-w-[520px] cursor-grab opacity-0 transition-opacity duration-700 active:cursor-grabbing"
          style={{ touchAction: "pan-y" }}
          onPointerDown={(e) => {
            drag.current = { x: e.clientX, y: e.clientY, phi: angles.current.phi, theta: angles.current.theta };
            target.current = null;
            e.currentTarget.setPointerCapture(e.pointerId);
          }}
          onPointerMove={(e) => {
            const d = drag.current;
            if (!d) return;
            angles.current.phi = d.phi + (e.clientX - d.x) / 150;
            angles.current.theta = Math.max(-1.2, Math.min(1.2, d.theta + (e.clientY - d.y) / 300));
          }}
          onPointerUp={() => (drag.current = null)}
          onPointerCancel={() => (drag.current = null)}
        />
      </div>
      <div className="aurora-glass flex max-h-[560px] min-h-0 flex-col rounded-2xl p-3">
        <div className="mb-2 flex items-center justify-between px-1 text-xs font-medium text-muted">
          <span>
            {t("Regions")} · {regions.length}
          </span>
          {region && (
            <button type="button" onClick={() => onRegion(null)} className="inline-flex items-center gap-0.5 hover:text-fg">
              <X className="size-3" />
              {t("Clear")}
            </button>
          )}
        </div>
        <div className="-mx-1 min-h-0 flex-1 space-y-1 overflow-y-auto px-1">
          {regions.map((r) => (
            <button
              key={r.code}
              type="button"
              onClick={() => onRegion(region === r.code ? null : r.code)}
              className={cx("aurora-region flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs transition-colors", region === r.code && "aurora-region-on")}
            >
              <RegionFlag code={r.code} />
              <span className="min-w-0 flex-1 truncate">{countryName(r.code, lang)}</span>
              <span className="num text-faint">
                <span className={r.online ? "text-ok" : "text-bad"}>{r.online}</span> / {r.total}
              </span>
            </button>
          ))}
          {!regions.length && <p className="px-1 py-6 text-center text-xs text-faint">{t("No node has a known location yet.")}</p>}
        </div>
      </div>
    </div>
  );
}
