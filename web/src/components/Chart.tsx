import { useEffect, useRef } from "react";
import uPlot, { type AlignedData, type Options } from "uplot";
import "uplot/dist/uPlot.min.css";

/** Colors for latency tasks, in task order. */
export const PALETTE = ["#f0a92e", "#5b8def", "#34c486", "#e5636b", "#a77bf3", "#2fb9c9", "#d9739e", "#8fb339"];

export interface SeriesDef {
  label: string;
  color: string;
  values: (number | null)[];
  fill?: boolean;
  dash?: boolean;
  /** Empty stretches up to this many seconds are drawn over instead of shown as gaps. */
  gapSecs?: number;
}

/** Keeps only the gaps of a series that last longer than `secs`. */
function wideGaps(secs: number): uPlot.Series.GapsRefiner {
  // Gaps come in canvas pixels of the whole chart.
  const at = (u: uPlot, px: number) => u.posToVal((px - u.bbox.left) / uPlot.pxRatio, "x");
  return (u, _series, _i0, _i1, gaps) => gaps.filter(([from, to]) => at(u, to) - at(u, from) > secs);
}

function cssVar(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
}

function resolveColor(c: string): string {
  const m = c.match(/^var\((--[\w-]+)\)$/);
  return m ? cssVar(m[1]) : c;
}

function withAlpha(color: string, alpha: number): string {
  if (color.startsWith("#") && color.length === 7) {
    const a = Math.round(alpha * 255)
      .toString(16)
      .padStart(2, "0");
    return color + a;
  }
  return color;
}

/** Newest value of a series, for the legend while the cursor is off the chart. */
function latest(u: uPlot, sidx: number): number | null {
  const values = u.data[sidx] as (number | null | undefined)[];
  for (let i = values.length - 1; i >= 0; i--) {
    const v = values[i];
    if (v != null) return v;
  }
  return null;
}

function timeFmt(span: number) {
  const p = (n: number) => String(n).padStart(2, "0");
  return (_u: uPlot, splits: number[]) =>
    splits.map((v) => {
      const d = new Date(v * 1000);
      if (span > 3 * 86400) return `${p(d.getMonth() + 1)}-${p(d.getDate())}`;
      if (span > 86400) return `${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:00`;
      return `${p(d.getHours())}:${p(d.getMinutes())}`;
    });
}

/** Time-series line chart (uPlot). `format` renders y values for axis and legend. */
export function TimeChart({
  ts,
  series,
  format,
  height = 180,
  yMax,
  yMin = 0,
  connectGaps = false,
  smooth = false,
}: {
  ts: number[];
  series: SeriesDef[];
  format: (v: number) => string;
  height?: number;
  yMax?: number;
  yMin?: number;
  /** Draw lines across every gap. */
  connectGaps?: boolean;
  /** Draw curves instead of straight segments. */
  smooth?: boolean;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const plot = useRef<uPlot | null>(null);
  const fmtRef = useRef(format);
  fmtRef.current = format;
  const shape = series.map((s) => `${s.label}|${s.color}|${s.fill}|${s.dash}|${s.gapSecs}`).join(",") + `|${yMax}|${height}|${connectGaps}|${smooth}`;

  // (Re)create the plot when the series shape changes or theme flips.
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const build = () => {
      plot.current?.destroy();
      const grid = cssVar("--chart-grid");
      const axis = cssVar("--chart-axis");
      const span = ts.length > 1 ? ts[ts.length - 1] - ts[0] : 3600;
      const opts: Options = {
        width: el.clientWidth || 300,
        height,
        padding: [8, 8, 0, 0],
        cursor: { points: { size: 6 }, drag: { x: false, y: false } },
        legend: { show: true, live: true },
        scales: {
          x: { time: true },
          y: { range: (_u, _min, max) => [yMin, yMax ?? (max > 0 ? max * 1.1 : 1)] },
        },
        axes: [
          { stroke: axis, grid: { stroke: grid, width: 1 }, ticks: { show: false }, values: timeFmt(span), size: 28, font: "11px system-ui" },
          {
            stroke: axis,
            grid: { stroke: grid, width: 1 },
            ticks: { show: false },
            values: (_u, splits) => splits.map((v) => fmtRef.current(v)),
            size: 64,
            font: "11px system-ui",
          },
        ],
        series: [
          {
            value: (u, v, sidx, idx) => {
              const shown = idx == null ? latest(u, sidx) : v;
              return shown == null ? "–" : new Date(shown * 1000).toLocaleString();
            },
          },
          ...series.map((s) => {
            const color = resolveColor(s.color);
            return {
              label: s.label,
              stroke: color,
              width: 1.5,
              dash: s.dash ? [4, 3] : undefined,
              fill: s.fill ? withAlpha(color, 0.12) : undefined,
              points: { show: false },
              spanGaps: connectGaps,
              // Left out, not undefined: an undefined key replaces uPlot's default.
              ...(!connectGaps && s.gapSecs ? { gaps: wideGaps(s.gapSecs) } : {}),
              ...(smooth ? { paths: uPlot.paths.spline?.() } : {}),
              // Off the chart: the current value. Over a gap: nothing, that moment has no data.
              value: (u: uPlot, v: number | null, sidx: number, idx: number | null) => {
                const shown = idx == null ? latest(u, sidx) : v;
                return shown == null ? "–" : fmtRef.current(shown);
              },
            };
          }),
        ],
      };
      plot.current = new uPlot(opts, [ts, ...series.map((s) => s.values)] as AlignedData, el);
    };
    build();
    const ro = new ResizeObserver(() => plot.current?.setSize({ width: el.clientWidth, height }));
    ro.observe(el);
    window.addEventListener("vespera-theme", build);
    return () => {
      ro.disconnect();
      window.removeEventListener("vespera-theme", build);
      plot.current?.destroy();
      plot.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shape]);

  // Cheap data updates.
  useEffect(() => {
    plot.current?.setData([ts, ...series.map((s) => s.values)] as AlignedData);
  }, [ts, series]);

  return <div ref={ref} className="w-full" />;
}

/** Tiny inline SVG sparkline. */
export function Sparkline({ values, color = "var(--accent)", height = 28, max }: { values: number[]; color?: string; height?: number; max?: number }) {
  if (values.length < 2) return <div style={{ height }} />;
  const w = 100;
  const m = max ?? Math.max(...values, 1e-9);
  // Peaks stop short of the top edge, so the line stays clear of whatever sits above it.
  const top = 3;
  const pts = values.map((v, i) => `${(i / (values.length - 1)) * w},${height - (Math.min(v, m) / m) * (height - top - 1) - 1}`);
  return (
    <svg viewBox={`0 0 ${w} ${height}`} preserveAspectRatio="none" className="w-full" style={{ height }}>
      <polyline points={`0,${height} ${pts.join(" ")} ${w},${height}`} fill={color} opacity={0.12} stroke="none" />
      <polyline points={pts.join(" ")} fill="none" stroke={color} strokeWidth={1.25} vectorEffect="non-scaling-stroke" />
    </svg>
  );
}
