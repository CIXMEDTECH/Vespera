import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { ArrowDown, ArrowUp, Gauge, Globe2, Server, SlidersHorizontal, Waves } from "lucide-react";
import { HOME_CARDS, type HomeCard } from "../../lib/api";
import { bytes, speed } from "../../lib/format";
import { useNow } from "../../lib/hooks";
import { useI18n } from "../../lib/i18n";
import { RegionFlag } from "../RegionFlag";
import { AnimatedNumber, IconButton, Switch, cx } from "../ui";

export const HOME_CARD_LABELS: Record<HomeCard, string> = {
  time: "Current time",
  online: "Nodes online",
  regions: "Regions",
  traffic: "Traffic",
  speed: "Total bandwidth",
};

const STORAGE_KEY = "vespera-home-cards";

/** The summary items this visitor sees: their own choice, else the site default. */
export function useHomeCards(defaults: HomeCard[] | undefined): [HomeCard[], (c: HomeCard, on: boolean) => void] {
  const [saved, setSaved] = useState<HomeCard[] | null>(() => {
    try {
      const v = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "null");
      return Array.isArray(v) ? v.filter((c): c is HomeCard => HOME_CARDS.includes(c)) : null;
    } catch {
      return null;
    }
  });
  const cards = saved ?? defaults ?? HOME_CARDS;
  const toggle = (c: HomeCard, on: boolean) => {
    const next = HOME_CARDS.filter((x) => (x === c ? on : cards.includes(x)));
    setSaved(next);
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
    } catch {
      /* ignore */
    }
  };
  return [cards, toggle];
}

export interface SummaryData {
  synced: boolean;
  online: number;
  total: number;
  regions: string[];
  rx: number;
  tx: number;
  trafficRx: number;
  trafficTx: number;
}

export function Clock() {
  const { lang } = useI18n();
  const now = new Date(useNow(1000) * 1000);
  const locale = lang === "zh" ? "zh-CN" : "en";
  return (
    <div className="text-right">
      <div className="num text-xl font-semibold tracking-tight sm:text-2xl">
        {now.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false })}
      </div>
      <div className="mt-0.5 text-xs text-muted">
        {now.toLocaleDateString(locale, { year: "numeric", month: "long", day: "numeric", weekday: "long" })}
      </div>
    </div>
  );
}

/** `narrow`: laid out for a column beside something else (two tiles per row until wide screens). */
export function SummaryGrid({ cards, data, narrow }: { cards: HomeCard[]; data: SummaryData; narrow?: boolean }) {
  const { t } = useI18n();
  const shown = cards.filter((c) => c !== "time");
  if (shown.length === 0) return null;
  const dash = <span className="text-faint">—</span>;
  const items: Record<Exclude<HomeCard, "time">, React.ReactNode> = {
    online: (
      <Tile key="online" icon={<Server className="size-4" />} label={t("Nodes online")}>
        {data.synced ? (
          <>
            <span className="text-ok">
              <AnimatedNumber value={data.online} format={(v) => `${Math.round(v)}`} />
            </span>
            <span className="text-lg font-normal text-faint"> / {data.total}</span>
          </>
        ) : (
          dash
        )}
        <div className="mt-2 h-1 overflow-hidden rounded-full bg-panel-2">
          <div
            className="h-full rounded-full bg-ok transition-[width] duration-700"
            style={{ width: `${data.total ? (data.online / data.total) * 100 : 0}%` }}
          />
        </div>
      </Tile>
    ),
    regions: (
      <Tile key="regions" icon={<Globe2 className="size-4" />} label={t("Regions")}>
        {data.regions.length}
        <div className="mt-1.5 flex h-4 items-center gap-1 overflow-hidden">
          {data.regions.slice(0, 8).map((r) => (
            <RegionFlag key={r} code={r} />
          ))}
          {data.regions.length > 8 && <span className="text-[11px] text-faint">+{data.regions.length - 8}</span>}
        </div>
      </Tile>
    ),
    traffic: (
      <Tile key="traffic" icon={<Waves className="size-4" />} label={t("Traffic")}>
        {data.synced ? <UpDown up={data.trafficTx} down={data.trafficRx} format={bytes} /> : dash}
      </Tile>
    ),
    speed: (
      <Tile key="speed" icon={<Gauge className="size-4" />} label={t("Total bandwidth")}>
        {data.synced ? <UpDown up={data.tx} down={data.rx} format={speed} /> : dash}
      </Tile>
    ),
  };
  return (
    <div
      className={cx(
        "summary-grid grid gap-px overflow-hidden rounded-2xl border border-line bg-line",
        shown.length === 1
          ? "grid-cols-1"
          : narrow
            ? "grid-cols-2 self-start 2xl:grid-cols-4"
            : shown.length === 3
              ? "grid-cols-2 lg:grid-cols-3"
              : "grid-cols-2 lg:grid-cols-4",
      )}
    >
      {shown.map((c) => items[c as Exclude<HomeCard, "time">])}
    </div>
  );
}

function Tile({ icon, label, children }: { icon: React.ReactNode; label: string; children: React.ReactNode }) {
  return (
    <div className="summary-tile bg-panel px-4 py-3 sm:px-5 sm:py-3.5">
      <div className="flex items-center gap-2 text-xs text-muted">
        <span className="summary-icon inline-flex size-6 items-center justify-center rounded-md bg-accent/10 text-accent">{icon}</span>
        {label}
      </div>
      <div className="summary-value num mt-2 text-2xl leading-none font-semibold tracking-tight">{children}</div>
    </div>
  );
}

function UpDown({ up, down, format }: { up: number; down: number; format: (v: number) => string }) {
  return (
    <div className="flex flex-col gap-1 text-lg">
      <span className="inline-flex items-center gap-1.5">
        <ArrowUp className="size-4 text-info" />
        <AnimatedNumber value={up} format={format} />
      </span>
      <span className="inline-flex items-center gap-1.5">
        <ArrowDown className="size-4 text-ok" />
        <AnimatedNumber value={down} format={format} />
      </span>
    </div>
  );
}

/** Lets a visitor hide summary items for themselves. */
export function SummaryPicker({ cards, onToggle }: { cards: HomeCard[]; onToggle: (c: HomeCard, on: boolean) => void }) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && setOpen(false);
    document.addEventListener("mousedown", close);
    return () => document.removeEventListener("mousedown", close);
  }, [open]);
  return (
    <div ref={ref} className="relative">
      <IconButton title={t("Customize summary")} onClick={() => setOpen(!open)} aria-expanded={open}>
        <SlidersHorizontal className="size-4" />
      </IconButton>
      <AnimatePresence>
        {open && (
          <motion.div
            initial={{ opacity: 0, y: -4, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -4, scale: 0.98 }}
            transition={{ duration: 0.12 }}
            className="ui-popover absolute right-0 z-20 mt-2 w-56 rounded-xl border border-line bg-panel p-3 shadow-xl"
          >
            <div className="mb-2 text-xs font-medium text-muted">{t("Show in summary")}</div>
            <div className="flex flex-col gap-2.5">
              {HOME_CARDS.map((c) => (
                <Switch key={c} checked={cards.includes(c)} onChange={(v) => onToggle(c, v)} label={t(HOME_CARD_LABELS[c])} />
              ))}
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
