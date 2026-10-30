import { useMemo, useState } from "react";
import { AlertTriangle, ListChecks, Search, Timer } from "lucide-react";
import type { Retention } from "../../lib/api";
import { useI18n } from "../../lib/i18n";
import { Badge, Button, Card, CardHeader, Field, Input, Modal, cx } from "../../components/ui";

/** Metrics with a daily retention, as the server knows them (see `DAILY_METRICS` and `PING`). */
export const METRIC_DEFS: { key: string; name: string; description: string; unit: string }[] = [
  { key: "cpu", name: "CPU usage", description: "CPU usage in percent, with the per-day peak", unit: "%" },
  { key: "mem", name: "Memory used", description: "Memory in use", unit: "B" },
  { key: "swap", name: "Swap used", description: "Swap space in use", unit: "B" },
  { key: "disk", name: "Disk used", description: "Disk space in use", unit: "B" },
  { key: "net_rx", name: "Inbound rate", description: "Network receive rate", unit: "B/s" },
  { key: "net_tx", name: "Outbound rate", description: "Network send rate", unit: "B/s" },
  { key: "load1", name: "System load", description: "1-minute load average", unit: "" },
  { key: "tcp", name: "TCP connections", description: "Open TCP connections", unit: "" },
  { key: "udp", name: "UDP connections", description: "Open UDP connections", unit: "" },
  { key: "procs", name: "Processes", description: "Running processes", unit: "" },
  { key: "ping", name: "Ping latency", description: "Latency and loss of each ping task", unit: "ms" },
];

export const DEFAULT_METRIC_DAYS = 365;

const days = (r: Retention, key: string) => r.metric_days[key] ?? DEFAULT_METRIC_DAYS;

/** Whether each bucket is kept at least as long as the finer one. */
export function bucketsInOrder(r: Retention): boolean {
  return r.bucket_1m_minutes <= r.bucket_5m_minutes && r.bucket_5m_minutes <= r.bucket_1h_hours * 60;
}

/** One line for summaries, e.g. "1-min buckets 10 h · daily 365 d". */
export function retentionSummary(r: Retention, t: (k: string, v?: Record<string, string | number>) => string): string {
  const all = METRIC_DEFS.map((m) => days(r, m.key));
  const max = Math.max(...all);
  const min = Math.min(...all);
  return t("1-minute buckets {m} min · 5-minute {f} min · hourly {h} h · daily {d}", {
    m: r.bucket_1m_minutes,
    f: r.bucket_5m_minutes,
    h: r.bucket_1h_hours,
    d: min === max ? t("{n} d", { n: max }) : t("{a}–{b} d", { a: min, b: max }),
  });
}

function UnitInput({ label, unit, value, min, onChange }: { label: string; unit: string; value: number; min?: number; onChange: (v: number) => void }) {
  return (
    <Field label={label}>
      <div className="relative">
        <Input
          type="number"
          min={min ?? 1}
          step={1}
          value={value}
          onChange={(e) => onChange(Math.max(0, Math.floor(Number(e.target.value) || 0)))}
          className="pr-14 font-mono"
        />
        <span className="pointer-events-none absolute top-1/2 right-3 -translate-y-1/2 text-xs text-faint">{unit}</span>
      </div>
    </Field>
  );
}

/** The 1-minute, 5-minute and hourly bucket inputs. */
export function BucketFields({ value, onChange }: { value: Retention; onChange: (r: Retention) => void }) {
  const { t } = useI18n();
  return (
    <div className="space-y-3">
      <div className="grid gap-4 sm:grid-cols-3">
        <UnitInput label={t("1-minute buckets")} unit={t("min")} min={60} value={value.bucket_1m_minutes} onChange={(v) => onChange({ ...value, bucket_1m_minutes: v })} />
        <UnitInput label={t("5-minute buckets")} unit={t("min")} value={value.bucket_5m_minutes} onChange={(v) => onChange({ ...value, bucket_5m_minutes: v })} />
        <UnitInput label={t("Hourly buckets")} unit={t("h")} value={value.bucket_1h_hours} onChange={(v) => onChange({ ...value, bucket_1h_hours: v })} />
      </div>
      {!bucketsInOrder(value) && (
        <p className="flex items-center gap-1.5 text-xs text-warn">
          <AlertTriangle className="size-3.5 shrink-0" />
          {t("Keep each bucket at least as long as the finer one (1-minute ≤ 5-minute ≤ hourly). Coarser buckets are raised when saving.")}
        </p>
      )}
    </div>
  );
}

export function BucketRetentionCard({ value, onChange }: { value: Retention; onChange: (r: Retention) => void }) {
  const { t } = useI18n();
  return (
    <Card>
      <CardHeader
        title={
          <span className="inline-flex items-center gap-2">
            <Timer className="size-4 text-muted" />
            {t("Metric bucket retention")}
          </span>
        }
        sub={t(
          "How long 1-minute, 5-minute and hourly buckets are kept, for every metric. Latency probes are kept like 1-minute buckets. Daily buckets follow each metric's retention days below. Charts read the finest buckets that still cover their range.",
        )}
      />
      <div className="p-5">
        <BucketFields value={value} onChange={onChange} />
      </div>
    </Card>
  );
}

export function MetricRetentionCard({ value, onChange }: { value: Retention; onChange: (r: Retention) => void }) {
  const { t } = useI18n();
  const [batch, setBatch] = useState(false);
  const set = (key: string, d: number) => onChange({ ...value, metric_days: { ...value.metric_days, [key]: d } });
  return (
    <Card>
      <CardHeader
        title={t("Data retention days")}
        sub={t("Days the daily buckets of each metric are kept. Default {n} days; 0 stops keeping that metric.", { n: DEFAULT_METRIC_DAYS })}
        right={
          <Button size="sm" variant="ghost" onClick={() => setBatch(true)}>
            <ListChecks className="size-3.5" />
            {t("Batch edit")}
          </Button>
        }
      />
      <div className="overflow-x-auto">
        <table className="w-full min-w-[640px] text-sm">
          <thead>
            <tr className="border-b border-line text-left text-xs text-muted">
              <th className="px-5 py-2.5 font-medium">{t("Metric")}</th>
              <th className="px-3 py-2.5 font-medium">{t("Key")}</th>
              <th className="px-3 py-2.5 font-medium">{t("Description")}</th>
              <th className="px-3 py-2.5 font-medium">{t("Type")}</th>
              <th className="px-3 py-2.5 font-medium">{t("Unit")}</th>
              <th className="px-5 py-2.5 font-medium">{t("Retention (days)")}</th>
            </tr>
          </thead>
          <tbody>
            {METRIC_DEFS.map((m) => {
              const d = days(value, m.key);
              return (
                <tr key={m.key} className="border-b border-line last:border-0">
                  <td className="px-5 py-2 font-medium">{t(m.name)}</td>
                  <td className="px-3 py-2 font-mono text-xs text-faint">{m.key}</td>
                  <td className="px-3 py-2 text-xs text-muted">{t(m.description)}</td>
                  <td className="px-3 py-2">
                    <Badge>gauge</Badge>
                  </td>
                  <td className="px-3 py-2 font-mono text-xs text-muted">{m.unit || "—"}</td>
                  <td className="px-5 py-2">
                    <Input
                      type="number"
                      min={0}
                      max={3650}
                      value={d}
                      onChange={(e) => set(m.key, Math.max(0, Math.floor(Number(e.target.value) || 0)))}
                      className={cx("h-8 w-24 font-mono text-xs", d === 0 && "text-faint")}
                    />
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      {batch && (
        <BatchEdit
          onClose={() => setBatch(false)}
          onApply={(keys, d) => {
            onChange({ ...value, metric_days: { ...value.metric_days, ...Object.fromEntries(keys.map((k) => [k, d])) } });
            setBatch(false);
          }}
        />
      )}
    </Card>
  );
}

function BatchEdit({ onClose, onApply }: { onClose: () => void; onApply: (keys: string[], days: number) => void }) {
  const { t } = useI18n();
  const [picked, setPicked] = useState<string[]>([]);
  const [q, setQ] = useState("");
  const [d, setD] = useState(DEFAULT_METRIC_DAYS);
  const shown = useMemo(
    () => METRIC_DEFS.filter((m) => `${m.key} ${t(m.name)}`.toLowerCase().includes(q.trim().toLowerCase())),
    [q, t],
  );
  const all = shown.length > 0 && shown.every((m) => picked.includes(m.key));
  const toggle = (key: string) => setPicked((p) => (p.includes(key) ? p.filter((k) => k !== key) : [...p, key]));
  return (
    <Modal
      open
      onClose={onClose}
      title={t("Batch edit retention")}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button variant="primary" disabled={!picked.length} onClick={() => onApply(picked, d)}>
            {t("Apply")}
          </Button>
        </>
      }
    >
      <div className="space-y-3">
        <p className="text-xs text-muted">{t("Pick metrics and set the same retention days for all of them.")}</p>
        <div className="relative">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
          <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder={t("Search metrics")} className="h-8 pl-8 text-xs" />
        </div>
        <div className="max-h-[45vh] overflow-y-auto rounded-lg border border-line">
          <label className="flex cursor-pointer items-center gap-2.5 border-b border-line bg-panel-2/50 px-3 py-2 text-xs font-medium text-muted">
            <input
              type="checkbox"
              checked={all}
              onChange={() => setPicked(all ? picked.filter((k) => !shown.some((m) => m.key === k)) : [...new Set([...picked, ...shown.map((m) => m.key)])])}
              className="accent-[var(--accent)]"
            />
            {t("Metric")}
          </label>
          {shown.map((m) => (
            <label key={m.key} className="flex cursor-pointer items-center gap-2.5 border-b border-line px-3 py-2 last:border-0 hover:bg-panel-2/60">
              <input type="checkbox" checked={picked.includes(m.key)} onChange={() => toggle(m.key)} className="accent-[var(--accent)]" />
              <span className="min-w-0 flex-1">
                <span className="block text-sm">{t(m.name)}</span>
                <span className="block font-mono text-[11px] text-faint">{m.key}</span>
              </span>
            </label>
          ))}
        </div>
        <Field label={t("Retention (days)")} hint={t("0 stops keeping the selected metrics.")}>
          <Input type="number" min={0} max={3650} value={d} onChange={(e) => setD(Math.max(0, Math.floor(Number(e.target.value) || 0)))} className="w-32 font-mono" />
        </Field>
      </div>
    </Modal>
  );
}

/** SSH, traffic and audit history. */
export function OtherRetentionCard({ value, onChange }: { value: Retention; onChange: (r: Retention) => void }) {
  const { t } = useI18n();
  const field = (key: "ssh" | "traffic" | "audit", label: string, min = 1) => (
    <UnitInput label={t(label)} unit={t("d")} min={min} value={value[key]} onChange={(v) => onChange({ ...value, [key]: v })} />
  );
  return (
    <Card>
      <CardHeader title={t("Other data")} sub={t("Logs and daily traffic totals. Traffic totals back billing cycles and are kept at least 62 days.")} />
      <div className="grid gap-4 p-5 sm:grid-cols-3">
        {field("ssh", "SSH logins and failed attempts")}
        {field("traffic", "Daily traffic totals", 62)}
        {field("audit", "Audit log")}
      </div>
    </Card>
  );
}
