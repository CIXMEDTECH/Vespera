import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, type PingResponse } from "../lib/api";
import { useSite } from "../lib/hooks";
import { useI18n } from "../lib/i18n";
import { PALETTE, TimeChart } from "./Chart";
import { Empty, Spinner, Tabs } from "./ui";

const RANGES = ["1h", "6h", "24h", "7d", "30d"] as const;
const RANGE_DAYS: Record<PingRange, number> = { "1h": 0, "6h": 0, "24h": 1, "7d": 7, "30d": 30 };
export type PingRange = (typeof RANGES)[number];

/** Range picker state limited to what the panel keeps. */
export function usePingRange(initial: PingRange = "24h") {
  const historyDays = useSite().data?.history_days ?? 400;
  const [range, setRange] = useState<PingRange>(initial);
  const items = RANGES.filter((r) => RANGE_DAYS[r] <= historyDays).map((r) => ({ value: r, label: r }));
  return { range, setRange, items };
}

export function PingRangeTabs({ range, setRange, items }: ReturnType<typeof usePingRange>) {
  return <Tabs value={range} onChange={setRange} items={items} />;
}

export function usePing(uuid: string, range: PingRange, enabled = true) {
  return useQuery({
    queryKey: ["ping", uuid, range],
    queryFn: () => api.get<PingResponse>(`/api/public/nodes/${uuid}/ping?range=${range}`),
    enabled,
    refetchInterval: 60_000,
  });
}

/** Legend with average packet loss per task. */
export function PingLegend({ data }: { data: PingResponse }) {
  const { t } = useI18n();
  const loss = (id: number) => {
    const v = (data.series[id]?.loss ?? []).filter((x): x is number => x != null);
    return v.length ? (v.reduce((a, b) => a + b, 0) / v.length) * 100 : 0;
  };
  return (
    <div className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted">
      {data.tasks.map((task, i) => (
        <span key={task.id} className="inline-flex items-center gap-1.5">
          <span className="size-2 rounded-sm" style={{ background: PALETTE[i % PALETTE.length] }} />
          {task.name}
          <span className="text-faint">
            {t("Packet loss")} {loss(task.id).toFixed(1)}%
          </span>
        </span>
      ))}
    </div>
  );
}

/** Latency chart of one node, or a placeholder while loading or empty. */
export function PingChart({ data, height = 220 }: { data?: PingResponse; height?: number }) {
  const { t } = useI18n();
  if (!data)
    return (
      <div className="flex items-center justify-center" style={{ height }}>
        <Spinner />
      </div>
    );
  if (data.tasks.length === 0) return <Empty title={t("No latency data")}>{t("Add a ping task in the admin panel to measure latency.")}</Empty>;
  if (data.ts.length === 0) return <Empty title={t("No data yet")} />;
  return (
    <TimeChart
      ts={data.ts}
      height={height}
      format={(v) => `${v.toFixed(v < 10 ? 1 : 0)} ms`}
      series={data.tasks.map((task, i) => ({ label: task.name, color: PALETTE[i % PALETTE.length], values: data.series[task.id]?.avg ?? [] }))}
    />
  );
}
