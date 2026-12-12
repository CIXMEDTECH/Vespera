import { createElement } from "react";
import { springValue } from "motion";

// Unit mass (m = 1): k = omega^2, c = 2 * omega * zeta.
// Retargets current position & velocity on every interruption.
function spring(omega: number, zeta: number) {
  return { type: "spring" as const, stiffness: omega ** 2, damping: 2 * omega * zeta };
}

/** Press, selection travel, lens expansion, and search focus spring (omega=16, zeta=0.60). */
export const SPRING_PRESS = spring(16, 0.6);
/** Hover X-axis anisotropic swell spring (omega=17, zeta=0.42). */
export const SPRING_HOVER_X = spring(17, 0.42);
/** Hover Y-axis anisotropic swell spring (omega=12, zeta=0.34). */
export const SPRING_HOVER_Y = spring(12, 0.34);

export const press = SPRING_PRESS;

function axis(el: HTMLElement, name: string, config: ReturnType<typeof spring>) {
  const value = springValue<number>(0, { ...config, restDelta: 0.001, restSpeed: 0.01 });
  value.on("change", (next) => el.style.setProperty(name, String(next)));
  return (target: number) => value.set(target);
}

function feedback(el: HTMLElement) {
  return {
    x: axis(el, "--lift-x", SPRING_HOVER_X),
    y: axis(el, "--lift-y", SPRING_HOVER_Y),
    down: axis(el, "--press", SPRING_PRESS),
  };
}

const INTERACTIVE = ".ui-btn,.ui-icon-btn,.topbar-btn,.lg-interactive";
const SPECULAR_SURFACE = ".ui-btn,.topbar-btn,.summary-tile,.node-card,.ui-card";

const active = new WeakMap<HTMLElement, ReturnType<typeof feedback>>();
const reduced = typeof window !== "undefined" ? matchMedia("(prefers-reduced-motion: reduce)") : null;

function handlePointer(event: PointerEvent) {
  if (reduced?.matches || document.documentElement.dataset.skin || !(event.target instanceof Element)) return;
  const el = event.target.closest<HTMLElement>(INTERACTIVE);
  if (!el || (event.relatedTarget instanceof Node && el.contains(event.relatedTarget))) return;
  let fx = active.get(el);
  if (!fx) {
    fx = feedback(el);
    active.set(el, fx);
  }
  if (event.type === "pointerdown") fx.down(1);
  if (event.type === "pointerover" && event.pointerType === "mouse") {
    fx.x(1);
    fx.y(1);
  }
  if (event.type === "pointerout" || event.type === "pointercancel") {
    fx.x(0);
    fx.y(0);
  }
  if (event.type !== "pointerdown" && event.type !== "pointerover") fx.down(0);
}

let pendingMove: { el: HTMLElement; x: number; y: number } | null = null;
let rafId = 0;

function flushSpecular() {
  rafId = 0;
  if (!pendingMove) return;
  const { el, x, y } = pendingMove;
  pendingMove = null;
  const rect = el.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return;
  const gx = Math.max(0, Math.min(100, ((x - rect.left) / rect.width) * 100));
  const gy = Math.max(0, Math.min(100, ((y - rect.top) / rect.height) * 100));
  el.style.setProperty("--gx", `${gx.toFixed(1)}%`);
  el.style.setProperty("--gy", `${gy.toFixed(1)}%`);
}

function handleMove(event: PointerEvent) {
  if (event.pointerType !== "mouse" || reduced?.matches || document.documentElement.dataset.skin) return;
  if (!(event.target instanceof Element)) return;
  const el = event.target.closest<HTMLElement>(SPECULAR_SURFACE);
  if (!el) return;
  pendingMove = { el, x: event.clientX, y: event.clientY };
  if (!rafId) rafId = requestAnimationFrame(flushSpecular);
}

if (typeof document !== "undefined") {
  for (const type of ["pointerover", "pointerout", "pointerdown", "pointerup", "pointercancel"] as const) {
    document.addEventListener(type, handlePointer, { passive: true, capture: true });
    import.meta.hot?.dispose(() => document.removeEventListener(type, handlePointer, true));
  }
  document.addEventListener("pointermove", handleMove, { passive: true, capture: true });
  import.meta.hot?.dispose(() => {
    document.removeEventListener("pointermove", handleMove, true);
    if (rafId) cancelAnimationFrame(rafId);
  });
}

/**
 * Global hidden SVG optical specular/refraction filter definition for active liquid lenses.
 * Mounted once at root; zero layout footprint.
 */
export function LiquidGlassFilter() {
  return createElement(
    "svg",
    {
      width: 0,
      height: 0,
      "aria-hidden": "true",
      style: { position: "absolute", width: 0, height: 0, pointerEvents: "none", overflow: "hidden" },
    },
    createElement(
      "defs",
      null,
      createElement(
        "filter",
        { id: "vespera-liquid-lens", x: "-10%", y: "-10%", width: "120%", height: "120%" },
        createElement("feGaussianBlur", { in: "SourceGraphic", stdDeviation: "0.4", result: "blur" }),
        createElement("feComponentTransfer", { in: "blur", result: "bright" }, createElement("feFuncA", { type: "linear", slope: "1.04" })),
      ),
    ),
  );
}
