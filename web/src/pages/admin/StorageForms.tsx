import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { Check, ChevronDown, Database, HardDrive, Loader2, Lock, PlugZap, X } from "lucide-react";
import { api, ApiError, type Retention, type StorageCfg, type StorageInfo, type StorageJob } from "../../lib/api";
import { useI18n } from "../../lib/i18n";
import { Bar, Button, Field, Input, Modal, cx, errorText, useConfirm, useToast } from "../../components/ui";

// ---------------------------------------------------------------------------
// retention
// ---------------------------------------------------------------------------

export const RETENTION_PRESETS: { id: string; label: string; hint: string; value: Retention }[] = [
  {
    id: "light",
    label: "Light",
    hint: "Smallest database: 1 day of minute data, 90 days of hourly data.",
    value: { metrics_1m: 1, metrics_15m: 7, metrics_1h: 90, ping_raw: 3, ping_hourly: 90, ssh: 30, traffic: 400, audit: 90 },
  },
  {
    id: "standard",
    label: "Standard",
    hint: "2 days of minute data, a month of 15-minute data, 400 days of hourly data.",
    value: { metrics_1m: 2, metrics_15m: 31, metrics_1h: 400, ping_raw: 7, ping_hourly: 400, ssh: 180, traffic: 800, audit: 180 },
  },
  {
    id: "long",
    label: "Long-term",
    hint: "A week of minute data, 3 months of 15-minute data, 2 years of hourly data.",
    value: { metrics_1m: 7, metrics_15m: 90, metrics_1h: 730, ping_raw: 14, ping_hourly: 730, ssh: 365, traffic: 1100, audit: 365 },
  },
];

const RETENTION_FIELDS: { key: keyof Retention; label: string; max: number; min?: number }[] = [
  { key: "metrics_1m", label: "CPU / memory / network, per minute", max: 30 },
  { key: "metrics_15m", label: "CPU / memory / network, per 15 minutes", max: 365 },
  { key: "metrics_1h", label: "CPU / memory / network, per hour", max: 3650 },
  { key: "ping_raw", label: "Latency, every probe", max: 90 },
  { key: "ping_hourly", label: "Latency, hourly averages", max: 3650 },
  { key: "ssh", label: "SSH logins and failed attempts", max: 3650 },
  { key: "traffic", label: "Daily traffic totals", max: 3650, min: 62 },
  { key: "audit", label: "Audit log", max: 3650 },
];

const same = (a: Retention, b: Retention) => RETENTION_FIELDS.every((f) => a[f.key] === b[f.key]);

/** The preset matching `r`, if any. */
export function presetOf(r: Retention) {
  return RETENTION_PRESETS.find((p) => same(p.value, r));
}

export function RetentionEditor({ value, onChange }: { value: Retention; onChange: (r: Retention) => void }) {
  const { t } = useI18n();
  const preset = presetOf(value);
  const [custom, setCustom] = useState(!preset);
  return (
    <div className="space-y-3">
      <div className="grid gap-2 sm:grid-cols-3">
        {RETENTION_PRESETS.map((p) => (
          <OptionCard key={p.id} active={preset?.id === p.id} onClick={() => onChange(p.value)} title={t(p.label)}>
            {t(p.hint)}
          </OptionCard>
        ))}
      </div>
      <button
        type="button"
        onClick={() => setCustom(!custom)}
        className="inline-flex items-center gap-1 text-xs font-medium text-muted hover:text-fg"
      >
        <motion.span animate={{ rotate: custom ? 180 : 0 }} className="inline-flex">
          <ChevronDown className="size-3.5" />
        </motion.span>
        {preset ? t("Customize each item") : t("Custom")}
      </button>
      <AnimatePresence initial={false}>
        {custom && (
          <motion.div
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={{ duration: 0.2 }}
            className="overflow-hidden"
          >
            <div className="grid gap-x-4 gap-y-2.5 pt-1 sm:grid-cols-2">
              {RETENTION_FIELDS.map((f) => (
                <label key={f.key} className="flex items-center justify-between gap-3 text-xs">
                  <span className="text-muted">{t(f.label)}</span>
                  <span className="flex shrink-0 items-center gap-1.5">
                    <Input
                      type="number"
                      min={f.min ?? 1}
                      max={f.max}
                      value={value[f.key]}
                      onChange={(e) => onChange({ ...value, [f.key]: Math.max(0, Math.floor(Number(e.target.value) || 0)) })}
                      className="h-8 w-20 text-right font-mono text-xs"
                    />
                    <span className="w-4 text-faint">{t("d")}</span>
                  </span>
                </label>
              ))}
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

// ---------------------------------------------------------------------------
// storage picker
// ---------------------------------------------------------------------------

export function OptionCard({
  active,
  onClick,
  title,
  icon,
  children,
  disabled,
}: {
  active: boolean;
  onClick: () => void;
  title: React.ReactNode;
  icon?: React.ReactNode;
  children?: React.ReactNode;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      className={cx(
        "relative rounded-lg border p-3 text-left transition-[border-color,background-color,box-shadow] duration-150 disabled:cursor-not-allowed disabled:opacity-60",
        active ? "border-accent bg-accent/5 shadow-[0_0_0_3px] shadow-accent/15" : "border-line bg-panel hover:border-faint/70",
      )}
    >
      <div className="flex items-center gap-2 text-sm font-medium">
        {icon}
        {title}
        <AnimatePresence>
          {active && (
            <motion.span
              initial={{ scale: 0 }}
              animate={{ scale: 1 }}
              exit={{ scale: 0 }}
              className="ml-auto inline-flex size-4 items-center justify-center rounded-full bg-accent text-accent-fg"
            >
              <Check className="size-3" />
            </motion.span>
          )}
        </AnimatePresence>
      </div>
      {children && <div className="mt-1 text-xs leading-relaxed text-muted">{children}</div>}
    </button>
  );
}

type TestState = { state: "idle" } | { state: "testing" } | { state: "ok" } | { state: "bad"; error: string };

export function StoragePicker({ value, onChange }: { value: StorageCfg; onChange: (s: StorageCfg) => void }) {
  const { t } = useI18n();
  const [test, setTest] = useState<TestState>({ state: "idle" });
  const [pgUrl, setPgUrl] = useState(value.kind === "postgres" ? value.url : "");
  const [path, setPath] = useState(value.kind === "sqlite" ? value.path : "metrics.db");
  useEffect(() => setTest({ state: "idle" }), [value]);

  const runTest = async () => {
    setTest({ state: "testing" });
    try {
      await api.post("/api/admin/storage/test", { storage: value });
      setTest({ state: "ok" });
    } catch (e) {
      setTest({ state: "bad", error: errorText(e) });
    }
  };

  return (
    <div className="space-y-3">
      <div className="grid gap-2 sm:grid-cols-2">
        <OptionCard
          active={value.kind === "sqlite"}
          onClick={() => onChange({ kind: "sqlite", path })}
          title={t("Built-in SQLite")}
          icon={<HardDrive className="size-4 text-muted" />}
        >
          {t("A file in the data directory. Nothing to set up; fine for dozens of nodes.")}
        </OptionCard>
        <OptionCard
          active={value.kind === "postgres"}
          onClick={() => onChange({ kind: "postgres", url: pgUrl })}
          title="PostgreSQL"
          icon={<Database className="size-4 text-muted" />}
        >
          {t("An external server. Better for many nodes or long retention.")}
        </OptionCard>
      </div>
      {/* No exit phase: the old field must not stay mounted (and focused) while animating out. */}
      <motion.div
        key={value.kind}
        initial={{ opacity: 0, y: 4 }}
        animate={{ opacity: 1, y: 0 }}
        transition={{ duration: 0.15 }}
      >
        {value.kind === "postgres" ? (
          <Field label={t("Connection URL")} hint={t("The database must exist; tables are created automatically.")}>
            <div className="flex gap-2">
              <Input
                value={pgUrl}
                placeholder="postgres://user:password@host:5432/vespera"
                onChange={(e) => {
                  setPgUrl(e.target.value);
                  onChange({ kind: "postgres", url: e.target.value });
                }}
                className="min-w-0 font-mono text-xs"
                autoComplete="off"
                spellCheck={false}
              />
              <Button onClick={runTest} loading={test.state === "testing"} disabled={!pgUrl.trim()} className="shrink-0">
                <PlugZap className="size-3.5" />
                {t("Test connection")}
              </Button>
            </div>
          </Field>
        ) : (
          <Field label={t("File name")} hint={t("Relative to the data directory.")}>
            <Input
              value={path}
              onChange={(e) => {
                setPath(e.target.value);
                onChange({ kind: "sqlite", path: e.target.value });
              }}
              className="font-mono text-xs"
            />
          </Field>
        )}
      </motion.div>
      <AnimatePresence>
        {(test.state === "ok" || test.state === "bad") && (
          <motion.p
            initial={{ opacity: 0, height: 0 }}
            animate={{ opacity: 1, height: "auto" }}
            exit={{ opacity: 0, height: 0 }}
            className={cx("flex items-start gap-1.5 text-xs", test.state === "ok" ? "text-ok" : "text-bad")}
          >
            {test.state === "ok" ? <Check className="mt-px size-3.5 shrink-0" /> : <X className="mt-px size-3.5 shrink-0" />}
            <span className="break-all">{test.state === "ok" ? t("Connected") : test.error}</span>
          </motion.p>
        )}
      </AnimatePresence>
    </div>
  );
}

export function describeStorage(s: StorageCfg): string {
  return s.kind === "sqlite" ? `SQLite · ${s.path}` : `PostgreSQL · ${s.url.replace(/^postgres(ql)?:\/\//, "")}`;
}

export function LockedNote() {
  const { t } = useI18n();
  return (
    <p className="flex items-start gap-1.5 rounded-lg border border-line bg-panel-2 px-3 py-2 text-xs text-muted">
      <Lock className="mt-px size-3.5 shrink-0" />
      {t("Set by the VESPERA_DATABASE_URL environment variable. Remove it to choose here.")}
    </p>
  );
}

// ---------------------------------------------------------------------------
// settings: change / migrate the monitoring store
// ---------------------------------------------------------------------------

export function StorageSection() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const confirm = useConfirm();
  const info = useQuery({ queryKey: ["storage"], queryFn: () => api.get<StorageInfo>("/api/admin/storage") });
  const running = info.data?.job.state === "running";
  const job = useQuery({
    queryKey: ["storage-job"],
    queryFn: () => api.get<StorageJob>("/api/admin/storage/status"),
    refetchInterval: (q) => (q.state.data?.state === "running" || running ? 700 : false),
  });
  const [open, setOpen] = useState(false);
  const [target, setTarget] = useState<StorageCfg>({ kind: "postgres", url: "" });
  const [mode, setMode] = useState<"migrate" | "fresh">("migrate");
  const [busy, setBusy] = useState(false);

  // Refresh everything once a running job finishes.
  const state = job.data?.state;
  useEffect(() => {
    if (state === "done" || state === "failed") {
      qc.invalidateQueries({ queryKey: ["storage"] });
      qc.invalidateQueries({ queryKey: ["system"] });
    }
  }, [state, qc]);

  const submit = async (wipe = false) => {
    setBusy(true);
    try {
      await api.post("/api/admin/storage/switch", { storage: target, mode, wipe });
      setOpen(false);
      await qc.invalidateQueries({ queryKey: ["storage-job"] });
      await qc.invalidateQueries({ queryKey: ["storage"] });
    } catch (e) {
      if (e instanceof ApiError && e.status === 409) {
        const ok = await confirm({
          title: t("The target database is not empty"),
          body: `${e.message}. ${t("Delete the monitoring data in the target database and continue?")}`,
          confirmText: t("Clear and continue"),
          danger: true,
        });
        if (ok) return submit(true);
      } else {
        toast(errorText(e), "bad");
      }
    } finally {
      setBusy(false);
    }
  };

  const j = job.data;
  const showJob = j && j.state !== "idle" && Date.now() / 1000 - (j.finished_at || Date.now() / 1000) < 600;
  return (
    <>
      <div className="space-y-3 sm:col-span-2">
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-line bg-panel-2 px-3.5 py-2.5">
          <div className="min-w-0">
            <div className="text-xs text-muted">{t("Monitoring data")}</div>
            <div className="truncate font-mono text-xs">{info.data ? describeStorage(info.data.storage) : "…"}</div>
          </div>
          {info.data && !info.data.locked && (
            <Button size="sm" disabled={running} onClick={() => setOpen(true)}>
              {t("Change")}
            </Button>
          )}
        </div>
        {info.data?.locked && <LockedNote />}
        <p className="text-xs text-faint">{t("Users, nodes, rules and settings always stay in the local SQLite file vespera.db.")}</p>
        <AnimatePresence>
          {showJob && j && (
            <motion.div
              initial={{ opacity: 0, height: 0 }}
              animate={{ opacity: 1, height: "auto" }}
              exit={{ opacity: 0, height: 0 }}
              className="overflow-hidden"
            >
              <JobProgress job={j} />
            </motion.div>
          )}
        </AnimatePresence>
      </div>

      <Modal
        open={open}
        onClose={() => setOpen(false)}
        title={t("Change monitoring database")}
        wide
        footer={
          <>
            <Button onClick={() => setOpen(false)}>{t("Cancel")}</Button>
            <Button variant="primary" loading={busy} onClick={() => submit()}>
              {mode === "migrate" ? t("Start migration") : t("Switch")}
            </Button>
          </>
        }
      >
        <div className="space-y-5">
          <StoragePicker value={target} onChange={setTarget} />
          <div className="space-y-2">
            <div className="text-xs font-medium text-muted">{t("Existing data")}</div>
            <div className="grid gap-2 sm:grid-cols-2">
              <OptionCard active={mode === "migrate"} onClick={() => setMode("migrate")} title={t("Migrate")}>
                {t("Copy all history to the new database. Recording pauses while copying; nothing is lost.")}
              </OptionCard>
              <OptionCard active={mode === "fresh"} onClick={() => setMode("fresh")} title={t("Start fresh")}>
                {t("Use the new database as it is. Current history stays in the old database.")}
              </OptionCard>
            </div>
          </div>
        </div>
      </Modal>
    </>
  );
}

function JobProgress({ job }: { job: StorageJob }) {
  const { t } = useI18n();
  const p = job.total > 0 ? (job.copied / job.total) * 100 : job.state === "done" ? 100 : 0;
  return (
    <div
      className={cx(
        "rounded-lg border px-3.5 py-3 text-xs",
        job.state === "failed" ? "border-bad/30 bg-bad/5" : job.state === "done" ? "border-ok/25 bg-ok/5" : "border-line",
      )}
    >
      <div className="mb-2 flex items-center gap-1.5 font-medium">
        {job.state === "running" && <Loader2 className="size-3.5 animate-spin text-accent" />}
        {job.state === "done" && <Check className="size-3.5 text-ok" />}
        {job.state === "failed" && <X className="size-3.5 text-bad" />}
        {job.state === "running"
          ? job.table
            ? t("Copying {table}…", { table: job.table })
            : t("Preparing…")
          : job.state === "done"
            ? t("Monitoring database changed")
            : t("Migration failed")}
        {job.total > 0 && (
          <span className="num ml-auto font-normal text-muted">
            {job.copied.toLocaleString()} / {job.total.toLocaleString()}
          </span>
        )}
      </div>
      {job.state !== "failed" && <Bar value={p} />}
      {job.error && <p className="mt-1 break-all text-bad">{job.error}</p>}
    </div>
  );
}
