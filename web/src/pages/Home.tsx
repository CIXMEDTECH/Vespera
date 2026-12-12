import { VisitorBadge } from "../components/VisitorBadge";
import { lazy, Suspense, useMemo, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { LayoutGrid, List, Megaphone, Search, Server } from "lucide-react";
import type { PublicNode } from "../lib/api";
import { useNow, usePublicNodes, useSite } from "../lib/hooks";
import { useI18n } from "../lib/i18n";
import { useActiveSkin } from "../lib/skin";
import { nodeStatus, useLive, type LiveState } from "../lib/live";
import { SiteFooter, TopBar } from "../components/TopBar";
import { Clock, SummaryGrid, SummaryPicker, useHomeCards } from "../components/home/Summary";
import { NodeCard, nodeTraffic } from "../components/home/NodeCard";
import { NodeTable } from "../components/home/NodeTable";

import { Card, Empty, Input, Select, Skeleton, Tabs } from "../components/ui";

const NodeChartDialog = lazy(() => import("../components/home/NodeChartDialog").then(m => ({ default: m.NodeChartDialog })));
const NodeGlobe = lazy(() => import("../components/home/NodeGlobe"));

type View = "cards" | "table";
type Sort = "default" | "name" | "cpu" | "traffic";

function readPref<T extends string>(key: string, allowed: readonly T[]): T | null {
  try {
    const v = localStorage.getItem(key);
    return allowed.includes(v as T) ? (v as T) : null;
  } catch {
    return null;
  }
}

function writePref(key: string, v: string) {
  try {
    localStorage.setItem(key, v);
  } catch {
    /* ignore */
  }
}

export default function Home() {
  const { t } = useI18n();
  const nodes = usePublicNodes();
  const live = useLive();
  // Re-evaluates the post-restart grace period for nodes that have not reconnected yet.
  const now = useNow(5000);
  const site = useSite();
  const { skin, config } = useActiveSkin();
  const aurora = skin === "aurora";
  const [group, setGroup] = useState("__all");
  const [region, setRegion] = useState<string | null>(null);
  const [q, setQ] = useState("");
  const [savedView, setView] = useState<View | null>(() => readPref("vespera-view", ["cards", "table"] as const));
  const [sort, setSort] = useState<Sort>(() => readPref("vespera-sort", ["default", "name", "cpu", "traffic"] as const) ?? "default");
  const [cards, toggleCard] = useHomeCards(site.data?.home_cards);
  const [chart, setChart] = useState<PublicNode | null>(null);
  const view: View = savedView ?? site.data?.default_view ?? "cards";

  const list = useMemo(() => nodes.data ?? [], [nodes.data]);
  const groups = useMemo(() => [...new Set(list.map((n) => n.group).filter(Boolean))].sort(), [list]);
  const filtered = useMemo(() => {
    const query = q.toLowerCase();
    return list.filter(n => (group === "__all" || n.group === group)
      && (!region || n.region?.toUpperCase() === region) && matchesQuery(n, query));
  }, [list, group, region, q]);
  const shown = useMemo(
    () =>
      arrange(
        filtered,
        live,
        sort,
        site.data?.offline_position ?? "last",
        now,
      ),
    [filtered, live, sort, site.data?.offline_position, now],
  );

  const summary = useMemo(() => {
    let online = 0,
      rx = 0,
      tx = 0,
      trafficRx = 0,
      trafficTx = 0;
    const regions = new Set<string>();
    for (const n of list) {
      const l = live.nodes[n.uuid];
      if (n.region) regions.add(n.region);
      if (l?.online) online++;
      if (l?.online && l.r) {
        rx += l.r.rx;
        tx += l.r.tx;
      }
      const tr = nodeTraffic(n, l);
      trafficRx += tr.rx;
      trafficTx += tr.tx;
    }
    return { synced: live.synced, online, total: list.length, regions: [...regions].sort(), rx, tx, trafficRx, trafficTx };
  }, [list, live.nodes, live.synced]);

  const order = useMemo(() => shown.map((n) => n.uuid).join(), [shown]);

  const description = site.data?.site_description;
  const globe = aurora && config.globe !== false && list.length > 0;
  return (
    <div className="min-h-screen">
      <TopBar />
      <main className="mx-auto max-w-[88rem] px-4 pt-5 pb-8 sm:px-6 lg:px-8">
        <section className="flex flex-wrap items-end justify-between gap-4">
          <div className="min-w-0">
            <h1 className="page-title truncate text-xl font-semibold tracking-tight sm:text-2xl">{skin ? site.data?.site_name ?? "Vespera" : t("Overview")}</h1>
            {description && <p className="page-desc mt-1 max-w-2xl text-sm text-muted">{description}</p>}
          </div>
          <div className="flex items-end gap-2">
            {cards.includes("time") && <Clock />}
            <SummaryPicker cards={cards} onToggle={toggleCard} />
          </div>
        </section>

        {aurora && config.notice_enabled === true && (Boolean(config.notice_title) || Boolean(config.notice)) && (
          <div className="aurora-glass aurora-notice mt-4 flex gap-3 rounded-2xl px-4 py-3">
            <Megaphone className="mt-0.5 size-4 shrink-0 text-[var(--aurora-marker)]" />
            <div className="min-w-0">
              {Boolean(config.notice_title) && <div className="text-sm font-semibold">{String(config.notice_title)}</div>}
              {Boolean(config.notice) && <p className="mt-0.5 text-sm whitespace-pre-line text-muted">{String(config.notice)}</p>}
            </div>
          </div>
        )}

        {globe ? (
          // Aurora: the globe sits beside the summary, at the top right.
          <div className="mt-4 grid gap-3 lg:grid-cols-[minmax(0,1fr)_300px]">
            <SummaryGrid cards={cards} data={summary} narrow />
            <Suspense fallback={<Skeleton className="h-64 rounded-2xl" />}>
              <NodeGlobe nodes={list} live={live} now={now} rotate={config.globe_rotate !== false} region={region} onRegion={setRegion} />
            </Suspense>
          </div>
        ) : (
          <div className="mt-4">
            <SummaryGrid cards={cards} data={summary} />
          </div>
        )}

        <div className="node-tools mt-5 flex flex-wrap items-center gap-2">
          <Tabs
            value={group}
            onChange={setGroup}
            items={[{ value: "__all", label: `${t("All")} ${list.length}` }, ...groups.map((g) => ({ value: g, label: g }))]}
            className="max-w-full overflow-x-auto"
          />
          <div className="ml-auto flex w-full items-center gap-2 sm:w-auto">
            <div className="relative min-w-0 flex-1 sm:w-56 sm:flex-none">
              <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
              <Input type="search" aria-label={t("Search nodes")} value={q} onChange={(e) => setQ(e.target.value)} placeholder={t("Search nodes")} className="h-8 pl-8 text-xs" />
            </div>
            <div className="w-28 shrink-0">
              <Select
                value={sort}
                onChange={(e) => {
                  setSort(e.target.value as Sort);
                  writePref("vespera-sort", e.target.value);
                }}
                className="h-8 text-xs"
                aria-label={t("Sort")}
              >
                <option value="default">{t("Default order")}</option>
                <option value="name">{t("Name")}</option>
                <option value="cpu">CPU</option>
                <option value="traffic">{t("Traffic")}</option>
              </Select>
            </div>
            <Tabs
              value={view}
              onChange={(v) => {
                setView(v);
                writePref("vespera-view", v);
              }}
              items={[
                { value: "cards", label: <LayoutGrid className="size-3.5" aria-label={t("Cards")} /> },
                { value: "table", label: <List className="size-3.5" aria-label={t("Table")} /> },
              ]}
            />
          </div>
        </div>

        <div className="mt-3">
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
              <motion.div key={view} initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: 0.15 }}>
                {view === "cards" ? (
                  <div className="relative grid grid-cols-[repeat(auto-fill,minmax(min(100%,320px),1fr))] gap-3">
                    <AnimatePresence mode="popLayout">
                      {shown.map((n, i) => (
                        <motion.div
                          key={n.uuid}
                          layout
                          // Measure for a move only when the order changed, not on every live frame.
                          layoutDependency={order}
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
                            metrics={site.data?.card_metrics}
                            spark={site.data?.card_spark}
                            chart={site.data?.card_chart}
                            onChart={site.data?.card_ping_chart === false ? undefined : setChart}
                          />
                        </motion.div>
                      ))}
                    </AnimatePresence>
                  </div>
                ) : (
                  <NodeTable nodes={shown} live={live} now={now} />
                )}
              </motion.div>
            </AnimatePresence>
          )}
        </div>
      </main>
      <SiteFooter />
      <VisitorBadge />
      {chart && <Suspense fallback={null}><NodeChartDialog uuid={chart.uuid} name={chart.name} initial={site.data?.card_chart} onClose={() => setChart(null)} /></Suspense>}
    </div>
  );
}

function matchesQuery(n: PublicNode, q: string): boolean {
  if (!q) return true;
  return `${n.name} ${n.tags.join(" ")} ${n.os} ${n.group} ${n.region ?? ""}`.toLowerCase().includes(q);
}

/** Apply the chosen sort, then move offline nodes as the site prefers. */
function arrange(nodes: PublicNode[], live: LiveState, sort: Sort, offline: "last" | "first" | "keep", now: number): PublicNode[] {
  const v = sort === "default" ? nodes : [...nodes];
  const cpu = (n: PublicNode) => (live.nodes[n.uuid]?.online ? (live.nodes[n.uuid]?.r?.cpu ?? 0) : -1);
  const traffic = (n: PublicNode) => nodeTraffic(n, live.nodes[n.uuid]).used;
  if (sort === "name") v.sort((a, b) => a.name.localeCompare(b.name));
  else if (sort === "cpu") v.sort((a, b) => cpu(b) - cpu(a));
  else if (sort === "traffic") v.sort((a, b) => traffic(b) - traffic(a));
  if (offline === "keep") return v;
  const isOff = (n: PublicNode) => nodeStatus(live, n.uuid, now) === "offline";
  const on: PublicNode[] = [], off: PublicNode[] = [];
  for (const n of v) (isOff(n) ? off : on).push(n);
  return offline === "first" ? [...off, ...on] : [...on, ...off];
}

function CardsSkeleton() {
  return (
    <div className="grid grid-cols-[repeat(auto-fill,minmax(min(100%,320px),1fr))] gap-3">
      {Array.from({ length: 4 }, (_, i) => (
        <div key={i} className="rounded-2xl border border-line bg-panel p-4">
          <Skeleton className="h-5 w-2/3" />
          <Skeleton className="mt-4 h-3 w-1/2" />
          <div className="mt-5 space-y-4">
            <Skeleton className="h-2.5" />
            <Skeleton className="h-2.5" />
            <Skeleton className="h-2.5" />
          </div>
          <Skeleton className="mt-5 h-6" />
          <Skeleton className="mt-3 h-3 w-1/2" />
        </div>
      ))}
    </div>
  );
}
