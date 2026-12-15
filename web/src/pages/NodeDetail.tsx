import { useState } from "react";
import { Link, useParams } from "react-router";
import { ArrowLeft, Loader2 } from "lucide-react";
import { bytes, date, duration, pct, speed, trafficUsed } from "../lib/format";
import { osLabel } from "../lib/os";
import { OsLogo } from "../components/OsLogo";
import { NodeReportLink } from "../components/NodeReportLink";
import { useNow, usePublicNodes } from "../lib/hooks";
import { useI18n } from "../lib/i18n";
import { nodeStatus, useLive } from "../lib/live";
import { usePingTest } from "../lib/pingTest";
import { CARD_CHART_LABELS } from "../components/home/NodeCard";
import { METRIC_KINDS, MetricChart, MetricRangeTabs, useSeries, type MetricRange } from "../components/MetricCharts";
import { PingChart, PingLegend, PingRangeTabs, PingViewOptions, usePing, usePingRange, usePingView } from "../components/PingChart";
import { PingTestButton, PingTestPanel } from "../components/PingTestResults";
import { RegionFlag } from "../components/RegionFlag";
import { SiteFooter, TopBar } from "../components/TopBar";
import { Badge, Bar, Card, CardHeader, Empty, PageIn, Skeleton, StatusDot } from "../components/ui";

export default function NodeDetail() {
  const { uuid = "" } = useParams();
  const { t } = useI18n();
  const nodes = usePublicNodes();
  const live = useLive();
  const node = nodes.data?.find((n) => n.uuid === uuid);
  const l = live.nodes[uuid];
  const r = l?.online ? l.r : undefined;
  const [range, setRange] = useState<MetricRange>("live");
  const now = useNow(5000);
  const status = nodeStatus(live, uuid, now);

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
        <div className="flex flex-wrap items-center justify-between gap-2">
          <Link
            to="/"
            className="back-link ui-btn ui-btn-secondary inline-flex h-8 items-center gap-2 rounded-full border border-line bg-panel px-3 text-xs font-medium text-muted hover:text-fg"
          >
            <ArrowLeft className="size-3.5" />
            {t("Back")}
          </Link>
          <NodeReportLink uuid={uuid} />
        </div>
        <div className="mt-3 flex flex-wrap items-center gap-2.5">
          <StatusDot state={status} />
          <RegionFlag code={node.region} size="md" withCode fallback />
          <h1 className="page-title text-xl font-semibold tracking-tight">{node.name}</h1>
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
          <h2 className="page-subtitle text-sm font-semibold">{t("Overview")}</h2>
          <MetricRangeTabs range={range} onChange={setRange} />
        </div>
        <Charts uuid={uuid} range={range} memTotal={r?.mem_total ?? node.mem_total} />
        <PingCharts uuid={uuid} />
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

function ChartCard({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <Card>
      <CardHeader title={title} />
      <div className="px-3 pt-2 pb-1">{children}</div>
    </Card>
  );
}

function Charts({ uuid, range, memTotal }: { uuid: string; range: MetricRange; memTotal: number }) {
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
  return (
    <div className="mt-3 grid gap-3 lg:grid-cols-2">
      {METRIC_KINDS.map((kind) => (
        <ChartCard key={kind} title={t(CARD_CHART_LABELS[kind])}>
          <MetricChart kind={kind} data={data} range={range} memTotal={memTotal} />
        </ChartCard>
      ))}
    </div>
  );
}

function PingCharts({ uuid }: { uuid: string }) {
  const { t } = useI18n();
  const r = usePingRange();
  const d = usePing(uuid, r.range).data;
  const view = usePingView();
  const test = usePingTest();
  // Nodes without any ping task get no card at all.
  if (d && d.tasks.length === 0) return null;
  return (
    <Card className="mt-3">
      <CardHeader
        title={t("Latency")}
        right={
          <div className="flex flex-wrap items-center justify-end gap-2">
            {!!d?.tasks.length && <PingTestButton uuid={uuid} test={test} />}
            <PingRangeTabs {...r} />
          </div>
        }
      />
      <PingTestPanel test={test} className="mx-5 mt-3" />
      {d && d.ts.length > 0 && (
        <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2 px-5 pt-3">
          <PingLegend data={d} />
          <PingViewOptions {...view} />
        </div>
      )}
      <div className="px-3 pt-2 pb-1">
        <PingChart data={d} connect={view.connect} smooth={view.smooth} />
      </div>
    </Card>
  );
}
