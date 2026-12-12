import { springValue } from "motion";

// Unit mass. Retarget the current position and velocity on every interaction.
function spring(omega: number, ratio: number) {
  return { type: "spring" as const, stiffness: omega ** 2, damping: 2 * omega * ratio };
}
export const press = spring(16, 0.6);

function axis(el: HTMLElement, name: string, config: ReturnType<typeof spring>) {
  const value = springValue<number>(0, { ...config, restDelta: 0.001, restSpeed: 0.01 });
  value.on("change", next => el.style.setProperty(name, String(next)));
  return (target: number) => value.set(target);
}

function feedback(el: HTMLElement) {
  return { x: axis(el, "--lift-x", spring(17, 0.42)), y: axis(el, "--lift-y", spring(12, 0.34)), down: axis(el, "--press", press) };
}

// One listener set, no spring instances for untouched controls.
const active = new WeakMap<HTMLElement, ReturnType<typeof feedback>>();
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
function handle(event: PointerEvent) {
  if (reduced.matches || document.documentElement.dataset.skin || !(event.target instanceof Element)) return;
  const el = event.target.closest<HTMLElement>(".ui-btn,.ui-icon-btn,.topbar-btn");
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
for (const type of ["pointerover", "pointerout", "pointerdown", "pointerup", "pointercancel"] as const) {
  document.addEventListener(type, handle, { passive: true, capture: true });
  import.meta.hot?.dispose(() => document.removeEventListener(type, handle, true));
}
