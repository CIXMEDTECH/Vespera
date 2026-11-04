import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, type PingResponse } from "../lib/api";
import { useSite } from "../lib/hooks";
import { useI18n } from "../lib/i18n";
import { PALETTE, TimeChart } from "./Chart";
import { Checkbox, Empty, Spinner, Tabs } from "./ui";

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
    refetchInterval: 30_000,
  });
}

const VIEW_KEY = "vespera-ping-view";

/** How charts are drawn: `connect` bridges gaps, `smooth` evens out jitter. Remembered per browser. */
export function usePingView() {
  const [view, setView] = useState<{ connect: boolean; smooth: boolean }>(() => {
    try {
      return { connect: false, smooth: false, ...JSON.parse(localStorage.getItem(VIEW_KEY) ?? "{}") };
    } catch {
      return { connect: false, smooth: false };
    }
  });
  const update = (patch: Partial<typeof view>) => {
    const next = { ...view, ...patch };
    setView(next);
    try {
      localStorage.setItem(VIEW_KEY, JSON.stringify(next));
    } catch {
      /* ignore */
    }
  };
  return { ...view, update };
}

export function PingViewOptions({ connect, smooth, update }: ReturnType<typeof usePingView>) {
  const { t } = useI18n();
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
      <Checkbox checked={connect} onChange={(v) => update({ connect: v })} label={t("Connect gaps")} />
      <Checkbox checked={smooth} onChange={(v) => update({ smooth: v })} label={t("Smooth")} />
    </div>
  );
}

const ms = (v: number) => `${v.toFixed(v < 10 ? 1 : 0)} ms`;

/** Stale after this many missed probes. */
const STALE_PROBES = 3;

/** Latency right now: milliseconds, null when the last probe was lost, undefined when unknown. */
function currentLatency(data: PingResponse, task: PingResponse["tasks"][number]): number | null | undefined {
  const now = Date.now() / 1000;
  const last = data.latest[task.id];
  if (last) return now - last.ts <= task.interval_s * STALE_PROBES ? last.rtt_ms : undefined;
  // Nothing in memory yet after a panel restart: fall back to the newest bucket.
  const avg = data.series[task.id]?.avg ?? [];
  for (let i = avg.length - 1; i >= 0; i--) {
    const v = avg[i];
    if (v != null) return now - data.ts[i] <= Math.max(task.interval_s, data.bucket) * STALE_PROBES ? v : undefined;
  }
  return undefined;
}

/** Legend with current latency, average and packet loss per task. */
export function PingLegend({ data }: { data: PingResponse }) {
  const { t } = useI18n();
  const mean = (v: (number | null)[] | undefined) => {
    const known = (v ?? []).filter((x): x is number => x != null);
    return known.length ? known.reduce((a, b) => a + b, 0) / known.length : null;
  };
  return (
    <div className="flex flex-wrap gap-x-5 gap-y-1 text-xs text-muted">
      {data.tasks.map((task, i) => {
        const now = currentLatency(data, task);
        const avg = mean(data.series[task.id]?.avg);
        const loss = mean(data.series[task.id]?.loss) ?? 0;
        return (
          <span key={task.id} className="inline-flex flex-wrap items-center gap-x-1.5">
            <span className="size-2 rounded-sm" style={{ background: PALETTE[i % PALETTE.length] }} />
            {task.name}
            <span className={now === null ? "num font-medium text-bad" : "num font-medium text-fg"}>{now === null ? t("Timeout") : now === undefined ? "–" : ms(now)}</span>
            <span className="num text-faint">
              {t("Average")} {avg == null ? "–" : ms(avg)} · {t("Packet loss")} {(loss * 100).toFixed(1)}%
            </span>
          </span>
        );
      })}
    </div>
  );
}

/** Lay points on a regular time axis, so stretches without any data show up as gaps. */
function regularize(data: PingResponse) {
  const { ts, bucket } = data;
  const avg = (id: number) => data.series[id]?.avg ?? [];
  if (ts.length < 2 || bucket <= 0) return { ts, values: (id: number) => avg(id) };
  const start = ts[0];
  const grid = Array.from({ length: Math.round((ts[ts.length - 1] - start) / bucket) + 1 }, (_, i) => start + i * bucket);
  const values = (id: number) => {
    const out = new Array<number | null>(grid.length).fill(null);
    avg(id).forEach((v, i) => {
      out[Math.round((ts[i] - start) / bucket)] = v;
    });
    return out;
  };
  return { ts: grid, values };
}

const SMOOTH_REACH = 2;

/** Moving average over neighbouring points; never reaches across a gap longer than `gapSecs`. */
function smoothed(ts: number[], values: (number | null)[], gapSecs: number) {
  const known = values.flatMap((v, i) => (v == null ? [] : [i]));
  const out = [...values];
  known.forEach((at, k) => {
    let sum = values[at]!;
    let n = 1;
    for (const dir of [-1, 1]) {
      for (let step = 1; step <= SMOOTH_REACH; step++) {
        const near = known[k + dir * step];
        const prev = known[k + dir * (step - 1)];
        if (near === undefined || Math.abs(ts[near] - ts[prev]) > gapSecs) break;
        sum += values[near]!;
        n++;
      }
    }
    out[at] = sum / n;
  });
  return out;
}

/** Latency chart of one node, or a placeholder while loading or empty. */
export function PingChart({ data, height = 220, connect = false, smooth = false }: { data?: PingResponse; height?: number; connect?: boolean; smooth?: boolean }) {
  const { t } = useI18n();
  const chart = useMemo(() => {
    if (!data) return null;
    const { ts, values } = regularize(data);
    const series = data.tasks.map((task, i) => {
      // Empty buckets are no real gap for a task probing less often than the bucket size, nor
      // after one late probe: a gap is two probes missed, and at least one whole bucket.
      const gapSecs = Math.max(2 * task.interval_s, data.bucket) + data.bucket / 2;
      const v = values(task.id);
      return { label: task.name, color: PALETTE[i % PALETTE.length], gapSecs, values: smooth ? smoothed(ts, v, connect ? Infinity : gapSecs) : v };
    });
    return { ts, series };
  }, [data, connect, smooth]);
  if (!data || !chart)
    return (
      <div className="flex items-center justify-center" style={{ height }}>
        <Spinner />
      </div>
    );
  if (data.tasks.length === 0) return <Empty title={t("No latency data")}>{t("Add a ping task in the admin panel to measure latency.")}</Empty>;
  if (data.ts.length === 0) return <Empty title={t("No data yet")} />;
  return <TimeChart ts={chart.ts} height={height} format={ms} series={chart.series} connectGaps={connect} smooth={smooth} />;
}
