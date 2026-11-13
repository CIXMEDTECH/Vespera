import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { AnimatePresence, motion } from "motion/react";
import { Check, Droplet } from "lucide-react";
import { ACCENTS, savedAccent, setAccent } from "../lib/accent";
import { useI18n } from "../lib/i18n";
import { IconButton, cx } from "./ui";

const WIDTH = 176;
const MAX_HEIGHT = 420;

/** The droplet in the top bar: a menu of named colors to tint the panel with, for this viewer only. */
export function AccentMenu() {
  const { t } = useI18n();
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [current, setCurrent] = useState<string | null>(savedAccent);
  // Where the menu goes: under the button, or above it when there is more room there.
  const [place, setPlace] = useState({ left: 0, top: 0, height: MAX_HEIGHT, origin: "top right" });

  useLayoutEffect(() => {
    if (!open || !button.current) return;
    const r = button.current.getBoundingClientRect();
    const below = window.innerHeight - r.bottom - 12;
    const above = r.top - 12;
    const up = below < 240 && above > below;
    const height = Math.min(MAX_HEIGHT, up ? above : below);
    const left = Math.min(Math.max(8, r.right - WIDTH), window.innerWidth - WIDTH - 8);
    setPlace({ left, top: up ? r.top - 6 - height : r.bottom + 6, height, origin: `${up ? "bottom" : "top"} ${left < r.left ? "right" : "left"}` });
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const close = (e: Event) => {
      if (e instanceof KeyboardEvent ? e.key === "Escape" : !menu.current?.contains(e.target as Node) && !button.current?.contains(e.target as Node)) setOpen(false);
    };
    const away = () => setOpen(false);
    window.addEventListener("pointerdown", close);
    window.addEventListener("keydown", close);
    window.addEventListener("resize", away);
    return () => {
      window.removeEventListener("pointerdown", close);
      window.removeEventListener("keydown", close);
      window.removeEventListener("resize", away);
    };
  }, [open]);

  const pick = (hex: string | null) => {
    setCurrent(hex);
    setAccent(hex);
  };
  const item = "flex h-8 w-full shrink-0 items-center gap-2.5 rounded-md px-2.5 text-left text-sm transition-colors hover:bg-panel-2 active:bg-line/60";

  return (
    <>
      <IconButton ref={button} title={t("Accent color")} aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)}>
        <Droplet className="size-4" style={current ? { color: current } : undefined} />
      </IconButton>
      {createPortal(
        <AnimatePresence>
          {open && (
            <motion.div
              ref={menu}
              role="menu"
              // Grows out of the button it belongs to, and goes back the same way.
              initial={{ opacity: 0, scale: 0.94 }}
              animate={{ opacity: 1, scale: 1 }}
              exit={{ opacity: 0, scale: 0.94 }}
              transition={{ type: "spring", bounce: 0, duration: 0.22 }}
              style={{ left: place.left, top: place.top, maxHeight: place.height, width: WIDTH, transformOrigin: place.origin }}
              className="fixed z-[70] flex flex-col overflow-y-auto overscroll-contain rounded-xl border border-line bg-panel/95 p-1.5 shadow-xl shadow-black/10 backdrop-blur-xl"
            >
              <button type="button" role="menuitemradio" aria-checked={current === null} className={item} onClick={() => pick(null)}>
                <span className="size-3 shrink-0 rounded-full border border-line bg-panel-2" />
                <span className="min-w-0 flex-1 truncate">{t("Default")}</span>
                {current === null && <Check className="size-3.5 text-muted" />}
              </button>
              {ACCENTS.map(([name, hex]) => (
                <button key={hex} type="button" role="menuitemradio" aria-checked={current === hex} className={item} onClick={() => pick(hex)}>
                  <span className="size-3 shrink-0 rounded-full" style={{ background: hex }} />
                  {/* The name in its color, pulled toward the text color so every one stays readable. */}
                  <span className={cx("min-w-0 flex-1 truncate", current === hex && "font-medium")} style={{ color: `color-mix(in oklab, ${hex} 72%, var(--fg))` }}>
                    {t(name)}
                  </span>
                  {current === hex && <Check className="size-3.5" style={{ color: hex }} />}
                </button>
              ))}
            </motion.div>
          )}
        </AnimatePresence>,
        document.body,
      )}
    </>
  );
}
