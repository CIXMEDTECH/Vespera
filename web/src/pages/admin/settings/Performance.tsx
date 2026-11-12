import { useEffect, useState, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Download, Flame } from "lucide-react";
import { api } from "../../../lib/api";
import { bytes, duration } from "../../../lib/format";
import { useI18n } from "../../../lib/i18n";
import { Button, Card, CardHeader, Spinner, cx, errorText, useToast } from "../../../components/ui";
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
  cpu_profile: { available: boolean; reason: string | null; busy: boolean; min_s: number; max_s: number; default_s: number };
}

/** Performance: what the panel's process is doing, and CPU profiles on request. */
export default function Performance() {
  const { t } = useI18n();
  const q = useQuery({ queryKey: ["perf"], queryFn: () => api.get<Summary>("/api/admin/perf/summary"), refetchInterval: 5000 });
  const s = q.data;
  return (
    <>
      <PageHeader title={t("Performance")} sub={t("What the panel's own process is doing right now, and where its CPU time goes.")} />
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
          <Profiler p={s.cpu_profile} />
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

/** Hand a file to the browser's downloads. */
function save(blob: Blob, name: string) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function Profiler({ p }: { p: Summary["cpu_profile"] }) {
  const { t } = useI18n();
  const toast = useToast();
  const [seconds, setSeconds] = useState(p.default_s);
  const [running, setRunning] = useState<"flamegraph" | "pprof" | null>(null);
  const [left, setLeft] = useState(0);
  const qc = useQueryClient();
  /** The flame graph's SVG source. */
  const [svg, setSvg] = useState<string | null>(null);
  useEffect(() => {
    if (!running) return;
    const end = Date.now() + seconds * 1000;
    setLeft(seconds);
    const id = window.setInterval(() => setLeft(Math.max(0, Math.ceil((end - Date.now()) / 1000))), 250);
    return () => window.clearInterval(id);
  }, [running, seconds]);

  const run = async (format: "flamegraph" | "pprof") => {
    setRunning(format);
    try {
      const res = await fetch(`/api/admin/perf/cpu?seconds=${seconds}&format=${format}`, { method: "POST", credentials: "same-origin" });
      if (!res.ok) throw new Error((await res.json().catch(() => ({}))).error ?? res.statusText);
      if (format === "flamegraph") setSvg(await res.text());
      else save(await res.blob(), "vespera-cpu.pb.gz");
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setRunning(null);
      qc.invalidateQueries({ queryKey: ["perf"] });
    }
  };

  return (
    <Card>
      <CardHeader
        title={t("CPU profile")}
        sub={t("Samples the whole process {hz} times a second for a while, then shows where the time went. Sampling costs little, but take it while the panel is doing what you want to look at.", { hz: 99 })}
      />
      {!p.available ? (
        <div className="px-5 py-8 text-center text-sm text-faint">{t("CPU profiles are not available in this build.")}</div>
      ) : (
        <div className="space-y-4 p-5">
          <div className="flex flex-wrap items-center gap-x-4 gap-y-3">
            <label className="flex min-w-56 flex-1 items-center gap-3 text-sm">
              <span className="shrink-0 text-muted">{t("Length")}</span>
              <input
                type="range"
                min={p.min_s}
                max={p.max_s}
                value={seconds}
                disabled={!!running}
                onChange={(e) => setSeconds(Number(e.target.value))}
                className="min-w-0 flex-1 accent-(--accent)"
              />
              <span className="num w-10 shrink-0 text-right">{t("{n}s", { n: seconds })}</span>
            </label>
            <Button variant="primary" loading={running === "flamegraph"} disabled={!!running || p.busy} onClick={() => run("flamegraph")}>
              <Flame className="size-4" />
              {running === "flamegraph" ? t("Sampling… {n}s", { n: left }) : t("Flame graph")}
            </Button>
            <Button loading={running === "pprof"} disabled={!!running || p.busy} onClick={() => run("pprof")}>
              <Download className="size-4" />
              {running === "pprof" ? t("Sampling… {n}s", { n: left }) : t("Download pprof")}
            </Button>
          </div>
          {p.busy && !running && <p className="text-xs text-warn">{t("Another profile is being taken right now.")}</p>}
          {svg ? (
            <div className="overflow-hidden rounded-lg border border-line bg-white">
              {/* The SVG scripts its own zoom and search; sandboxed, it cannot reach the panel. */}
              <iframe
                title={t("Flame graph")}
                // As a document of its own, so the graph's script sizes it to the frame.
                src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`}
                sandbox="allow-scripts"
                className="block h-[70vh] w-full"
              />
            </div>
          ) : (
            <p className="text-xs text-faint">
              {t("The flame graph opens here: wider means more CPU time, and a click zooms in. The pprof file is for `go tool pprof`, Speedscope or Pyroscope.")}
            </p>
          )}
          {svg && (
            <button
              type="button"
              onClick={() => save(new Blob([svg], { type: "image/svg+xml" }), "vespera-cpu.svg")}
              className="inline-flex items-center gap-1.5 text-xs text-muted hover:text-fg"
            >
              <Download className="size-3.5" />
              {t("Save the flame graph")}
            </button>
          )}
        </div>
      )}
    </Card>
  );
}
