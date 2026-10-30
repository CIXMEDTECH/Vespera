import { useEffect, useRef, useState } from "react";

/** How long a press must last before it picks a card up, and how far it may wander before that. */
const HOLD_MS = 380;
const SLOP_PX = 8;

/**
 * Long-press-and-drag reordering of a grid or list. Items carry
 * `data-reorder-id`; `bind(id)` goes on each item and picks it up after a long
 * press (a press that moves first is left to scrolling), `handle(id)` goes on a
 * drag handle inside it and picks it up at once. While dragging, `order` is the
 * live order and `dragging` the picked-up item; on release a changed order is
 * passed to `onCommit`.
 */
export function useLongPressReorder({ ids, enabled, onCommit }: { ids: string[]; enabled: boolean; onCommit: (order: string[]) => void }) {
  const [order, setOrder] = useState<string[] | null>(null);
  const [dragging, setDragging] = useState<string | null>(null);
  const cleanup = useRef<(() => void) | null>(null);
  const latest = useRef({ ids, onCommit });
  latest.current = { ids, onCommit };

  useEffect(() => () => cleanup.current?.(), []);

  const press = (id: string, e: React.PointerEvent, hold: number) => {
    if (!enabled || e.button !== 0 || (hold > 0 && (e.target as HTMLElement).closest("button"))) return;
    if (hold === 0) e.preventDefault();
    cleanup.current?.();
    const x0 = e.clientX;
    const y0 = e.clientY;
    let live: string[] | null = null;

    const noScroll = (ev: TouchEvent) => ev.preventDefault();
    const begin = () => {
      live = [...latest.current.ids];
      setOrder(live);
      setDragging(id);
      document.addEventListener("touchmove", noScroll, { passive: false });
      document.body.style.userSelect = "none";
      navigator.vibrate?.(12);
    };
    const timer = hold > 0 ? window.setTimeout(begin, hold) : 0;
    if (hold === 0) begin();

    const move = (ev: PointerEvent) => {
      if (!live) {
        if (Math.hypot(ev.clientX - x0, ev.clientY - y0) > SLOP_PX) stop();
        return;
      }
      const over = document.elementFromPoint(ev.clientX, ev.clientY)?.closest<HTMLElement>("[data-reorder-id]")?.dataset.reorderId;
      if (!over || over === id) return;
      const next = live.filter((x) => x !== id);
      next.splice(live.indexOf(over), 0, id);
      live = next;
      setOrder(next);
    };
    const up = () => {
      const result = live;
      stop();
      if (!result) return;
      // The release would also click the card's link.
      const eat = (ev: MouseEvent) => {
        ev.preventDefault();
        ev.stopPropagation();
      };
      window.addEventListener("click", eat, { capture: true, once: true });
      window.setTimeout(() => window.removeEventListener("click", eat, { capture: true }), 300);
      if (result.join() !== latest.current.ids.join()) latest.current.onCommit(result);
    };
    const stop = () => {
      window.clearTimeout(timer);
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", stop);
      document.removeEventListener("touchmove", noScroll);
      document.body.style.userSelect = "";
      setOrder(null);
      setDragging(null);
      cleanup.current = null;
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", stop);
    cleanup.current = stop;
  };

  const bind = (id: string) =>
    enabled
      ? {
          "data-reorder-id": id,
          onPointerDown: (e: React.PointerEvent) => press(id, e, HOLD_MS),
          // Long presses would otherwise open the context menu or a link preview.
          onContextMenu: (e: React.MouseEvent) => e.preventDefault(),
          style: { WebkitTouchCallout: "none" } as React.CSSProperties,
        }
      : { "data-reorder-id": id };

  const handle = (id: string) => ({
    onPointerDown: (e: React.PointerEvent) => {
      // Not the item's long press as well.
      e.stopPropagation();
      press(id, e, 0);
    },
    style: { touchAction: "none", cursor: enabled ? "grab" : undefined } as React.CSSProperties,
  });

  return { order, dragging, bind, handle };
}
