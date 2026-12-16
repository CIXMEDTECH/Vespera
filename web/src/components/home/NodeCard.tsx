import { memo, useMemo } from "react";
import { Link } from "react-router";
import { ArrowDown, ArrowUp, Clock3, Cpu, Loader2, TrendingUp } from "lucide-react";
import { CARD_BARS, CARD_METRICS_DEFAULT, CARD_ROWS, type CardChart, type CardMetric, type CardSpark, type PublicNode } from "../../lib/api";
import { bytes, date, duration, levelColor, pct, speed, trafficUsed } from "../../lib/format";
import { useNow } from "../../lib/hooks";
import { useI18n } from "../../lib/i18n";
import type { History, LiveNode, NodeStatus } from "../../lib/live";
import { osInfo } from "../../lib/os";
import { loadScale, NET_SCALE, type SparkScale } from "../../lib/sparkScale";
import { Sparkline } from "../Sparkline";
import { OsLogo } from "../OsLogo";
import { RegionFlag } from "../RegionFlag";
import { Badge, Bar, cx } from "../ui";

/** English labels for the card settings. */
export const CARD_METRIC_LABELS: Record<CardMetric, string> = {
  cpu: "CPU",
  mem: "Memory",
  disk: "Disk",
  swap: "Swap",
  spark: "Trend line",
  net: "Network",
  traffic: "Traffic",
  load: "Load",
  uptime: "Uptime",
  conns: "Connections",
  procs: "Processes",
};

/** English labels of what the trend line can plot. */
export const CARD_SPARK_LABELS: Record<CardSpark, string> = {
  cpu: "CPU",
  mem: "Memory",
  disk: "Disk",
  net: "Network",
  load: "Load",
};

/** English labels of the charts the card button can open. */
export const CARD_CHART_LABELS: Record<CardChart, string> = {
  ping: "Latency",
  cpu: "CPU",
  mem: "Memory",
  net: "Network",
  load: "Load",
  conns: "Connections",
  disk: "Disk",
};

const NO_HISTORY: History = { cpu: [], mem: [], disk: [], load: [], rx: [], tx: [] };

/** A trend line on a fixed scale. Taller than a plain one: the scale spans far more than one node uses. */
function ScaledLine({ values, scale, color, mark }: { values: number[]; scale: SparkScale; color: string; mark?: boolean }) {
  const heights = useMemo(() => values.map((v) => scale.at(v)), [values, scale]);
  return <Sparkline values={heights} color={color} height={36} max={1} mark={mark ? scale.at(scale.mark) : undefined} />;
}

/** Recent values of the chosen metric, from the live feed. Every card uses the same scale. */
function Trend({ history, kind, cores }: { history?: History; kind: CardSpark; cores: number }) {
  const { t } = useI18n();
  const h = history ?? NO_HISTORY;
  const load = useMemo(() => loadScale(cores), [cores]);
  // Percentages need no legend; the other scales say what their reference line stands for.
  const mark = kind === "net" ? speed(NET_SCALE.mark) : kind === "load" ? t("{n} cores", { n: load.mark }) : undefined;
  return (
    <>
      <div className="mb-1 flex items-center justify-between gap-2 text-[10px] leading-none text-faint">
        <span>{t(CARD_SPARK_LABELS[kind])}</span>
        {mark && (
          <span className="num inline-flex items-center gap-1">
            <span className="w-3 border-t border-dashed border-current opacity-70" aria-hidden />
            {mark}
          </span>
        )}
      </div>
      <div className="relative -mx-1">
        {kind === "net" ? (
          <>
            <div className="absolute inset-0">
              <ScaledLine values={h.tx} scale={NET_SCALE} color="var(--spark-tx)" />
            </div>
            <ScaledLine values={h.rx} scale={NET_SCALE} color="var(--spark-rx)" mark />
          </>
        ) : kind === "load" ? (
          <ScaledLine values={h.load} scale={load} color="var(--spark-load)" mark />
        ) : (
          <Sparkline values={h[kind]} color={`var(--spark-${kind})`} height={24} max={100} />
        )}
      </div>
    </>
  );
}

/** Traffic to show for a node: the current period when visible, else the since-boot counters. */
export function nodeTraffic(node: PublicNode, live?: LiveNode) {
  if (live?.cycle_rx !== undefined) {
    const rx = live.cycle_rx ?? 0;
    const tx = live.cycle_tx ?? 0;
    return { rx, tx, used: trafficUsed(node.traffic_limit_type ?? "sum", rx, tx), since: live.period_at, periodic: (node.traffic_reset ?? "none") !== "none" };
  }
  const r = live?.online ? live.r : undefined;
  const rx = r?.rx_total ?? 0;
  const tx = r?.tx_total ?? 0;
  return { rx, tx, used: rx + tx, since: undefined, periodic: false };
}

/** What to show instead of metrics for a node that is not reporting. */
export function StatusNote({ live, status }: { live?: LiveNode; status: NodeStatus }) {
  const { t } = useI18n();
  const now = useNow(10_000);
  if (status === "syncing")
    return (
      <span className="inline-flex items-center gap-1.5 text-xs text-info">
        <Loader2 className="size-3.5 animate-spin" />
        {t("Connecting…")}
      </span>
    );
  if (status === "waiting")
    return (
      <span className="inline-flex items-center gap-1.5 text-xs text-warn">
        <Loader2 className="size-3.5 animate-spin" />
        {t("Waiting for the agent to report…")}
      </span>
    );
  if (!live || !live.since) return <span className="text-xs text-faint">{t("Never connected")}</span>;
  return (
    <span className="text-xs text-faint">
      {t("Offline")} · {duration(now - live.since, true)}
    </span>
  );
}

export function StatusBadge({ status }: { status: NodeStatus }) {
  const { t } = useI18n();
  if (status === "online") return <Badge tone="ok">{t("Online")}</Badge>;
  if (status === "offline") return <Badge>{t("Offline")}</Badge>;
  return <Badge tone={status === "waiting" ? "warn" : "info"}>{status === "waiting" ? t("Waiting") : t("Connecting")}</Badge>;
}

export function ExpiryBadge({ node }: { node: PublicNode }) {
  const { t } = useI18n();
  if (!node.expired_at) return null;
  const days = Math.ceil((node.expired_at - Date.now() / 1000) / 86400);
  if (days < 0) return <Badge tone="bad">{t("Expired")}</Badge>;
  return <Badge tone={days <= 7 ? "warn" : "neutral"}>{t("{n}d left", { n: days })}</Badge>;
}

function PriceBadge({ node }: { node: PublicNode }) {
  const { t } = useI18n();
  if (!node.price || node.price <= 0) return null;
  const cycle = node.billing_cycle ?? 30;
  const per =
    cycle >= 360 ? t("/yr") : cycle >= 170 && cycle <= 190 ? t("/half yr") : cycle >= 85 && cycle <= 95 ? t("/qtr") : cycle >= 28 && cycle <= 31 ? t("/mo") : `/${cycle}d`;
  return (
    <Badge tone="accent">
      {node.currency ?? "$"}
      {node.price}
      {per}
    </Badge>
  );
}

function Meter({ label, value, detail }: { label: string; value: number; detail?: string }) {
  return (
    <div>
      <div className="mb-1 flex items-baseline justify-between gap-2 text-xs">
        <span className="text-muted">{label}</span>
        <span className="num truncate">
          {detail && <span className="mr-1.5 text-faint">{detail}</span>}
          <span className="font-medium">{value.toFixed(1)}%</span>
        </span>
      </div>
      <Bar value={value} color={levelColor(value)} className="h-1.5" />
    </div>
  );
}

function UpDown({ up, down }: { up: string; down: string }) {
  return (
    <>
      <span className="inline-flex items-center gap-0.5">
        <ArrowUp className="size-3 text-info" />
        {up}
      </span>
      <span className="ml-2 inline-flex items-center gap-0.5">
        <ArrowDown className="size-3 text-ok" />
        {down}
      </span>
    </>
  );
}

function Stat({ label, children }: { label: React.ReactNode; children: React.ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-2 text-xs">
      <span className="shrink-0 text-muted">{label}</span>
      <span className="num truncate text-right">{children}</span>
    </div>
  );
}

/** Re-renders only when its own node's data changed: the page above does every second. */
export const NodeCard = memo(function NodeCard({
  node,
  live,
  history,
  status,
  metrics = CARD_METRICS_DEFAULT,
  spark = "cpu",
  chart = "ping",
  onChart,
}: {
  node: PublicNode;
  live?: LiveNode;
  history?: History;
  status: NodeStatus;
  /** Items to show; see the card settings under Appearance. */
  metrics?: CardMetric[];
  /** What the trend line plots. */
  spark?: CardSpark;
  /** The chart the button opens first. */
  chart?: CardChart;
  /** Opens the node's charts; no button when absent. */
  onChart?: (node: PublicNode) => void;
}) {
  const { t } = useI18n();
  const r = live?.online ? live.r : undefined;
  const os = osInfo(node.os);
  const traffic = nodeTraffic(node, live);
  const limit = node.traffic_limit ?? 0;
  const off = status === "offline";
  const show = new Set(metrics);
  const bars = CARD_BARS.filter((m) => show.has(m));
  const rows = CARD_ROWS.filter((m) => show.has(m));
  return (
    <div
      className={cx(
        "node-card group relative flex h-full flex-col rounded-2xl border border-line bg-panel p-4 transition-[border-color,box-shadow,transform] duration-200 hover:-translate-y-0.5 hover:border-faint/60 hover:shadow-lg",
        off && "bg-panel/60",
      )}
    >
      <Link to={`/node/${node.uuid}`} className="absolute inset-0 rounded-2xl" aria-label={node.name} />

      <div className="flex items-start gap-3">
        <div className="pt-0.5">
          <RegionFlag code={node.region} size="md" fallback />
        </div>
        <div className="min-w-0 flex-1">
          <h3 className={cx("node-card-title truncate text-base font-semibold tracking-tight", off && "text-muted")}>{node.name}</h3>
          {(node.tags.length > 0 || node.price || node.expired_at || node.hidden) && (
            <div className="mt-1 flex flex-wrap gap-1">
              {node.hidden && <Badge>{t("Hidden")}</Badge>}
              <PriceBadge node={node} />
              <ExpiryBadge node={node} />
              {node.tags.map((tag) => (
                <Badge key={tag}>{tag}</Badge>
              ))}
            </div>
          )}
        </div>
        <div className="relative z-10 flex shrink-0 items-center gap-2">
          {onChart && (
            <button
              type="button"
              onClick={() => onChart(node)}
              title={t(CARD_CHART_LABELS[chart])}
              aria-label={t(CARD_CHART_LABELS[chart])}
              className="ui-icon-btn inline-flex size-8 items-center justify-center rounded-full text-faint transition-colors hover:bg-panel-2 hover:text-fg"
            >
              <TrendingUp className="size-4" />
            </button>
          )}
          <StatusBadge status={status} />
        </div>
      </div>

      <div className="node-card-os mt-3 flex items-center gap-2 border-t border-line pt-3 text-xs">
        <OsLogo os={node.os} className={cx(off && "opacity-60")} />
        <span className="truncate text-fg">
          {os.name}
          {os.version && ` ${os.version}`}
        </span>
        <span className="text-faint">/ {node.arch || "—"}</span>
        {node.virtualization && <span className="ml-auto truncate text-faint">{node.virtualization}</span>}
      </div>

      {r ? (
        <>
          {bars.length > 0 && (
            <div className="mt-3 space-y-2.5">
              {show.has("cpu") && <Meter label="CPU" value={r.cpu} detail={node.cpu_cores ? t("{n} cores", { n: node.cpu_cores }) : undefined} />}
              {show.has("mem") && <Meter label={t("Memory")} value={pct(r.mem, r.mem_total)} detail={`${bytes(r.mem)} / ${bytes(r.mem_total)}`} />}
              {show.has("disk") && <Meter label={t("Disk")} value={pct(r.disk, r.disk_total)} detail={`${bytes(r.disk)} / ${bytes(r.disk_total)}`} />}
              {show.has("swap") && r.swap_total > 0 && (
                <Meter label={t("Swap")} value={pct(r.swap, r.swap_total)} detail={`${bytes(r.swap)} / ${bytes(r.swap_total)}`} />
              )}
              {limit > 0 && <Meter label={t("Quota")} value={pct(traffic.used, limit)} detail={`${bytes(traffic.used)} / ${bytes(limit, 0)}`} />}
            </div>
          )}
          {show.has("spark") && (
            <div className="mt-3">
              <Trend history={history} kind={spark} cores={node.cpu_cores} />
            </div>
          )}
          {rows.length > 0 && (
            <div className={cx("space-y-1.5 border-t border-line pt-2.5", show.has("spark") ? "mt-1.5" : "mt-3")}>
              {show.has("net") && (
                <Stat label={t("Network")}>
                  <UpDown up={speed(r.tx)} down={speed(r.rx)} />
                </Stat>
              )}
              {show.has("traffic") && (
                <Stat
                  label={<span title={traffic.since ? t("Since {date}", { date: date(traffic.since) }) : undefined}>{traffic.periodic ? t("Traffic this cycle") : t("Traffic")}</span>}
                >
                  <UpDown up={bytes(traffic.tx)} down={bytes(traffic.rx)} />
                </Stat>
              )}
              {show.has("load") && (
                <Stat label={t("Load")}>
                  <span className="inline-flex items-center gap-1">
                    <Cpu className="size-3 text-faint" />
                    {r.load.map((l) => l.toFixed(2)).join(" · ")}
                  </span>
                </Stat>
              )}
              {show.has("uptime") && (
                <Stat label={t("Uptime")}>
                  <span className="inline-flex items-center gap-1">
                    <Clock3 className="size-3 text-faint" />
                    {duration(r.uptime)}
                  </span>
                </Stat>
              )}
              {show.has("conns") && <Stat label={t("Connections")}>{`TCP ${r.tcp} · UDP ${r.udp}`}</Stat>}
              {show.has("procs") && <Stat label={t("Processes")}>{r.procs}</Stat>}
            </div>
          )}
        </>
      ) : (
        <div className="mt-3 flex min-h-[148px] flex-1 items-center justify-center rounded-xl border border-dashed border-line">
          <StatusNote live={live} status={status} />
        </div>
      )}
    </div>
  );
});
