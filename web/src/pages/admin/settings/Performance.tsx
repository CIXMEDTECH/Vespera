import type { ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../../../lib/api";
import { bytes, duration } from "../../../lib/format";
import { useI18n } from "../../../lib/i18n";
import { Card, CardHeader, Spinner, cx } from "../../../components/ui";
import { PageHeader } from "../AdminLayout";

interface Pool {
  size: number;
  idle: number;
  busy: number;
  max: number;
}
interface Queue {
  len: number;
  max: number;
}
interface Summary {
  ts: number;
  uptime_s: number;
  process: { rss: number | null; virt: number | null; fds: number | null; threads: number; os: string; arch: string };
  runtime: { workers: number; tasks: number; queued: number };
  db: { meta: Pool; mon: Pool | null; mon_kind: string };
  hub: { nodes: number; online: number; agents: number; browsers: number };
  queues: { writer: Queue; alerts: Queue; geoip: Queue };
  plugins: { id: string; memory: number; dropped_events: number }[];
}

/** Performance: what the panel's own process is doing right now. */
export default function Performance() {
  const { t } = useI18n();
  const q = useQuery({ queryKey: ["perf"], queryFn: () => api.get<Summary>("/api/admin/perf/summary"), refetchInterval: 5000 });
  const s = q.data;
  return (
    <>
      <PageHeader title={t("Performance")} sub={t("What the panel's own process is doing right now.")} />
      {!s ? (
        <div className="flex justify-center py-20">
          <Spinner />
        </div>
      ) : (
        <div className="space-y-4">
          <div className="grid grid-cols-2 gap-4 lg:grid-cols-4">
            <Tile label={t("Memory")} value={s.process.rss === null ? "–" : bytes(s.process.rss)} sub={s.process.rss === null ? t("Not reported on {os}", { os: s.process.os }) : t("resident")} />
            <Tile label={t("Tasks")} value={s.runtime.tasks} sub={t("{n} worker threads", { n: s.runtime.workers })} warn={s.runtime.queued > 100} />
            <Tile label={t("Connections")} value={s.hub.agents + s.hub.browsers} sub={t("{agents} agents · {browsers} browsers", { agents: s.hub.agents, browsers: s.hub.browsers })} />
            <Tile label={t("Panel uptime")} value={duration(s.uptime_s, true)} sub={`${s.process.os} · ${s.process.arch}`} />
          </div>
          <div className="grid gap-4 lg:grid-cols-2">
            <Card>
              <CardHeader title={t("Queues")} sub={t("Work waiting its turn. These stay near zero on a healthy panel.")} />
              <div className="space-y-3 p-5">
                <Meter label={t("Database writes")} q={s.queues.writer} />
                <Meter label={t("Events for notifications")} q={s.queues.alerts} />
                <Meter label={t("GeoIP lookups")} q={s.queues.geoip} />
                <Meter label={t("Runtime queue")} q={{ len: s.runtime.queued, max: 1000 }} />
              </div>
            </Card>
            <Card>
              <CardHeader title={t("Database connections")} sub={t("Busy connections of each pool. A pool that stays full makes requests wait.")} />
              <div className="space-y-3 p-5">
                <Meter label={t("Settings and nodes (SQLite)")} q={{ len: s.db.meta.busy, max: s.db.meta.max }} />
                {s.db.mon && <Meter label={`${t("Monitoring data")} (${s.db.mon_kind === "postgres" ? "PostgreSQL" : "SQLite"})`} q={{ len: s.db.mon.busy, max: s.db.mon.max }} />}
                <dl className="num grid grid-cols-2 gap-x-6 gap-y-1.5 pt-1 text-xs text-muted">
                  <Stat k={t("Nodes online")} v={`${s.hub.online} / ${s.hub.nodes}`} />
                  <Stat k={t("Open files")} v={s.process.fds ?? "–"} />
                  <Stat k={t("Virtual memory")} v={s.process.virt === null ? "–" : bytes(s.process.virt)} />
                  <Stat k={t("CPU threads")} v={s.process.threads} />
                </dl>
              </div>
            </Card>
          </div>
          {s.plugins.length > 0 && (
            <Card>
              <CardHeader title={t("Plugins")} sub={t("Memory used by each running plugin.")} />
              <dl className="num divide-y divide-line text-sm">
                {s.plugins.map((p) => (
                  <div key={p.id} className="flex items-center gap-3 px-5 py-2.5">
                    <dt className="min-w-0 flex-1 truncate font-mono text-xs">{p.id}</dt>
                    {p.dropped_events > 0 && <span className="text-xs text-warn">{t("{n} events dropped", { n: p.dropped_events })}</span>}
                    <dd>{bytes(p.memory)}</dd>
                  </div>
                ))}
              </dl>
            </Card>
          )}
        </div>
      )}
    </>
  );
}

function Tile({ label, value, sub, warn }: { label: string; value: ReactNode; sub?: ReactNode; warn?: boolean }) {
  return (
    <Card className="px-5 py-4">
      <div className="text-xs text-muted">{label}</div>
      <div className={cx("num mt-1 text-2xl font-semibold tracking-tight", warn && "text-warn")}>{value}</div>
      {sub && <div className="mt-0.5 truncate text-[11px] text-faint">{sub}</div>}
    </Card>
  );
}

function Stat({ k, v }: { k: string; v: ReactNode }) {
  return (
    <div className="flex justify-between gap-2">
      <dt>{k}</dt>
      <dd className="text-fg">{v}</dd>
    </div>
  );
}

/** How full a bounded queue or pool is. */
function Meter({ label, q }: { label: string; q: Queue }) {
  const share = q.max ? Math.min(1, q.len / q.max) : 0;
  const tone = share >= 0.8 ? "bg-bad" : share >= 0.4 ? "bg-warn" : "bg-ok";
  return (
    <div>
      <div className="flex items-baseline justify-between gap-3 text-sm">
        <span className="min-w-0 truncate">{label}</span>
        <span className="num shrink-0 text-xs text-muted">
          {q.len} / {q.max}
        </span>
      </div>
      <div className="mt-1.5 h-1.5 overflow-hidden rounded-full bg-panel-2">
        <div className={cx("h-full rounded-full transition-[width] duration-300", tone)} style={{ width: `${Math.max(share * 100, q.len > 0 ? 2 : 0)}%` }} />
      </div>
    </div>
  );
}
