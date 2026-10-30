import { useEffect, useRef, useState } from "react";

/**
 * Drag-handle reordering of a list. Items carry `item(id)` (a
 * `data-reorder-id` attribute); a handle inside each carries `handle(id)` and
 * picks the item up. While dragging, `order` is the live order and `dragging`
 * the picked-up item; on release a changed order is passed to `onCommit`.
 */
export function useDragReorder({ ids, enabled, onCommit }: { ids: string[]; enabled: boolean; onCommit: (order: string[]) => void }) {
  const [order, setOrder] = useState<string[] | null>(null);
  const [dragging, setDragging] = useState<string | null>(null);
  const cleanup = useRef<(() => void) | null>(null);
  const latest = useRef({ ids, onCommit });
  latest.current = { ids, onCommit };

  useEffect(() => () => cleanup.current?.(), []);

  const start = (id: string, e: React.PointerEvent) => {
    if (!enabled || e.button !== 0) return;
    e.preventDefault();
    cleanup.current?.();
    let live = [...latest.current.ids];
    setOrder(live);
    setDragging(id);
    document.body.style.userSelect = "none";

    const move = (ev: PointerEvent) => {
      const over = document.elementFromPoint(ev.clientX, ev.clientY)?.closest<HTMLElement>("[data-reorder-id]")?.dataset.reorderId;
      if (!over || over === id) return;
      const next = live.filter((x) => x !== id);
      next.splice(live.indexOf(over), 0, id);
      live = next;
      setOrder(next);
    };
    const up = () => {
      stop();
      if (live.join() !== latest.current.ids.join()) latest.current.onCommit(live);
    };
    const stop = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", stop);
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

  const item = (id: string) => ({ "data-reorder-id": id });
  const handle = (id: string) => ({
    onPointerDown: (e: React.PointerEvent) => start(id, e),
    style: { touchAction: "none", cursor: enabled ? "grab" : undefined } as React.CSSProperties,
  });

  return { order, dragging, item, handle };
}
