import { Link } from "react-router";
import { ArrowDown, ArrowUp, Clock3, Cpu, Loader2, TrendingUp } from "lucide-react";
import type { PublicNode } from "../../lib/api";
import { bytes, date, duration, levelColor, pct, speed, trafficUsed } from "../../lib/format";
import { useNow } from "../../lib/hooks";
import { useI18n } from "../../lib/i18n";
import type { History, LiveNode, NodeStatus } from "../../lib/live";
import { osInfo } from "../../lib/os";
import { Sparkline } from "../Chart";
import { OsLogo } from "../OsLogo";
import { RegionFlag } from "../RegionFlag";
import { Badge, Bar, cx } from "../ui";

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
      <div className="mb-1.5 flex items-baseline justify-between gap-2 text-xs">
        <span className="text-muted">{label}</span>
        <span className="num truncate">
          {detail && <span className="mr-1.5 text-faint">{detail}</span>}
          <span className="font-medium">{value.toFixed(1)}%</span>
        </span>
      </div>
      <Bar value={value} color={levelColor(value)} className="h-2" />
    </div>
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

export function NodeCard({
  node,
  live,
  history,
  status,
  onPing,
}: {
  node: PublicNode;
  live?: LiveNode;
  history?: History;
  status: NodeStatus;
  /** Opens the latency chart; no button when absent. */
  onPing?: () => void;
}) {
  const { t } = useI18n();
  const r = live?.online ? live.r : undefined;
  const os = osInfo(node.os);
  const traffic = nodeTraffic(node, live);
  const limit = node.traffic_limit ?? 0;
  const off = status === "offline";
  return (
    <div
      className={cx(
        "group relative flex h-full flex-col rounded-2xl border border-line bg-panel p-5 transition-[border-color,box-shadow,transform] duration-200 hover:-translate-y-0.5 hover:border-faint/60 hover:shadow-lg",
        off && "bg-panel/60",
      )}
    >
      <Link to={`/node/${node.uuid}`} className="absolute inset-0 rounded-2xl" aria-label={node.name} />

      <div className="flex items-start gap-3">
        <div className="pt-1">
          <RegionFlag code={node.region} size="md" fallback />
        </div>
        <div className="min-w-0 flex-1">
          <h3 className={cx("truncate text-base font-semibold tracking-tight", off && "text-muted")}>{node.name}</h3>
          {(node.tags.length > 0 || node.price || node.expired_at || node.hidden) && (
            <div className="mt-1.5 flex flex-wrap gap-1">
              {node.hidden && <Badge>{t("Hidden")}</Badge>}
              <PriceBadge node={node} />
              <ExpiryBadge node={node} />
              {node.tags.map((tag) => (
                <Badge key={tag}>{tag}</Badge>
              ))}
            </div>
          )}
        </div>
        <div className="relative z-10 flex shrink-0 items-center gap-1">
          {onPing && (
            <button
              type="button"
              onClick={onPing}
              title={t("Latency")}
              className="inline-flex size-7 items-center justify-center rounded-md text-faint transition-colors hover:bg-panel-2 hover:text-fg"
            >
              <TrendingUp className="size-4" />
            </button>
          )}
          <StatusBadge status={status} />
        </div>
      </div>

      <div className="mt-4 flex items-center gap-2 border-t border-line pt-3.5 text-xs">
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
          <div className="mt-4 space-y-3">
            <Meter label="CPU" value={r.cpu} detail={node.cpu_cores ? t("{n} cores", { n: node.cpu_cores }) : undefined} />
            <Meter label={t("Memory")} value={pct(r.mem, r.mem_total)} detail={`${bytes(r.mem)} / ${bytes(r.mem_total)}`} />
            <Meter label={t("Disk")} value={pct(r.disk, r.disk_total)} detail={`${bytes(r.disk)} / ${bytes(r.disk_total)}`} />
            {limit > 0 && <Meter label={t("Quota")} value={pct(traffic.used, limit)} detail={`${bytes(traffic.used)} / ${bytes(limit, 0)}`} />}
          </div>
          <div className="mt-3 -mx-1">
            <Sparkline values={history?.cpu ?? []} color="var(--accent)" height={26} max={100} />
          </div>
          <div className="mt-2 space-y-1.5 border-t border-line pt-3">
            <Stat label={t("Network")}>
              <span className="inline-flex items-center gap-0.5">
                <ArrowUp className="size-3 text-info" />
                {speed(r.tx)}
              </span>
              <span className="ml-2 inline-flex items-center gap-0.5">
                <ArrowDown className="size-3 text-ok" />
                {speed(r.rx)}
              </span>
            </Stat>
            <Stat label={<span title={traffic.since ? t("Since {date}", { date: date(traffic.since) }) : undefined}>{traffic.periodic ? t("Traffic this cycle") : t("Traffic")}</span>}>
              <span className="inline-flex items-center gap-0.5">
                <ArrowUp className="size-3 text-info" />
                {bytes(traffic.tx)}
              </span>
              <span className="ml-2 inline-flex items-center gap-0.5">
                <ArrowDown className="size-3 text-ok" />
                {bytes(traffic.rx)}
              </span>
            </Stat>
            <Stat label={t("Load")}>
              <span className="inline-flex items-center gap-1">
                <Cpu className="size-3 text-faint" />
                {r.load.map((l) => l.toFixed(2)).join(" · ")}
              </span>
            </Stat>
            <Stat label={t("Uptime")}>
              <span className="inline-flex items-center gap-1">
                <Clock3 className="size-3 text-faint" />
                {duration(r.uptime)}
              </span>
            </Stat>
          </div>
        </>
      ) : (
        <div className="mt-4 flex min-h-[176px] flex-1 items-center justify-center rounded-xl border border-dashed border-line">
          <StatusNote live={live} status={status} />
        </div>
      )}
    </div>
  );
}
