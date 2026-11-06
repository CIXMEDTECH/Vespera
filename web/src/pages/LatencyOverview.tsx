import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, ApiError, type PingOverview } from "../lib/api";
import { useI18n } from "../lib/i18n";
import { NodeChartDialog } from "../components/home/NodeChartDialog";
import { RegionFlag } from "../components/RegionFlag";
import { SiteFooter, TopBar } from "../components/TopBar";
import { Card, Empty, Spinner, StatusDot, cx } from "../components/ui";

type Cell = PingOverview["nodes"][number]["cells"][string];

/** Stale after this many missed probes. */
const STALE_PROBES = 3;

function tone(ms: number | null | undefined, loss: number | null): string {
  if (ms === null || (loss ?? 0) >= 0.2) return "bg-bad/15 text-bad";
  if (ms === undefined) return "text-faint";
  if (ms >= 200 || (loss ?? 0) >= 0.05) return "bg-warn/15 text-warn";
  return "bg-ok/10 text-ok";
}

function LatencyCell({ cell, interval, onOpen }: { cell: Cell; interval: number; onOpen: () => void }) {
  const { t } = useI18n();
  const fresh = cell.latest && Date.now() / 1000 - cell.latest.ts <= interval * STALE_PROBES;
  const now = fresh ? cell.latest!.rtt_ms : undefined;
  const avg = cell.avg_ms == null ? "–" : `${cell.avg_ms.toFixed(1)} ms`;
  const loss = cell.loss == null ? "–" : `${(cell.loss * 100).toFixed(1)}%`;
  return (
    <button
      type="button"
      onClick={onOpen}
      title={`${t("Last 24 hours")}: ${t("Average")} ${avg} · ${t("Packet loss")} ${loss}`}
      className={cx("num block h-8 w-full min-w-20 rounded-md px-2 text-center text-xs font-medium transition-opacity hover:opacity-70", tone(now, cell.loss))}
    >
      {now === null ? t("Timeout") : now === undefined ? "–" : `${now.toFixed(now < 10 ? 1 : 0)} ms`}
    </button>
  );
}

/** Every node against every ping task, to spot the bad routes at a glance. */
export default function LatencyOverview() {
  const { t } = useI18n();
  const nav = useNavigate();
  const q = useQuery({
    queryKey: ["ping-overview"],
    queryFn: () => api.get<PingOverview>("/api/public/ping-overview"),
    refetchInterval: 30_000,
    retry: (n, e) => !(e instanceof ApiError && e.status === 401) && n < 1,
  });
  // Private site: guests are sent to the login page.
  const unauthorized = q.error instanceof ApiError && q.error.status === 401;
  useEffect(() => {
    if (unauthorized) nav("/login", { replace: true });
  }, [unauthorized, nav]);
  const [open, setOpen] = useState<{ uuid: string; name: string } | null>(null);
  const d = q.data;
  return (
    <div className="flex min-h-screen flex-col">
      <TopBar />
      <main className="mx-auto w-full max-w-[88rem] flex-1 px-4 py-5 sm:px-6 lg:px-8">
        <h1 className="text-lg font-semibold tracking-tight">{t("Latency overview")}</h1>
        <p className="mt-0.5 mb-4 text-sm text-muted">{t("Current latency of every node, by ping task. Hover a cell for the last 24 hours; click it for the chart.")}</p>
        <Card className="overflow-x-auto">
          {!d ? (
            <div className="flex justify-center py-14">
              <Spinner />
            </div>
          ) : d.tasks.length === 0 ? (
            <Empty title={t("No latency data")}>{t("Add a ping task in the admin panel to measure latency.")}</Empty>
          ) : (
            <table className="w-full text-sm">
              <thead>
                <tr className="border-b border-line text-left text-xs text-muted">
                  <th className="sticky left-0 z-10 bg-panel px-4 py-2.5 font-medium">{t("Node")}</th>
                  {d.tasks.map((task) => (
                    <th key={task.id} className="px-1.5 py-2.5 text-center font-medium whitespace-nowrap">
                      {task.name}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {d.nodes.map((n) => (
                  <tr key={n.uuid} className="border-b border-line last:border-0">
                    <td className="sticky left-0 z-10 bg-panel px-4 py-1.5">
                      <span className="flex items-center gap-2 whitespace-nowrap">
                        <StatusDot online={n.online} />
                        <RegionFlag code={n.region} size="sm" fallback />
                        {n.name}
                      </span>
                    </td>
                    {d.tasks.map((task) => (
                      <td key={task.id} className="px-1.5 py-1.5">
                        {n.cells[task.id] ? <LatencyCell cell={n.cells[task.id]} interval={task.interval_s} onOpen={() => setOpen(n)} /> : <span className="block text-center text-faint">·</span>}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </Card>
      </main>
      <SiteFooter />
      {open && <NodeChartDialog uuid={open.uuid} name={open.name} onClose={() => setOpen(null)} />}
    </div>
  );
}
