import { useEffect, useId, useLayoutEffect, useRef, type RefObject } from "react";

/**
 * Inline trend line.
 *
 * - Monotone cubic curve (smooth, never overshoots the data), drawn in real pixels.
 * - Scrolls continuously: a playhead trails the newest sample and moves at the measured
 *   sample rate. A late or early sample only changes its speed a little, so the line
 *   never stops and restarts.
 * - Point spacing comes from `capacity`, so a buffer that is still filling grows in from
 *   the right instead of squeezing the whole line on every sample.
 * - The vertical scale eases toward its new range with a critically damped spring.
 * - Honours prefers-reduced-motion and stops animating off-screen.
 * Per-frame work writes straight to the DOM, so React does not re-render every frame.
 */

type Pt = { x: number; y: number };

const PAD_R = 3.5; // room for the head dot
const TOP = 4; // peaks stop short of the top edge
const BOTTOM = 1.5;
const SPRING = 11; // scale spring stiffness (rad/s), critically damped
/** Samples the playhead trails the newest one by; leaves room for a late sample. */
const LAG = 1.5;
/** How strongly the playhead is pulled back to where it should be (1/s). */
const GAIN = 3;
/** Time constant (s) of the speed filter; speed changes are spread over about this long. */
const EASE = 0.18;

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
  cap: number;
  values: number[];
  lastRef: number[] | null;
  seq: number; // samples seen so far; the newest one has index seq - 1
  pos: number; // sample index drawn at the right edge (fractional)
  vel: number; // playhead speed, samples per second
  iv: number; // estimated seconds between samples
  lastAt: number; // arrival of the newest sample (ms)
  max: number; // displayed max (spring)
  mvel: number;
  target: number;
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
  const v = s.values;
  const n = v.length;
  const line = s.el.line.current;
  if (!s.w || n < 2 || !line) return;
  const plotW = s.w - PAD_R;
  s.el.clip.current?.setAttribute("width", String(r2(plotW)));
  const step = plotW / Math.max(s.cap - 1 - LAG, 1);
  const m = s.max || s.target;
  const span = s.h - TOP - BOTTOM;
  const first = s.seq - n;
  const pts: Pt[] = [];
  for (let i = 0; i < n; i++) {
    const val = Math.min(Math.max(v[i], 0), m);
    pts.push({ x: plotW - (s.pos - first - i) * step, y: s.h - BOTTOM - (val / m) * span });
  }
  const tan = tangents(pts);
  const d = curvePath(pts, tan);
  line.setAttribute("d", d);
  s.el.fill.current?.setAttribute("d", `${d}L${r2(pts[n - 1].x)},${s.h}L${r2(pts[0].x)},${s.h}Z`);
  const hx = String(r2(plotW));
  const hy = String(r2(curveY(pts, tan, plotW)));
  for (const c of [s.el.dot.current, s.el.halo.current]) {
    c?.setAttribute("cx", hx);
    c?.setAttribute("cy", hy);
  }
}

/**
 * Where the playhead should be now, and how fast that point moves (samples/s).
 * It ramps one sample per interval after each arrival, then waits if the next one is late,
 * so on-time samples give a perfectly even scroll.
 */
function goal(s: State, now: number): [number, number] {
  const t = (now - s.lastAt) / 1000 / s.iv;
  const base = s.seq - 1 - LAG;
  return t < 1 ? [base + Math.max(t, 0), 1 / s.iv] : [base + 1, 0];
}

function advance(s: State, now: number): boolean {
  const dt = Math.min((now - (s.last || now)) / 1000, 0.05);
  s.last = now;
  const reduced = !!reducedQuery?.matches;
  let active = false;
  // horizontal scroll
  if (reduced) {
    s.pos = s.seq - 1; // newest sample at the edge, no scrolling
    s.vel = 0;
  } else {
    const [g, ff] = goal(s, now);
    const err = g - s.pos;
    if (!s.visible || Math.abs(err) > 4) {
      // Off-screen, or far behind after a stall: jump to where it should be.
      s.pos = g;
      s.vel = ff;
    } else {
      const want = Math.max(ff + GAIN * err, 0);
      s.vel += (want - s.vel) * (1 - Math.exp(-dt / EASE));
      s.pos = Math.min(s.pos + s.vel * dt, s.seq - 1);
    }
    active = s.visible && (ff > 0 || Math.abs(g - s.pos) > 1e-3 || s.vel > 1e-3);
  }
  // vertical scale spring
  const diff = s.max - s.target;
  const eps = s.target * 1e-3;
  if (reduced || !s.visible || s.max === 0) {
    s.max = s.target;
    s.mvel = 0;
  } else if (Math.abs(diff) > eps || Math.abs(s.mvel) > eps) {
    s.mvel += (-2 * SPRING * s.mvel - SPRING * SPRING * diff) * dt;
    s.max += s.mvel * dt;
    active = true;
  } else {
    s.max = s.target;
    s.mvel = 0;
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
  mark,
  capacity = 60,
}: {
  values: number[];
  color?: string;
  height?: number;
  max?: number;
  /** Where to draw a dashed reference line, as a share of the full height (0 to 1). */
  mark?: number;
  /** Samples the full width holds: the length of a full history buffer. */
  capacity?: number;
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
      cap: capacity,
      values,
      lastRef: null,
      seq: 0,
      pos: 0,
      vel: 0,
      iv: 1,
      lastAt: 0,
      max: 0,
      mvel: 0,
      target: 1,
      last: 0,
      visible: true,
      running: false,
      el: { line, fill, dot, halo, clip },
      tick: (now) => advance(s, now),
    };
    ref.current = s;
  }
  const st = ref.current;

  // On a half pixel, so the one pixel line stays crisp.
  const markY = mark === undefined ? undefined : Math.floor(height - BOTTOM - mark * (height - TOP - BOTTOM)) + 0.5;

  // Headroom above the peak so a flat line doesn't hug the top.
  const targetMax = Math.max(max ?? Math.max(...values, 0) * 1.15, 1e-9);

  // New samples: count them, learn the sample rate, keep the playhead going.
  useLayoutEffect(() => {
    const now = performance.now();
    const prev = st.lastRef;
    if (values !== prev) {
      const n = values.length;
      // Exactly one sample appended (the buffer grew by one, or dropped its oldest).
      const oneMore =
        !!prev && prev.length > 0 && n >= 2 && (n === prev.length || n === prev.length + 1) && values[n - 2] === prev[prev.length - 1];
      if (oneMore) {
        st.seq += 1;
        if (st.lastAt) {
          // An outage only nudges the estimate.
          const gap = Math.min(Math.max((now - st.lastAt) / 1000, 0.1), st.iv * 3);
          st.iv += (gap - st.iv) * 0.25;
        }
        st.lastAt = now;
      } else {
        // First data, a reset, or a different series: start over at the resting position.
        st.seq = n;
        st.lastAt = now;
        st.pos = n - 1 - LAG;
        st.vel = 1 / st.iv;
      }
      st.values = values;
      st.lastRef = values;
    }
    st.cap = Math.max(capacity, 3);
    st.target = targetMax;
    st.h = height;
    draw(st);
    kick(st);
  }, [st, values, targetMax, height, capacity]);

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
      if (st.visible) kick(st);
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
              <stop offset="0%" style={{ stopColor: color, stopOpacity: 0.26 }} />
              <stop offset="60%" style={{ stopColor: color, stopOpacity: 0.08 }} />
              <stop offset="100%" style={{ stopColor: color, stopOpacity: 0 }} />
            </linearGradient>
            <linearGradient id={`sm-${uid}`} x1="0" y1="0" x2="1" y2="0">
              <stop offset="0%" stopColor="#fff" stopOpacity={0} />
              <stop offset="14%" stopColor="#fff" stopOpacity={1} />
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
            {markY !== undefined && (
              <line x1="0" x2="100%" y1={markY} y2={markY} style={{ stroke: "var(--chart-axis)" }} strokeOpacity={0.45} strokeDasharray="2 3" />
            )}
            <path ref={fill} fill={`url(#sf-${uid})`} stroke="none" />
            <path ref={line} fill="none" style={{ stroke: color }} strokeWidth={1.5} strokeLinecap="round" strokeLinejoin="round" />
          </g>
          <circle ref={halo} r={3.5} style={{ fill: color }} opacity={0.2} />
          <circle ref={dot} r={1.75} style={{ fill: color }} />
        </svg>
      )}
    </div>
  );
}
