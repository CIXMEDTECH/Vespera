import { useMemo, useState } from "react";
import { Link } from "react-router";
import { AnimatePresence, motion } from "motion/react";
import { ArrowDown, ArrowUp, LayoutGrid, List, Loader2, Search, Server } from "lucide-react";
import type { PublicNode } from "../lib/api";
import { bytes, duration, levelColor, osIcon, pct, speed, trafficUsed } from "../lib/format";
import { useNow, usePublicNodes, useSite } from "../lib/hooks";
import { useI18n } from "../lib/i18n";
import { nodeStatus, useLive, type History, type LiveNode, type LiveState, type NodeStatus } from "../lib/live";
import { Sparkline } from "../components/Chart";
import { RegionFlag } from "../components/RegionFlag";
import { SiteFooter, TopBar } from "../components/TopBar";
import { AnimatedNumber, Badge, Bar, Card, Empty, Input, Skeleton, StatusDot, Tabs, cx } from "../components/ui";

type View = "cards" | "table";

function readView(): View | null {
  try {
    const v = localStorage.getItem("vespera-view");
    return v === "table" || v === "cards" ? v : null;
  } catch {
    return null;
  }
}

export default function Home() {
  const { t } = useI18n();
  const nodes = usePublicNodes();
  const live = useLive();
  // Re-evaluates the post-restart grace period for nodes that have not reconnected yet.
  const now = useNow(5000);
  const [group, setGroup] = useState("__all");
  const [q, setQ] = useState("");
  const site = useSite();
  const [saved, setView] = useState<View | null>(readView);
  const view: View = saved ?? site.data?.default_view ?? "cards";

  const list = nodes.data ?? [];
  const groups = useMemo(() => [...new Set(list.map((n) => n.group).filter(Boolean))].sort(), [list]);
  const filtered = list.filter(
    (n) =>
      (group === "__all" || n.group === group) &&
      (!q || `${n.name} ${n.tags.join(" ")} ${n.os} ${n.group}`.toLowerCase().includes(q.toLowerCase())),
  );

  const summary = useMemo(() => {
    let online = 0,
      rx = 0,
      tx = 0,
      crx = 0,
      ctx = 0;
    for (const n of list) {
      const l = live.nodes[n.uuid];
      if (l?.online) online++;
      if (l?.r) {
        rx += l.r.rx;
        tx += l.r.tx;
      }
      crx += l?.cycle_rx ?? 0;
      ctx += l?.cycle_tx ?? 0;
    }
    const hasCycle = list.some((n) => live.nodes[n.uuid]?.cycle_rx !== undefined);
    return { online, total: list.length, rx, tx, crx, ctx, hasCycle };
  }, [list, live.nodes]);

  const setViewSaved = (v: View) => {
    setView(v);
    try {
      localStorage.setItem("vespera-view", v);
    } catch {
      /* ignore */
    }
  };

  return (
    <div className="min-h-screen">
      <TopBar />
      <main className="mx-auto max-w-7xl px-4 pt-6 pb-16 sm:px-6">
        <section className="grid grid-cols-2 gap-px overflow-hidden rounded-xl border border-line bg-line lg:grid-cols-4">
          <Stat
            label={t("Nodes online")}
            value={live.synced ? <AnimatedNumber value={summary.online} format={(v) => `${Math.round(v)}`} /> : "—"}
            sub={`/ ${summary.total}`}
          />
          <Stat
            label={t("Total bandwidth")}
            value={
              live.synced ? (
                <span className="flex flex-col gap-0.5 text-base sm:flex-row sm:gap-3">
                  <span className="inline-flex items-center gap-1">
                    <ArrowUp className="size-3.5 text-info" />
                    <AnimatedNumber value={summary.tx} format={speed} />
                  </span>
                  <span className="inline-flex items-center gap-1">
                    <ArrowDown className="size-3.5 text-ok" />
                    <AnimatedNumber value={summary.rx} format={speed} />
                  </span>
                </span>
              ) : (
                "—"
              )
            }
          />
          {summary.hasCycle ? (
            <>
              <Stat label={`${t("Traffic this cycle")} ↑`} value={<AnimatedNumber value={summary.ctx} format={bytes} />} />
              <Stat label={`${t("Traffic this cycle")} ↓`} value={<AnimatedNumber value={summary.crx} format={bytes} />} />
            </>
          ) : (
            <>
              <Stat
                label={`${t("Total traffic")} ↑`}
                value={live.synced ? <AnimatedNumber value={sumTotals(list, live.nodes, "tx_total")} format={bytes} /> : "—"}
              />
              <Stat
                label={`${t("Total traffic")} ↓`}
                value={live.synced ? <AnimatedNumber value={sumTotals(list, live.nodes, "rx_total")} format={bytes} /> : "—"}
              />
            </>
          )}
        </section>

        <div className="mt-6 flex flex-wrap items-center gap-2">
          <Tabs
            value={group}
            onChange={setGroup}
            items={[{ value: "__all", label: `${t("All")} ${list.length}` }, ...groups.map((g) => ({ value: g, label: g }))]}
            className="max-w-full overflow-x-auto"
          />
          <div className="relative ml-auto w-full sm:w-56">
            <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
            <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder={t("Search nodes")} className="h-8 pl-8 text-xs" />
          </div>
          <Tabs
            value={view}
            onChange={setViewSaved}
            items={[
              { value: "cards", label: <LayoutGrid className="size-3.5" aria-label={t("Cards")} /> },
              { value: "table", label: <List className="size-3.5" aria-label={t("Table")} /> },
            ]}
          />
        </div>

        <div className="mt-4">
          {nodes.isLoading ? (
            <CardsSkeleton />
          ) : list.length === 0 ? (
            <Card>
              <Empty title={t("No nodes yet")} icon={<Server className="size-8" />}>
                {t("Add a node in the admin panel to get started.")}
              </Empty>
            </Card>
          ) : (
            <AnimatePresence mode="wait" initial={false}>
              <motion.div
                key={view}
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
                transition={{ duration: 0.15 }}
              >
                {view === "cards" ? (
                  <div className="relative grid gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
                    <AnimatePresence mode="popLayout">
                      {filtered.map((n, i) => (
                        <motion.div
                          key={n.uuid}
                          layout
                          initial={{ opacity: 0, y: 10 }}
                          animate={{ opacity: 1, y: 0, transition: { delay: Math.min(i, 12) * 0.03, duration: 0.25 } }}
                          exit={{ opacity: 0, scale: 0.97, transition: { duration: 0.15 } }}
                          transition={{ type: "spring", stiffness: 420, damping: 36 }}
                        >
                          <NodeCard
                            node={n}
                            live={live.nodes[n.uuid]}
                            history={live.history[n.uuid]}
                            status={nodeStatus(live, n.uuid, now)}
                          />
                        </motion.div>
                      ))}
                    </AnimatePresence>
                  </div>
                ) : (
                  <NodeTable nodes={filtered} live={live} now={now} />
                )}
              </motion.div>
            </AnimatePresence>
          )}
        </div>
      </main>
      <SiteFooter />
    </div>
  );
}

function sumTotals(list: PublicNode[], nodes: Record<string, LiveNode>, key: "rx_total" | "tx_total"): number {
  return list.reduce((a, n) => a + (nodes[n.uuid]?.online ? (nodes[n.uuid]?.r?.[key] ?? 0) : 0), 0);
}

function Stat({ label, value, sub }: { label: string; value: React.ReactNode; sub?: string }) {
  return (
    <div className="bg-panel px-4 py-3.5 sm:px-5">
      <div className="text-xs text-muted">{label}</div>
      <div className="num mt-1 flex items-baseline gap-1 text-xl font-semibold tracking-tight">
        {value}
        {sub && <span className="text-sm font-normal text-faint">{sub}</span>}
      </div>
    </div>
  );
}

function Meter({ label, used, total, value }: { label: string; used?: number; total?: number; value?: number }) {
  const p = value ?? pct(used ?? 0, total ?? 0);
  return (
    <div>
      <div className="mb-1 flex items-baseline justify-between text-[11px]">
        <span className="text-muted">{label}</span>
        <span className="num text-fg">
          {value != null ? `${p.toFixed(1)}%` : `${bytes(used)} / ${bytes(total)}`}
        </span>
      </div>
      <Bar value={p} color={levelColor(p)} />
    </div>
  );
}

function CardsSkeleton() {
  return (
    <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
      {Array.from({ length: 4 }, (_, i) => (
        <div key={i} className="rounded-xl border border-line bg-panel p-4">
          <Skeleton className="h-4 w-2/3" />
          <div className="mt-4 space-y-3">
            <Skeleton className="h-2.5" />
            <Skeleton className="h-2.5" />
            <Skeleton className="h-2.5" />
          </div>
          <Skeleton className="mt-4 h-6" />
          <Skeleton className="mt-3 h-3 w-1/2" />
        </div>
      ))}
    </div>
  );
}

/** What to show instead of metrics for a node that is not reporting. */
function StatusNote({ live, status }: { live?: LiveNode; status: NodeStatus }) {
  const { t } = useI18n();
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
  return <OfflineNote live={live} />;
}

function OfflineNote({ live }: { live?: LiveNode }) {
  const { t } = useI18n();
  const now = useNow(10_000);
  if (!live || !live.since) return <span className="text-xs text-faint">{t("Never connected")}</span>;
  return (
    <span className="text-xs text-faint">
      {t("Offline")} · {duration(now - live.since, true)}
    </span>
  );
}

function ExpiryBadge({ node }: { node: PublicNode }) {
  const { t } = useI18n();
  if (!node.expired_at) return null;
  const days = Math.ceil((node.expired_at - Date.now() / 1000) / 86400);
  if (days < 0) return <Badge tone="bad">{t("Expired")}</Badge>;
  return <Badge tone={days <= 7 ? "warn" : "neutral"}>{`${days}d`}</Badge>;
}

function NodeCard({
  node,
  live,
  history,
  status,
}: {
  node: PublicNode;
  live?: LiveNode;
  history?: History;
  status: NodeStatus;
}) {
  const { t } = useI18n();
  const r = live?.online ? live.r : undefined;
  const hasCycle = live?.cycle_rx !== undefined;
  const used = trafficUsed(node.traffic_limit_type ?? "sum", live?.cycle_rx ?? 0, live?.cycle_tx ?? 0);
  return (
    <Link
      to={`/node/${node.uuid}`}
      className={cx(
        "group block rounded-xl border border-line bg-panel p-4 transition-[border-color,box-shadow,transform,opacity] duration-200 hover:-translate-y-0.5 hover:border-faint/60 hover:shadow-md",
        status === "offline" && "opacity-70",
      )}
    >
      <div className="flex items-center gap-2">
        <StatusDot state={status} />
        <RegionFlag code={node.region} />
        <h3 className="min-w-0 flex-1 truncate text-sm font-semibold">{node.name}</h3>
        {node.hidden && <Badge>{t("Hidden")}</Badge>}
        <ExpiryBadge node={node} />
        <Badge>{osIcon(node.os)}</Badge>
      </div>
      {node.tags.length > 0 && (
        <div className="mt-2 flex flex-wrap gap-1">
          {node.tags.map((tag) => (
            <Badge key={tag} tone="accent">
              {tag}
            </Badge>
          ))}
        </div>
      )}

      {r ? (
        <>
          <div className="mt-3.5 space-y-2.5">
            <Meter label="CPU" value={r.cpu} />
            <Meter label={t("Memory")} used={r.mem} total={r.mem_total} />
            <Meter label={t("Disk")} used={r.disk} total={r.disk_total} />
          </div>
          <div className="mt-3 -mx-1">
            <Sparkline values={history?.cpu ?? []} color="var(--accent)" height={24} max={100} />
          </div>
          <div className="num mt-2 grid grid-cols-2 gap-x-3 gap-y-1 text-[11px]">
            <span className="inline-flex items-center gap-1 text-muted">
              <ArrowUp className="size-3 text-info" />
              <span className="text-fg">{speed(r.tx)}</span>
            </span>
            <span className="inline-flex items-center gap-1 text-muted">
              <ArrowDown className="size-3 text-ok" />
              <span className="text-fg">{speed(r.rx)}</span>
            </span>
            {hasCycle ? (
              <span className="text-muted">
                {t("Traffic")} <span className="text-fg">{bytes(used)}</span>
                {(node.traffic_limit ?? 0) > 0 && <span className="text-faint"> / {bytes(node.traffic_limit, 0)}</span>}
              </span>
            ) : (
              <span className="text-muted">
                ∑ <span className="text-fg">{bytes(r.rx_total + r.tx_total)}</span>
              </span>
            )}
            <span className="text-muted">
              {t("Load")} <span className="text-fg">{r.load[0].toFixed(2)}</span>
            </span>
            <span className="col-span-2 text-muted">
              {t("Uptime")} <span className="text-fg">{duration(r.uptime)}</span>
            </span>
          </div>
        </>
      ) : (
        <div className="mt-4 flex h-[150px] items-center justify-center rounded-lg border border-dashed border-line">
          <StatusNote live={live} status={status} />
        </div>
      )}
    </Link>
  );
}

function NodeTable({ nodes, live: state, now }: { nodes: PublicNode[]; live: LiveState; now: number }) {
  const live = state.nodes;
  const { t } = useI18n();
  return (
    <Card className="overflow-x-auto">
      <table className="w-full min-w-[860px] text-sm">
        <thead>
          <tr className="border-b border-line text-left text-xs text-muted">
            <th className="px-4 py-2.5 font-medium">{t("Name")}</th>
            <th className="px-3 py-2.5 font-medium">CPU</th>
            <th className="px-3 py-2.5 font-medium">{t("Memory")}</th>
            <th className="px-3 py-2.5 font-medium">{t("Disk")}</th>
            <th className="px-3 py-2.5 font-medium">{t("Network")} ↑ / ↓</th>
            <th className="px-3 py-2.5 font-medium">{t("Traffic")}</th>
            <th className="px-3 py-2.5 font-medium">{t("Load")}</th>
            <th className="px-4 py-2.5 font-medium">{t("Uptime")}</th>
          </tr>
        </thead>
        <tbody className="num">
          {nodes.map((n) => {
            const l = live[n.uuid];
            const status = nodeStatus(state, n.uuid, now);
            const r = l?.online ? l.r : undefined;
            const mem = r ? pct(r.mem, r.mem_total) : 0;
            const disk = r ? pct(r.disk, r.disk_total) : 0;
            return (
              <tr
                key={n.uuid}
                className={cx(
                  "border-b border-line transition-colors last:border-0 hover:bg-panel-2",
                  status === "offline" && "opacity-60",
                )}
              >
                <td className="px-4 py-2.5">
                  <Link to={`/node/${n.uuid}`} className="flex items-center gap-2 font-medium hover:text-accent">
                    <StatusDot state={status} />
                    <RegionFlag code={n.region} />
                    {n.name}
                    <span className="text-xs font-normal text-faint">{osIcon(n.os)}</span>
                  </Link>
                </td>
                {r ? (
                  <>
                    <td className="w-28 px-3">
                      <MiniMeter p={r.cpu} />
                    </td>
                    <td className="w-28 px-3">
                      <MiniMeter p={mem} />
                    </td>
                    <td className="w-28 px-3">
                      <MiniMeter p={disk} />
                    </td>
                    <td className="px-3 text-xs">
                      {speed(r.tx)} / {speed(r.rx)}
                    </td>
                    <td className="px-3 text-xs">
                      {l?.cycle_rx !== undefined
                        ? bytes(trafficUsed(n.traffic_limit_type ?? "sum", l.cycle_rx ?? 0, l.cycle_tx ?? 0))
                        : bytes(r.rx_total + r.tx_total)}
                    </td>
                    <td className="px-3 text-xs">{r.load[0].toFixed(2)}</td>
                    <td className="px-4 text-xs">{duration(r.uptime)}</td>
                  </>
                ) : (
                  <td colSpan={7} className="px-3">
                    <StatusNote live={l} status={status} />
                  </td>
                )}
              </tr>
            );
          })}
        </tbody>
      </table>
    </Card>
  );
}

function MiniMeter({ p }: { p: number }) {
  return (
    <div className="flex items-center gap-2">
      <Bar value={p} color={levelColor(p)} className="w-14" />
      <span className="w-10 text-right text-xs">{p.toFixed(0)}%</span>
    </div>
  );
}
