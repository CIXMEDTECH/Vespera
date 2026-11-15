import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { AnimatePresence, motion } from "motion/react";
import { Check, Droplet } from "lucide-react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ACCENTS } from "../lib/accent";
import { api, type Settings } from "../lib/api";
import { useI18n } from "../lib/i18n";
import { applyThemeColors } from "../lib/themeColors";
import { IconButton, cx, errorText, useToast } from "./ui";

const WIDTH = 176;
const MAX_HEIGHT = 420;

/**
 * The droplet in the admin sidebar: a menu of named colors. The pick becomes the
 * site's accent, in light and dark mode alike, for everyone who visits.
 */
export function AccentMenu() {
  const { t } = useI18n();
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const qc = useQueryClient();
  const toast = useToast();
  const settings = useQuery({ queryKey: ["settings"], queryFn: () => api.get<Settings>("/api/admin/settings") });
  // One color in both modes is a pick from this menu; anything else was set under Appearance.
  const s = settings.data;
  const current = s && s.accent_light && s.accent_light === s.accent_dark ? s.accent_light : null;
  const custom = !!s && !current && !!(s.accent_light || s.accent_dark);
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

  const pick = async (hex: string | null) => {
    if (!s) return;
    const next = { ...s, accent_light: hex ?? "", accent_dark: hex ?? "" };
    // Shown at once here; visitors get it with their next page.
    qc.setQueryData(["settings"], next);
    applyThemeColors(next);
    window.dispatchEvent(new Event("vespera-theme"));
    try {
      await api.put("/api/admin/accent", { color: hex ?? "" });
    } catch (e) {
      qc.setQueryData(["settings"], s);
      applyThemeColors(s);
      toast(errorText(e), "bad");
    }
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
              <button type="button" role="menuitemradio" aria-checked={current === null && !custom} className={item} onClick={() => pick(null)}>
                <span className="size-3 shrink-0 rounded-full border border-line bg-panel-2" />
                <span className="min-w-0 flex-1 truncate">{t("Default")}</span>
                {current === null && !custom && <Check className="size-3.5 text-muted" />}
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
