import { useEffect, useId, useLayoutEffect, useRef, type RefObject } from "react";

/**
 * Inline trend line.
 *
 * - Monotone cubic curve (smooth, never overshoots the data), drawn in real pixels.
 * - When a new sample arrives, the line glides left over one sample interval instead of jumping.
 * - The vertical scale eases toward its new range with a critically damped spring.
 * - Soft gradient fill, faded left edge, and a head dot marking the latest value.
 * - Honours prefers-reduced-motion and stops animating off-screen.
 * Per-frame work writes straight to the DOM, so React does not re-render every frame.
 */

type Pt = { x: number; y: number };

const PAD_R = 3.5; // room for the head dot
const TOP = 4; // peaks stop short of the top edge
const BOTTOM = 1.5;
const SPRING = 11; // scale spring stiffness (rad/s), critically damped

const reducedQuery = typeof window !== "undefined" ? window.matchMedia("(prefers-reduced-motion: reduce)") : null;

/* ---------- one shared animation loop for every sparkline ---------- */
const tickers = new Set<(now: number) => boolean>();
let raf = 0;
function loop(now: number) {
  tickers.forEach((fn) => {
    if (!fn(now)) tickers.delete(fn);
  });
  raf = tickers.size ? requestAnimationFrame(loop) : 0;
}
function schedule(fn: (now: number) => boolean) {
  tickers.add(fn);
  if (!raf) raf = requestAnimationFrame(loop);
}

/* ---------- geometry ---------- */
/** Fritsch–Carlson tangents: smooth, monotone between samples, no overshoot. */
function tangents(p: Pt[]): number[] {
  const n = p.length;
  const s: number[] = [];
  for (let i = 0; i < n - 1; i++) s.push((p[i + 1].y - p[i].y) / (p[i + 1].x - p[i].x || 1));
  const m = new Array<number>(n);
  m[0] = s[0];
  m[n - 1] = s[n - 2];
  for (let i = 1; i < n - 1; i++) {
    const a = s[i - 1];
    const b = s[i];
    m[i] = a * b <= 0 ? 0 : (Math.sign(a) + Math.sign(b)) * Math.min(Math.abs(a), Math.abs(b), 0.25 * Math.abs(a + b));
  }
  return m;
}

const r2 = (v: number) => Math.round(v * 100) / 100;

function curvePath(p: Pt[], m: number[]): string {
  let d = `M${r2(p[0].x)},${r2(p[0].y)}`;
  for (let i = 0; i < p.length - 1; i++) {
    const h = (p[i + 1].x - p[i].x) / 3;
    d += `C${r2(p[i].x + h)},${r2(p[i].y + m[i] * h)},${r2(p[i + 1].x - h)},${r2(p[i + 1].y - m[i + 1] * h)},${r2(p[i + 1].x)},${r2(p[i + 1].y)}`;
  }
  return d;
}

/** y of the curve at x (Hermite interpolation on the segment containing x). */
function curveY(p: Pt[], m: number[], x: number): number {
  if (x <= p[0].x) return p[0].y;
  for (let i = 0; i < p.length - 1; i++) {
    if (x <= p[i + 1].x) {
      const h = p[i + 1].x - p[i].x || 1;
      const t = (x - p[i].x) / h;
      const t2 = t * t;
      const t3 = t2 * t;
      return (2 * t3 - 3 * t2 + 1) * p[i].y + (t3 - 2 * t2 + t) * h * m[i] + (-2 * t3 + 3 * t2) * p[i + 1].y + (t3 - t2) * h * m[i + 1];
    }
  }
  return p[p.length - 1].y;
}

/* ---------- per-instance state, kept outside React ---------- */
type State = {
  w: number;
  h: number;
  values: number[];
  max: number; // displayed max (spring)
  vel: number;
  target: number;
  offset: number; // px the line is shifted right; decays to 0
  from: number;
  start: number;
  dur: number;
  lastAt: number;
  lastLen: number;
  lastRef: number[] | null;
  last: number;
  visible: boolean;
  running: boolean;
  el: {
    line: RefObject<SVGPathElement | null>;
    fill: RefObject<SVGPathElement | null>;
    dot: RefObject<SVGCircleElement | null>;
    halo: RefObject<SVGCircleElement | null>;
    clip: RefObject<SVGRectElement | null>;
  };
  tick: (now: number) => boolean;
};

function draw(s: State) {
  const { values: v, w, h } = s;
  const line = s.el.line.current;
  if (!w || v.length < 2 || !line) return;
  const plotW = w - PAD_R;
  s.el.clip.current?.setAttribute("width", String(r2(plotW)));
  const step = plotW / (v.length - 1);
  const m = s.max || s.target;
  const y = (val: number) => h - BOTTOM - (Math.min(Math.max(val, 0), m) / m) * (h - TOP - BOTTOM);
  const pts = v.map((val, i) => ({ x: i * step + s.offset, y: y(val) }));
  const tan = tangents(pts);
  const d = curvePath(pts, tan);
  line.setAttribute("d", d);
  s.el.fill.current?.setAttribute("d", `${d}L${r2(pts[pts.length - 1].x)},${h}L${r2(pts[0].x)},${h}Z`);
  const hy = String(r2(curveY(pts, tan, plotW)));
  const hx = String(r2(plotW));
  for (const c of [s.el.dot.current, s.el.halo.current]) {
    c?.setAttribute("cx", hx);
    c?.setAttribute("cy", hy);
  }
}

function advance(s: State, now: number): boolean {
  const dt = Math.min((now - (s.last || now)) / 1000, 0.05);
  s.last = now;
  const snap = !!reducedQuery?.matches || !s.visible;
  let active = false;
  // horizontal glide
  if (s.offset !== 0) {
    if (snap) s.offset = 0;
    else {
      const t = Math.min((now - s.start) / s.dur, 1);
      s.offset = s.from * (1 - t);
      if (t < 1) active = true;
      else s.offset = 0;
    }
  }
  // vertical scale spring
  const diff = s.max - s.target;
  const eps = s.target * 1e-3;
  if (snap || s.max === 0) {
    s.max = s.target;
    s.vel = 0;
  } else if (Math.abs(diff) > eps || Math.abs(s.vel) > eps) {
    s.vel += (-2 * SPRING * s.vel - SPRING * SPRING * diff) * dt;
    s.max += s.vel * dt;
    active = true;
  } else {
    s.max = s.target;
    s.vel = 0;
  }
  draw(s);
  if (!active) {
    s.running = false;
    s.last = 0;
  }
  return active;
}

function kick(s: State) {
  if (s.running) return;
  s.running = true;
  schedule(s.tick);
}

export function Sparkline({
  values,
  color = "var(--accent)",
  height = 28,
  max,
}: {
  values: number[];
  color?: string;
  height?: number;
  max?: number;
}) {
  const uid = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const wrap = useRef<HTMLDivElement>(null);
  const line = useRef<SVGPathElement>(null);
  const fill = useRef<SVGPathElement>(null);
  const dot = useRef<SVGCircleElement>(null);
  const halo = useRef<SVGCircleElement>(null);
  const clip = useRef<SVGRectElement>(null);

  const ref = useRef<State | null>(null);
  if (!ref.current) {
    const s: State = {
      w: 0,
      h: height,
      values,
      max: 0,
      vel: 0,
      target: 1,
      offset: 0,
      from: 0,
      start: 0,
      dur: 1000,
      lastAt: 0,
      lastLen: values.length,
      lastRef: null,
      last: 0,
      visible: true,
      running: false,
      el: { line, fill, dot, halo, clip },
      tick: (now) => advance(s, now),
    };
    ref.current = s;
  }
  const st = ref.current;

  // Headroom above the peak so a flat line doesn't hug the top.
  const targetMax = Math.max(max ?? Math.max(...values, 0) * 1.15, 1e-9);

  // New samples: start the glide and ease the scale.
  useLayoutEffect(() => {
    const now = performance.now();
    const changed = values !== st.lastRef;
    // A full buffer that got a new sample: everything moved one step left.
    if (changed && st.lastRef && values.length === st.lastLen && values.length >= 2 && st.w > 0) {
      const step = (st.w - PAD_R) / (values.length - 1);
      const interval = st.lastAt ? now - st.lastAt : 1000;
      st.from = Math.min(st.offset + step, step * 2); // don't pile up after a stall
      st.offset = st.from;
      st.start = now;
      st.dur = Math.min(Math.max(interval, 300), 1600);
    }
    if (changed) st.lastAt = now;
    st.values = values;
    st.lastRef = values;
    st.lastLen = values.length;
    st.target = targetMax;
    st.h = height;
    draw(st);
    kick(st);
  }, [st, values, targetMax, height]);

  // Width and visibility.
  useEffect(() => {
    const el = wrap.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => {
      st.w = e.contentRect.width;
      draw(st);
    });
    ro.observe(el);
    const io = new IntersectionObserver(([e]) => {
      st.visible = e.isIntersecting;
      if (st.visible) {
        draw(st);
        kick(st);
      }
    });
    io.observe(el);
    return () => {
      ro.disconnect();
      io.disconnect();
      tickers.delete(st.tick);
      st.running = false;
    };
  }, [st]);

  return (
    <div ref={wrap} className="w-full" style={{ height }}>
      {values.length >= 2 && (
        <svg width="100%" height={height} className="block overflow-hidden" aria-hidden>
          <defs>
            <linearGradient id={`sf-${uid}`} x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" style={{ stopColor: color, stopOpacity: 0.22 }} />
              <stop offset="100%" style={{ stopColor: color, stopOpacity: 0 }} />
            </linearGradient>
            <linearGradient id={`sm-${uid}`} x1="0" y1="0" x2="1" y2="0">
              <stop offset="0%" stopColor="#fff" stopOpacity={0} />
              <stop offset="12%" stopColor="#fff" stopOpacity={1} />
              <stop offset="100%" stopColor="#fff" stopOpacity={1} />
            </linearGradient>
            <mask id={`mk-${uid}`} maskUnits="userSpaceOnUse" x="0" y="0" width="100%" height={height}>
              <rect x="0" y="0" width="100%" height={height} fill={`url(#sm-${uid})`} />
            </mask>
            <clipPath id={`cp-${uid}`}>
              <rect ref={clip} x="0" y="0" width="100%" height={height} />
            </clipPath>
          </defs>
          <g mask={`url(#mk-${uid})`} clipPath={`url(#cp-${uid})`}>
            <path ref={fill} fill={`url(#sf-${uid})`} stroke="none" />
            <path ref={line} fill="none" style={{ stroke: color }} strokeWidth={1.5} strokeLinecap="round" strokeLinejoin="round" />
          </g>
          <circle ref={halo} r={3.5} style={{ fill: color }} opacity={0.18} />
          <circle ref={dot} r={1.75} style={{ fill: color }} />
        </svg>
      )}
    </div>
  );
}
