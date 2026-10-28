import { useEffect, useMemo, useRef, useState } from "react";
import { Link, useParams } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { ArrowLeft, Loader2 } from "lucide-react";
import { api, type MetricSeries, type PingResponse } from "../lib/api";
import { bytes, date, duration, pct, speed, trafficUsed } from "../lib/format";
import { osLabel } from "../lib/os";
import { OsLogo } from "../components/OsLogo";
import { useNow, usePublicNodes, useSite } from "../lib/hooks";
import { useI18n } from "../lib/i18n";
import { nodeStatus, useLive } from "../lib/live";
import { PALETTE, TimeChart } from "../components/Chart";
import { RegionFlag } from "../components/RegionFlag";
import { SiteFooter, TopBar } from "../components/TopBar";
import { Badge, Bar, Card, CardHeader, Empty, PageIn, Skeleton, StatusDot, Tabs } from "../components/ui";

type Range = "live" | "1h" | "6h" | "24h" | "7d" | "30d";

const RANGE_DAYS: Record<Range, number> = { live: 0, "1h": 0, "6h": 0, "24h": 1, "7d": 7, "30d": 30 };

export default function NodeDetail() {
  const { uuid = "" } = useParams();
  const { t } = useI18n();
  const nodes = usePublicNodes();
  const live = useLive();
  const node = nodes.data?.find((n) => n.uuid === uuid);
  const l = live.nodes[uuid];
  const r = l?.online ? l.r : undefined;
  const [range, setRange] = useState<Range>("live");
  const now = useNow(5000);
  const status = nodeStatus(live, uuid, now);
  const historyDays = useSite().data?.history_days ?? 400;

  if (nodes.isLoading)
    return (
      <div className="min-h-screen">
        <TopBar />
        <main className="mx-auto max-w-7xl px-4 pt-5 pb-16 sm:px-6">
          <Skeleton className="h-3 w-12" />
          <Skeleton className="mt-4 h-6 w-64" />
          <div className="mt-5 grid gap-3 lg:grid-cols-3">
            <Skeleton className="h-48 lg:col-span-2" />
            <Skeleton className="h-48" />
          </div>
        </main>
      </div>
    );

  if (!node)
    return (
      <div className="min-h-screen">
        <TopBar />
        <Empty title="404" />
      </div>
    );

  const hasCycle = l?.cycle_rx !== undefined;
  const limit = node.traffic_limit ?? 0;
  const used = trafficUsed(node.traffic_limit_type ?? "sum", l?.cycle_rx ?? 0, l?.cycle_tx ?? 0);
  const info: [string, React.ReactNode][] = [
    ["CPU", `${node.cpu_name || "–"}${node.cpu_cores ? ` · ${node.cpu_cores} ${t("Cores")}` : ""}`],
    [t("System"), node.os || "–"],
    [t("Kernel"), node.kernel || "–"],
    [t("Arch"), node.arch || "–"],
    [t("Virtualization"), node.virtualization || "–"],
    [t("Memory"), r ? `${bytes(r.mem)} / ${bytes(node.mem_total)}` : bytes(node.mem_total)],
    [t("Swap"), r ? `${bytes(r.swap)} / ${bytes(node.swap_total)}` : bytes(node.swap_total)],
    [t("Disk"), r ? `${bytes(r.disk)} / ${bytes(r.disk_total)}` : bytes(node.disk_total)],
    [t("Uptime"), r ? duration(r.uptime) : "–"],
    [t("Agent version"), node.agent_version || "–"],
  ];
  if (node.price !== undefined) {
    info.push(
      [t("Expires"), node.expired_at ? date(node.expired_at) : t("No expiry")],
      [t("Price"), node.price > 0 ? `${node.currency}${node.price}${node.billing_cycle ? ` / ${node.billing_cycle}d` : ""}` : "–"],
    );
  }
  if (node.ipv4 || node.ipv6) info.push(["IP", [node.ipv4, node.ipv6].filter(Boolean).join(" · ")]);

  return (
    <div className="min-h-screen">
      <TopBar />
      <PageIn className="mx-auto max-w-7xl px-4 pt-5 pb-16 sm:px-6">
        <Link to="/" className="inline-flex items-center gap-1 text-xs text-muted hover:text-fg">
          <ArrowLeft className="size-3.5" />
          {t("Back")}
        </Link>
        <div className="mt-3 flex flex-wrap items-center gap-2.5">
          <StatusDot state={status} />
          <RegionFlag code={node.region} size="md" withCode fallback />
          <h1 className="text-xl font-semibold tracking-tight">{node.name}</h1>
          <Badge>
            <OsLogo os={node.os} className="size-3" />
            {osLabel(node.os)}
          </Badge>
          {node.group && <Badge tone="info">{node.group}</Badge>}
          {node.tags.map((tag) => (
            <Badge key={tag} tone="accent">
              {tag}
            </Badge>
          ))}
          {status === "syncing" || status === "waiting" ? (
            <span className={`inline-flex items-center gap-1 text-xs ${status === "syncing" ? "text-info" : "text-warn"}`}>
              <Loader2 className="size-3.5 animate-spin" />
              {status === "syncing" ? t("Connecting…") : t("Waiting for the agent to report…")}
            </span>
          ) : status === "offline" && l?.since ? (
            <span className="text-xs text-faint">
              {t("Offline")} · {duration(now - l.since, true)}
            </span>
          ) : null}
        </div>
        {node.public_remark && <p className="mt-2 text-sm text-muted">{node.public_remark}</p>}

        <div className="mt-5 grid gap-3 lg:grid-cols-3">
          <Card className="lg:col-span-2">
            <dl className="grid grid-cols-1 gap-x-6 gap-y-3 p-5 text-sm sm:grid-cols-2">
              {info.map(([k, v]) => (
                <div key={k} className="flex min-w-0 justify-between gap-3 border-b border-line/60 pb-2 sm:block sm:border-0 sm:pb-0">
                  <dt className="text-xs text-muted">{k}</dt>
                  <dd className="num truncate text-right sm:mt-0.5 sm:text-left">{v}</dd>
                </div>
              ))}
            </dl>
          </Card>
          <Card className="p-5">
            {hasCycle ? (
              <>
                <div className="text-xs text-muted">{t("Traffic this cycle")}</div>
                <div className="num mt-1 text-2xl font-semibold tracking-tight">{bytes(used)}</div>
                <div className="num mt-0.5 text-xs text-faint">
                  {limit > 0 ? `/ ${bytes(limit, 0)}` : t("Unlimited")} · ↑ {bytes(l?.cycle_tx ?? 0)} · ↓ {bytes(l?.cycle_rx ?? 0)}
                </div>
                {limit > 0 && <Bar className="mt-3" value={pct(used, limit)} />}
              </>
            ) : (
              <>
                <div className="text-xs text-muted">{t("Total traffic")}</div>
                <div className="num mt-1 text-2xl font-semibold tracking-tight">{r ? bytes(r.rx_total + r.tx_total) : "–"}</div>
                {r && (
                  <div className="num mt-0.5 text-xs text-faint">
                    ↑ {bytes(r.tx_total)} · ↓ {bytes(r.rx_total)}
                  </div>
                )}
              </>
            )}
            {r && (
              <div className="num mt-5 grid grid-cols-2 gap-3 text-sm">
                <Mini label="CPU" value={`${r.cpu.toFixed(1)}%`} />
                <Mini label={t("Load")} value={r.load.map((v) => v.toFixed(2)).join(" ")} />
                <Mini label={`${t("Upload")}`} value={speed(r.tx)} />
                <Mini label={`${t("Download")}`} value={speed(r.rx)} />
                <Mini label="TCP / UDP" value={`${r.tcp} / ${r.udp}`} />
                <Mini label={t("Processes")} value={`${r.procs}`} />
              </div>
            )}
          </Card>
        </div>

        <div className="mt-6 flex items-center justify-between gap-3">
          <h2 className="text-sm font-semibold">{t("Overview")}</h2>
          <Tabs
            value={range}
            onChange={setRange}
            items={(["live", "1h", "6h", "24h", "7d", "30d"] as Range[])
              .filter((v) => RANGE_DAYS[v] <= historyDays)
              .map((v) => ({ value: v, label: v === "live" ? t("Live") : v }))}
          />
        </div>
        <Charts uuid={uuid} range={range} memTotal={r?.mem_total ?? node.mem_total} />
        <PingCharts uuid={uuid} range={range === "live" ? "1h" : range} />
      </PageIn>
      <SiteFooter />
    </div>
  );
}

function Mini({ label, value }: { label: string; value: string }) {
  return (
    <div>
      <div className="text-[11px] text-muted">{label}</div>
      <div className="mt-0.5 truncate">{value}</div>
    </div>
  );
}

function useSeries(uuid: string, range: Range) {
  const live = useLive();
  const q = useQuery({
    queryKey: ["metrics", uuid, range],
    queryFn: () => api.get<MetricSeries>(`/api/public/nodes/${uuid}/metrics?range=${range}`),
    refetchInterval: range === "live" ? false : 60_000,
  });
  // In live mode, append each new realtime frame to the fetched ring.
  const [extra, setExtra] = useState<MetricSeries | null>(null);
  const lastTs = useRef(0);
  useEffect(() => {
    setExtra(null);
    lastTs.current = 0;
  }, [uuid, range, q.dataUpdatedAt]);
  const r = live.nodes[uuid]?.r;
  useEffect(() => {
    if (range !== "live" || !q.data || !r) return;
    const ts = Math.floor(live.ts / 1000);
    const base = q.data.ts[q.data.ts.length - 1] ?? 0;
    if (ts <= base || ts <= lastTs.current) return;
    lastTs.current = ts;
    setExtra((prev) => {
      const e = prev ?? emptySeries();
      const push = <K extends keyof MetricSeries>(k: K, v: number) => (e[k] as number[]).concat(v).slice(-600);
      return {
        res: 0,
        ts: push("ts", ts),
        cpu: push("cpu", r.cpu),
        cpu_max: push("cpu_max", r.cpu),
        mem: push("mem", r.mem),
        swap: push("swap", r.swap),
        disk: push("disk", r.disk),
        net_rx: push("net_rx", r.rx),
        net_tx: push("net_tx", r.tx),
        load1: push("load1", r.load[0]),
        tcp: push("tcp", r.tcp),
        udp: push("udp", r.udp),
        procs: push("procs", r.procs),
      };
    });
  }, [live.ts, r, range, q.data]);

  const data = useMemo(() => {
    if (!q.data) return null;
    if (!extra) return q.data;
    const merged = emptySeries();
    for (const k of Object.keys(merged) as (keyof MetricSeries)[]) {
      if (k === "res") continue;
      (merged[k] as number[]) = [...(q.data[k] as number[]), ...(extra[k] as number[])].slice(-600);
    }
    return merged;
  }, [q.data, extra]);
  return { data, loading: q.isLoading };
}

function emptySeries(): MetricSeries {
  return { res: 0, ts: [], cpu: [], cpu_max: [], mem: [], swap: [], disk: [], net_rx: [], net_tx: [], load1: [], tcp: [], udp: [], procs: [] };
}

function ChartCard({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <Card>
      <CardHeader title={title} />
      <div className="px-3 pt-2 pb-1">{children}</div>
    </Card>
  );
}

function Charts({ uuid, range, memTotal }: { uuid: string; range: Range; memTotal: number }) {
  const { t } = useI18n();
  const { data, loading } = useSeries(uuid, range);
  if (loading || !data)
    return (
      <div className="mt-3 grid gap-3 lg:grid-cols-2">
        {Array.from({ length: 4 }, (_, i) => (
          <Skeleton key={i} className="h-56 rounded-xl" />
        ))}
      </div>
    );
  if (data.ts.length === 0)
    return (
      <Card className="mt-3">
        <Empty title={t("No data yet")} />
      </Card>
    );
  const pctFmt = (v: number) => `${v.toFixed(0)}%`;
  return (
    <div className="mt-3 grid gap-3 lg:grid-cols-2">
      <ChartCard title="CPU">
        <TimeChart
          ts={data.ts}
          yMax={100}
          format={pctFmt}
          series={[
            { label: "CPU", color: "var(--accent)", values: data.cpu, fill: true },
            ...(range !== "live" ? [{ label: "max", color: "var(--warn)", values: data.cpu_max, dash: true }] : []),
          ]}
        />
      </ChartCard>
      <ChartCard title={t("Memory")}>
        <TimeChart
          ts={data.ts}
          yMax={memTotal || undefined}
          format={(v) => bytes(v, 1)}
          series={[
            { label: t("Memory"), color: "var(--info)", values: data.mem, fill: true },
            { label: t("Swap"), color: "var(--bad)", values: data.swap },
          ]}
        />
      </ChartCard>
      <ChartCard title={t("Network")}>
        <TimeChart
          ts={data.ts}
          format={speed}
          series={[
            { label: t("Upload"), color: "var(--info)", values: data.net_tx, fill: true },
            { label: t("Download"), color: "var(--ok)", values: data.net_rx, fill: true },
          ]}
        />
      </ChartCard>
      <ChartCard title={t("Load")}>
        <TimeChart ts={data.ts} format={(v) => v.toFixed(2)} series={[{ label: "load1", color: "#a77bf3", values: data.load1, fill: true }]} />
      </ChartCard>
      <ChartCard title={t("Connections")}>
        <TimeChart
          ts={data.ts}
          format={(v) => v.toFixed(0)}
          series={[
            { label: "TCP", color: "var(--accent)", values: data.tcp },
            { label: "UDP", color: "#2fb9c9", values: data.udp },
          ]}
        />
      </ChartCard>
      <ChartCard title={t("Disk")}>
        <TimeChart ts={data.ts} format={(v) => bytes(v, 1)} series={[{ label: t("Disk"), color: "#d9739e", values: data.disk, fill: true }]} />
      </ChartCard>
    </div>
  );
}

function PingCharts({ uuid, range }: { uuid: string; range: string }) {
  const { t } = useI18n();
  const q = useQuery({
    queryKey: ["ping", uuid, range],
    queryFn: () => api.get<PingResponse>(`/api/public/nodes/${uuid}/ping?range=${range}`),
    refetchInterval: 60_000,
  });
  if (!q.data || q.data.tasks.length === 0) return null;
  const d = q.data;
  const lossAvg = (id: number) => {
    const v = (d.series[id]?.loss ?? []).filter((x): x is number => x != null);
    return v.length ? (v.reduce((a, b) => a + b, 0) / v.length) * 100 : 0;
  };
  return (
    <Card className="mt-3">
      <CardHeader
        title={t("Latency")}
        right={
          <div className="flex flex-wrap justify-end gap-x-3 gap-y-1 text-[11px] text-muted">
            {d.tasks.map((task, i) => (
              <span key={task.id} className="inline-flex items-center gap-1">
                <span className="size-2 rounded-sm" style={{ background: PALETTE[i % PALETTE.length] }} />
                {task.name}
                <span className="text-faint">
                  {t("Packet loss")} {lossAvg(task.id).toFixed(1)}%
                </span>
              </span>
            ))}
          </div>
        }
      />
      <div className="px-3 pt-2 pb-1">
        {d.ts.length === 0 ? (
          <Empty title={t("No data yet")} />
        ) : (
          <TimeChart
            ts={d.ts}
            height={220}
            format={(v) => `${v.toFixed(v < 10 ? 1 : 0)} ms`}
            series={d.tasks.map((task, i) => ({ label: task.name, color: PALETTE[i % PALETTE.length], values: d.series[task.id]?.avg ?? [] }))}
          />
        )}
      </div>
    </Card>
  );
}
