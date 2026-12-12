import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
  type ButtonHTMLAttributes,
  type InputHTMLAttributes,
  type ReactNode,
  type Ref,
  type SelectHTMLAttributes,
  type TextareaHTMLAttributes,
} from "react";
import { AnimatePresence, animate, motion, useReducedMotion } from "motion/react";
import { Check, Copy, Loader2, Search, X } from "lucide-react";
import { SPRING_PRESS } from "../lib/glass";
import { copyText } from "../lib/hooks";
import { useI18n } from "../lib/i18n";

export function cx(...c: (string | false | null | undefined)[]) {
  return c.filter(Boolean).join(" ");
}

type Variant = "primary" | "secondary" | "ghost" | "danger";

export function Button({
  variant = "secondary",
  size = "md",
  loading,
  className,
  children,
  disabled,
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant; size?: "sm" | "md" | "lg"; loading?: boolean }) {
  const base =
    "inline-flex items-center justify-center gap-2 rounded-md font-medium transition-[color,background-color,border-color,filter] duration-150 select-none disabled:opacity-50 disabled:pointer-events-none focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent whitespace-nowrap";
  const sizes = { sm: "h-8 px-3 text-xs", md: "h-10 px-4 text-sm", lg: "h-12 px-5 text-base" };
  const variants: Record<Variant, string> = {
    primary: "bg-accent text-accent-fg hover:brightness-105 active:brightness-95",
    secondary: "bg-panel border border-line text-fg hover:bg-panel-2",
    ghost: "text-muted hover:text-fg hover:bg-panel-2",
    danger: "bg-bad/10 text-bad border border-bad/25 hover:bg-bad/15",
  };
  return (
    <button className={cx("ui-btn", `ui-btn-${variant}`, base, sizes[size], variants[variant], className)} disabled={disabled || loading} {...rest}>
      {loading && <Loader2 className="size-3.5 animate-spin" />}
      {children}
    </button>
  );
}

export function IconButton({ className, ref, ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & { ref?: Ref<HTMLButtonElement> }) {
  return (
    <button
      ref={ref}
      className={cx(
        "ui-icon-btn inline-flex size-8 items-center justify-center rounded-md text-muted transition-[color,background-color] duration-150 hover:bg-panel-2 hover:text-fg focus-visible:outline-2 focus-visible:outline-accent",
        className,
      )}
      {...rest}
    />
  );
}

const field =
  "ui-field w-full rounded-md border border-line bg-panel px-3 text-sm text-fg placeholder:text-faint focus:border-accent focus:outline-none focus:ring-2 focus:ring-accent/20 disabled:opacity-60";

export function Input({ className, ...rest }: InputHTMLAttributes<HTMLInputElement>) {
  return <input className={cx(field, "h-10", className)} {...rest} />;
}

export function SearchInput({
  value,
  onChange,
  onClear,
  className,
  ...rest
}: InputHTMLAttributes<HTMLInputElement> & { onClear?: () => void }) {
  const hasValue = typeof value === "string" ? value.length > 0 : Boolean(value);
  return (
    <div className={cx("ui-search-wrap ui-field flex h-10 items-center gap-2 rounded-full border border-line bg-panel px-3.5 text-sm", className)}>
      <Search className="ui-search-icon size-4 shrink-0 text-faint transition-colors duration-150" />
      <input
        type="search"
        value={value}
        onChange={onChange}
        className="min-w-0 flex-1 bg-transparent text-sm text-fg placeholder:text-faint focus:outline-none [&::-webkit-search-cancel-button]:hidden"
        {...rest}
      />
      <AnimatePresence initial={false}>
        {hasValue && onClear && (
          <motion.button
            type="button"
            onClick={onClear}
            initial={{ opacity: 0, scale: 0.6 }}
            animate={{ opacity: 1, scale: 1 }}
            exit={{ opacity: 0, scale: 0.6 }}
            transition={SPRING_PRESS}
            aria-label="Clear"
            className="inline-flex size-5 shrink-0 items-center justify-center rounded-full bg-fg/10 text-muted transition-colors hover:bg-fg/15 hover:text-fg"
          >
            <X className="size-3" />
          </motion.button>
        )}
      </AnimatePresence>
    </div>
  );
}

export function Textarea({ className, ...rest }: TextareaHTMLAttributes<HTMLTextAreaElement>) {
  return <textarea className={cx(field, "py-2 leading-relaxed", className)} {...rest} />;
}

export function Select({ className, children, ...rest }: SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <select className={cx(field, "h-10 pr-8", className)} {...rest}>
      {children}
    </select>
  );
}

export function Switch({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label?: ReactNode }) {
  const reduced = useReducedMotion();
  const [pressed, setPressed] = useState(false);
  const [traveling, setTraveling] = useState(false);
  const timer = useRef<number | undefined>(undefined);

  useEffect(() => () => window.clearTimeout(timer.current), []);

  const flip = () => {
    setTraveling(true);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setTraveling(false), 320);
    onChange(!checked);
  };

  const lens = !reduced && (pressed || traveling);
  return (
    <label className="inline-flex cursor-pointer items-center gap-2.5 text-sm select-none">
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        onPointerDown={() => setPressed(true)}
        onPointerUp={() => setPressed(false)}
        onPointerCancel={() => setPressed(false)}
        onPointerLeave={() => setPressed(false)}
        onClick={flip}
        className={cx(
          "ui-switch relative h-8 w-14 shrink-0 rounded-full transition-colors focus-visible:outline-2 focus-visible:outline-accent",
          checked ? "bg-accent" : "bg-line",
        )}
      >
        <motion.span
          initial={false}
          animate={{
            x: checked ? 24 : 0,
            scaleX: lens ? 1.18 : 1,
            scaleY: lens ? 1.1 : 1,
          }}
          transition={SPRING_PRESS}
          className={cx("ui-switch-knob absolute top-0.5 left-0.5 size-7 rounded-full bg-white shadow", lens && "lg-lens-active")}
        />
      </button>
      {label && <span className="text-fg">{label}</span>}
    </label>
  );
}

export function Slider({
  value,
  min = 0,
  max = 100,
  step = 1,
  onChange,
  left,
  right,
  label,
  className,
}: {
  value: number;
  min?: number;
  max?: number;
  step?: number;
  onChange: (v: number) => void;
  left?: ReactNode;
  right?: ReactNode;
  label?: string;
  className?: string;
}) {
  const reduced = useReducedMotion();
  const trackRef = useRef<HTMLDivElement>(null);
  const [dragging, setDragging] = useState(false);

  const clampStep = (raw: number) => {
    const clamped = Math.min(max, Math.max(min, raw));
    const stepped = Math.round((clamped - min) / step) * step + min;
    return Number(stepped.toFixed(6));
  };

  const updateFromClientX = (clientX: number) => {
    const el = trackRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const usable = rect.width - 34;
    if (usable <= 0) return;
    const ratio = Math.min(1, Math.max(0, (clientX - (rect.left + 17)) / usable));
    onChange(clampStep(min + ratio * (max - min)));
  };

  const pctVal = max > min ? Math.min(100, Math.max(0, ((value - min) / (max - min)) * 100)) : 0;

  return (
    <div className={cx("ui-slider flex h-10 items-center gap-3 select-none", className)}>
      {left && <div className="shrink-0 text-muted">{left}</div>}
      <div
        ref={trackRef}
        role="slider"
        tabIndex={0}
        aria-label={label}
        aria-valuemin={min}
        aria-valuemax={max}
        aria-valuenow={value}
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          setDragging(true);
          updateFromClientX(e.clientX);
        }}
        onPointerMove={(e) => {
          if (dragging) updateFromClientX(e.clientX);
        }}
        onPointerUp={() => setDragging(false)}
        onPointerCancel={() => setDragging(false)}
        onKeyDown={(e) => {
          if (e.key === "ArrowRight" || e.key === "ArrowUp") {
            e.preventDefault();
            onChange(clampStep(value + step));
          } else if (e.key === "ArrowLeft" || e.key === "ArrowDown") {
            e.preventDefault();
            onChange(clampStep(value - step));
          }
        }}
        className="ui-slider-track relative flex h-2 flex-1 touch-none items-center rounded-full bg-line focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-accent"
      >
        <div
          className="ui-slider-fill h-full rounded-full bg-accent"
          style={{ width: pctVal <= 0 ? 0 : `calc(${pctVal}% + ${17 - pctVal * 0.34}px)` }}
        />
        <motion.span
          initial={false}
          animate={{
            scale: !reduced && dragging ? 1.24 : 1,
          }}
          transition={SPRING_PRESS}
          style={{ left: `calc(${pctVal}% + ${17 - pctVal * 0.34}px)` }}
          className={cx(
            "ui-slider-thumb pointer-events-none absolute top-1/2 -ml-[17px] -mt-3 h-6 w-[34px] rounded-full bg-white shadow",
            !reduced && dragging && "lg-lens-active",
          )}
        />
      </div>
      {right && <div className="shrink-0 text-muted">{right}</div>}
    </div>
  );
}

export function Checkbox({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: ReactNode }) {
  return (
    <label className="inline-flex cursor-pointer items-center gap-2 text-xs text-muted select-none hover:text-fg">
      <input type="checkbox" checked={checked} onChange={(e) => onChange(e.target.checked)} className="size-3.5 cursor-pointer accent-[var(--accent)]" />
      {label}
    </label>
  );
}

export function Field({ label, hint, children, className }: { label: ReactNode; hint?: ReactNode; children: ReactNode; className?: string }) {
  return (
    <label className={cx("block space-y-1.5", className)}>
      <span className="text-xs font-medium text-muted">{label}</span>
      {children}
      {hint && <span className="block text-xs text-faint">{hint}</span>}
    </label>
  );
}

export function Card({ className, children }: { className?: string; children: ReactNode }) {
  return <div className={cx("ui-card rounded-xl border border-line bg-panel", className)}>{children}</div>;
}

export function CardHeader({ title, sub, right }: { title: ReactNode; sub?: ReactNode; right?: ReactNode }) {
  return (
    <div className="ui-card-header flex items-start justify-between gap-3 border-b border-line px-5 py-3.5">
      <div className="min-w-0">
        <h2 className="text-sm font-semibold text-fg">{title}</h2>
        {sub && <p className="mt-0.5 text-xs text-muted">{sub}</p>}
      </div>
      {right && <div className="flex shrink-0 items-center gap-2">{right}</div>}
    </div>
  );
}

export function Badge({ children, tone = "neutral", className }: { children: ReactNode; tone?: "neutral" | "ok" | "bad" | "warn" | "accent" | "info"; className?: string }) {
  const tones = {
    neutral: "bg-panel-2 text-muted border-line",
    ok: "bg-ok/10 text-ok border-ok/20",
    bad: "bg-bad/10 text-bad border-bad/20",
    warn: "bg-warn/10 text-warn border-warn/25",
    accent: "bg-accent/10 text-accent border-accent/25",
    info: "bg-info/10 text-info border-info/20",
  };
  return (
    <span className={cx("ui-badge", `ui-badge-${tone}`, "inline-flex h-5 items-center gap-1 rounded border px-2 text-[11px] font-medium whitespace-nowrap", tones[tone], className)}>
      {children}
    </span>
  );
}

export type NodeState = "online" | "offline" | "waiting" | "syncing";

export function StatusDot({ online, state }: { online?: boolean; state?: NodeState }) {
  const s: NodeState = state ?? (online ? "online" : "offline");
  const color = { online: "bg-ok", offline: "bg-faint", waiting: "bg-warn", syncing: "bg-info" }[s];
  return (
    <span className="relative inline-flex size-2 shrink-0">
      {s === "syncing" && (
        <span className={cx("absolute inline-flex size-full animate-ping rounded-full opacity-40", color)} />
      )}
      <span className={cx("relative inline-flex size-2 rounded-full transition-colors duration-500", color)} />
    </span>
  );
}

/** Placeholder block shown while content loads. */
export function Skeleton({ className }: { className?: string }) {
  return <div className={cx("animate-pulse rounded-md bg-panel-2", className)} />;
}

/** Number that tweens to new values instead of jumping. */
export function AnimatedNumber({ value, format }: { value: number; format: (v: number) => string }) {
  const ref = useRef<HTMLSpanElement>(null);
  const reduced = useReducedMotion();
  const last = useRef(value);
  const fmt = useRef(format);
  fmt.current = format;
  useEffect(() => {
    const from = last.current;
    last.current = value;
    if (reduced || from === value || !ref.current) return;
    const ctl = animate(from, value, {
      duration: 0.6,
      ease: "easeOut",
      onUpdate: (v) => {
        if (ref.current) ref.current.textContent = fmt.current(v);
      },
    });
    return () => ctl.stop();
  }, [value, reduced]);
  return <span ref={ref}>{format(value)}</span>;
}

/** Fades and lifts page content in when it mounts. */
export function PageIn({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <motion.div
      className={className}
      initial={{ opacity: 0, y: 6 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.22, ease: "easeOut" }}
    >
      {children}
    </motion.div>
  );
}

export function Bar({ value, color, className }: { value: number; color?: string; className?: string }) {
  return (
    <div className={cx("ui-bar h-1.5 w-full overflow-hidden rounded-full bg-panel-2", className)}>
      <div
        className="ui-bar-fill h-full rounded-full transition-[width] duration-500 ease-out"
        style={{ width: `${Math.max(0, Math.min(100, value))}%`, background: color ?? "var(--accent)" }}
      />
    </div>
  );
}

export function Spinner({ className }: { className?: string }) {
  return <Loader2 className={cx("size-4 animate-spin text-muted", className)} />;
}

export function Empty({ title, children, icon }: { title: ReactNode; children?: ReactNode; icon?: ReactNode }) {
  return (
    <div className="flex flex-col items-center justify-center px-6 py-14 text-center">
      {icon && <div className="mb-3 text-faint">{icon}</div>}
      <p className="text-sm font-medium text-fg">{title}</p>
      {children && <div className="mt-1 max-w-sm text-sm text-muted">{children}</div>}
    </div>
  );
}

interface ModalProps {
  open: boolean;
  onClose: () => void;
  title: ReactNode;
  children: ReactNode;
  footer?: ReactNode;
  wide?: boolean;
}

export function Modal(props: ModalProps) {
  return <AnimatePresence>{props.open && <ModalBody {...props} />}</AnimatePresence>;
}

const isSmall = () => typeof window !== "undefined" && window.matchMedia("(max-width: 639px)").matches;

function ModalBody({ onClose, title, children, footer, wide }: ModalProps) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    document.body.style.overflow = "hidden";
    return () => {
      window.removeEventListener("keydown", onKey);
      document.body.style.overflow = "";
    };
  }, [onClose]);
  // Bottom sheet on phones, centered dialog on larger screens.
  const [small] = useState(isSmall);
  const hidden = small ? { y: "100%" } : { opacity: 0, scale: 0.96, y: 8 };
  return (
    <div className="fixed inset-0 z-50 flex items-end justify-center sm:items-center sm:p-4">
      <motion.div
        className="absolute inset-0 bg-black/40 backdrop-blur-[2px]"
        onClick={onClose}
        initial={{ opacity: 0 }}
        animate={{ opacity: 1 }}
        exit={{ opacity: 0 }}
        transition={{ duration: 0.18 }}
      />
      <motion.div
        role="dialog"
        aria-modal="true"
        initial={hidden}
        animate={{ opacity: 1, scale: 1, y: 0 }}
        exit={hidden}
        transition={{ type: "spring", stiffness: 520, damping: 38, mass: 0.8 }}
        className={cx(
          "ui-modal relative flex max-h-[92vh] w-full flex-col rounded-t-2xl border border-line bg-panel shadow-2xl sm:rounded-2xl",
          wide ? "sm:max-w-2xl" : "sm:max-w-lg",
        )}
      >
        <div className="ui-modal-header flex items-center justify-between border-b border-line px-5 py-3.5">
          <h3 className="text-sm font-semibold">{title}</h3>
          <IconButton onClick={onClose} aria-label="close">
            <X className="size-4" />
          </IconButton>
        </div>
        <div className="overflow-y-auto px-5 py-4">{children}</div>
        {footer && <div className="flex justify-end gap-2.5 border-t border-line px-5 py-3">{footer}</div>}
      </motion.div>
    </div>
  );
}

export function Tabs<T extends string>({
  value,
  onChange,
  items,
  className,
}: {
  value: T;
  onChange: (v: T) => void;
  items: { value: T; label: ReactNode }[];
  className?: string;
}) {
  const id = useId();
  const reduced = useReducedMotion();
  const [traveling, setTraveling] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);

  const pick = (v: T) => {
    if (v !== value) {
      setTraveling(true);
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => setTraveling(false), 320);
      onChange(v);
    }
  };

  const lens = !reduced && traveling;
  return (
    <div className={cx("ui-tabs inline-flex items-center rounded-lg border border-line bg-panel p-0.5", className)}>
      {items.map((it) => (
        <button
          key={it.value}
          type="button"
          aria-pressed={value === it.value}
          onClick={() => pick(it.value)}
          className={cx(
            "ui-tab relative inline-flex h-8 items-center justify-center rounded-md px-2.5 text-xs font-medium whitespace-nowrap transition-colors",
            value === it.value ? "ui-tab-on text-fg" : "text-muted hover:text-fg",
          )}
        >
          {value === it.value && (
            <motion.span
              layoutId={`tab-${id}`}
              animate={{ scaleX: lens ? 1.07 : 1, scaleY: lens ? 1.12 : 1 }}
              className={cx("ui-tab-mark absolute inset-0 rounded-md bg-panel-2 shadow-sm ring-1 ring-line", lens && "lg-lens-active")}
              transition={SPRING_PRESS}
            />
          )}
          <span className="relative inline-flex items-center gap-1.5">{it.label}</span>
        </button>
      ))}
    </div>
  );
}

export function CopyButton({ text, label }: { text: string; label?: string }) {
  const { t } = useI18n();
  const [done, setDone] = useState(false);
  return (
    <Button
      size="sm"
      onClick={async () => {
        if (await copyText(text)) {
          setDone(true);
          setTimeout(() => setDone(false), 1500);
        }
      }}
    >
      {done ? <Check className="size-3.5 text-ok" /> : <Copy className="size-3.5" />}
      {done ? t("Copied") : (label ?? t("Copy"))}
    </Button>
  );
}

export function Code({ children }: { children: string }) {
  return (
    <pre className="overflow-x-auto rounded-lg border border-line bg-panel-2 p-3 font-mono text-xs leading-relaxed break-all whitespace-pre-wrap text-fg">
      {children}
    </pre>
  );
}

// ---------------------------------------------------------------------------
// Toasts
// ---------------------------------------------------------------------------

interface Toast {
  id: number;
  text: string;
  tone: "ok" | "bad";
}

const ToastCtx = createContext<(text: string, tone?: "ok" | "bad") => void>(() => {});

export function ToastProvider({ children }: { children: ReactNode }) {
  const [items, setItems] = useState<Toast[]>([]);
  const seq = useRef(0);
  const push = useCallback((text: string, tone: "ok" | "bad" = "ok") => {
    const id = ++seq.current;
    setItems((v) => [...v, { id, text, tone }]);
    setTimeout(() => setItems((v) => v.filter((x) => x.id !== id)), 3500);
  }, []);
  return (
    <ToastCtx.Provider value={push}>
      {children}
      <div className="pointer-events-none fixed right-4 bottom-4 z-[60] flex flex-col items-end gap-2">
        <AnimatePresence initial={false}>
          {items.map((it) => (
            <motion.div
              key={it.id}
              layout
              initial={{ opacity: 0, x: 24, scale: 0.96 }}
              animate={{ opacity: 1, x: 0, scale: 1 }}
              exit={{ opacity: 0, x: 24, transition: { duration: 0.15 } }}
              transition={SPRING_PRESS}
              className={cx(
                "ui-toast pointer-events-auto inline-flex items-center gap-2 rounded-lg border px-4 py-2.5 text-sm shadow-lg",
                it.tone === "ok" ? "border-line bg-panel text-fg" : "border-bad/30 bg-panel text-bad",
              )}
            >
              {it.tone === "ok" ? <Check className="size-3.5 text-ok" /> : <X className="size-3.5" />}
              {it.text}
            </motion.div>
          ))}
        </AnimatePresence>
      </div>
    </ToastCtx.Provider>
  );
}

// ---------------------------------------------------------------------------
// Confirm dialog
// ---------------------------------------------------------------------------

interface ConfirmOpts {
  title: ReactNode;
  body?: ReactNode;
  confirmText?: ReactNode;
  danger?: boolean;
}

const ConfirmCtx = createContext<(o: ConfirmOpts) => Promise<boolean>>(async () => false);

export function ConfirmProvider({ children }: { children: ReactNode }) {
  const { t } = useI18n();
  const [req, setReq] = useState<(ConfirmOpts & { resolve: (v: boolean) => void }) | null>(null);
  const ask = useCallback((o: ConfirmOpts) => new Promise<boolean>((resolve) => setReq({ ...o, resolve })), []);
  // Keep the last request on screen while the dialog animates out.
  const last = useRef(req);
  if (req) last.current = req;
  const shown = req ?? last.current;
  const done = (v: boolean) => {
    req?.resolve(v);
    setReq(null);
  };
  return (
    <ConfirmCtx.Provider value={ask}>
      {children}
      <Modal
        open={!!req}
        onClose={() => done(false)}
        title={shown?.title ?? ""}
        footer={
          <>
            <Button onClick={() => done(false)}>{t("Cancel")}</Button>
            <Button variant={shown?.danger ? "danger" : "primary"} onClick={() => done(true)} autoFocus>
              {shown?.confirmText ?? t("Confirm")}
            </Button>
          </>
        }
      >
        <div className="text-sm text-muted">{shown?.body ?? t("Are you sure?")}</div>
      </Modal>
    </ConfirmCtx.Provider>
  );
}

/** Promise-based replacement for `window.confirm`. */
export function useConfirm() {
  return useContext(ConfirmCtx);
}

export function useToast() {
  return useContext(ToastCtx);
}

export function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/**
 * A color picked from swatches: the default, a row of presets, or any color through
 * the last swatch. `value` is `#rrggbb`, or empty for the default.
 */
export function ColorSwatches({
  value,
  onChange,
  presets,
  fallback,
  defaultLabel,
  customLabel,
  invalid,
}: {
  value: string;
  onChange: (v: string) => void;
  presets: string[];
  /** What the default looks like, for its swatch. */
  fallback: string;
  defaultLabel: string;
  customLabel: string;
  /** The picked color cannot be used; shown on the hex field. */
  invalid?: boolean;
}) {
  const v = value.toLowerCase();
  const custom = v !== "" && !presets.includes(v);
  const [text, setText] = useState(value);
  useEffect(() => setText(value), [value]);
  const swatch =
    "relative size-7 shrink-0 rounded-full ring-1 ring-black/10 transition-transform duration-100 ease-out active:scale-90 dark:ring-white/15 " +
    "focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent";
  const mark = (on: boolean) =>
    on && <span className="pointer-events-none absolute -inset-[3px] rounded-full ring-2 ring-accent" aria-hidden />;
  return (
    <div className="flex flex-wrap items-center gap-2.5" role="radiogroup">
      <button
        type="button"
        role="radio"
        aria-checked={v === ""}
        title={defaultLabel}
        onClick={() => onChange("")}
        className={swatch}
        style={{ background: `linear-gradient(135deg, ${fallback} 50%, transparent 50%), var(--panel-2)` }}
      >
        {mark(v === "")}
      </button>
      {presets.map((p) => (
        <button
          key={p}
          type="button"
          role="radio"
          aria-checked={v === p}
          title={p}
          onClick={() => onChange(p)}
          className={swatch}
          style={{ background: p }}
        >
          {mark(v === p)}
        </button>
      ))}
      <label
        title={customLabel}
        className={cx(swatch, "cursor-pointer")}
        style={{ background: custom ? v : "conic-gradient(#f66, #fc6, #6c6, #6cf, #96f, #f6c, #f66)" }}
      >
        <input
          type="color"
          value={/^#[0-9a-f]{6}$/.test(v) ? v : fallback}
          onChange={(e) => onChange(e.target.value.toLowerCase())}
          className="absolute inset-0 size-full cursor-pointer opacity-0"
        />
        {mark(custom)}
      </label>
      <input
        value={text}
        placeholder={defaultLabel}
        spellCheck={false}
        maxLength={7}
        aria-label={customLabel}
        aria-invalid={invalid || undefined}
        onChange={(e) => {
          const t = e.target.value.trim().toLowerCase();
          setText(t);
          if (t === "" || /^#[0-9a-f]{6}$/.test(t)) onChange(t);
        }}
        onBlur={() => setText(value)}
        className={cx(field, "h-8 w-24! px-2.5 font-mono text-xs", invalid && "border-bad focus:border-bad focus:ring-bad/20")}
      />
    </div>
  );
}
