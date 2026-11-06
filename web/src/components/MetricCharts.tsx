import { useEffect, useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, type MetricSeries } from "../lib/api";
import { bytes, speed } from "../lib/format";
import { useSite } from "../lib/hooks";
import { useI18n } from "../lib/i18n";
import { useLive } from "../lib/live";
import { TimeChart } from "./Chart";
import { Tabs } from "./ui";

export type MetricRange = "live" | "1h" | "6h" | "24h" | "7d" | "30d";

const RANGE_DAYS: Record<MetricRange, number> = { live: 0, "1h": 0, "6h": 0, "24h": 1, "7d": 7, "30d": 30 };

export const METRIC_KINDS = ["cpu", "mem", "net", "load", "conns", "disk"] as const;
export type MetricKind = (typeof METRIC_KINDS)[number];

/** Range picker limited to what the panel keeps. */
export function MetricRangeTabs({ range, onChange }: { range: MetricRange; onChange: (r: MetricRange) => void }) {
  const { t } = useI18n();
  const historyDays = useSite().data?.history_days ?? 400;
  return (
    <Tabs
      value={range}
      onChange={onChange}
      items={(["live", "1h", "6h", "24h", "7d", "30d"] as MetricRange[])
        .filter((v) => RANGE_DAYS[v] <= historyDays)
        .map((v) => ({ value: v, label: v === "live" ? t("Live") : v }))}
    />
  );
}

export function useSeries(uuid: string, range: MetricRange) {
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

/** One chart of a node's metrics. */
export function MetricChart({
  kind,
  data,
  range,
  memTotal,
  height,
}: {
  kind: MetricKind;
  data: MetricSeries;
  range: MetricRange;
  memTotal?: number;
  height?: number;
}) {
  const { t } = useI18n();
  switch (kind) {
    case "cpu":
      return (
        <TimeChart
          ts={data.ts}
          height={height}
          yMax={100}
          format={(v) => `${v.toFixed(0)}%`}
          series={[
            { label: "CPU", color: "var(--accent)", values: data.cpu, fill: true },
            ...(range !== "live" ? [{ label: "max", color: "var(--warn)", values: data.cpu_max, dash: true }] : []),
          ]}
        />
      );
    case "mem":
      return (
        <TimeChart
          ts={data.ts}
          height={height}
          yMax={memTotal || undefined}
          format={(v) => bytes(v, 1)}
          series={[
            { label: t("Memory"), color: "var(--info)", values: data.mem, fill: true },
            { label: t("Swap"), color: "var(--bad)", values: data.swap },
          ]}
        />
      );
    case "net":
      return (
        <TimeChart
          ts={data.ts}
          height={height}
          format={speed}
          series={[
            { label: t("Upload"), color: "var(--info)", values: data.net_tx, fill: true },
            { label: t("Download"), color: "var(--ok)", values: data.net_rx, fill: true },
          ]}
        />
      );
    case "load":
      return <TimeChart ts={data.ts} height={height} format={(v) => v.toFixed(2)} series={[{ label: "load1", color: "#a77bf3", values: data.load1, fill: true }]} />;
    case "conns":
      return (
        <TimeChart
          ts={data.ts}
          height={height}
          format={(v) => v.toFixed(0)}
          series={[
            { label: "TCP", color: "var(--accent)", values: data.tcp },
            { label: "UDP", color: "#2fb9c9", values: data.udp },
          ]}
        />
      );
    case "disk":
      return <TimeChart ts={data.ts} height={height} format={(v) => bytes(v, 1)} series={[{ label: t("Disk"), color: "#d9739e", values: data.disk, fill: true }]} />;
  }
}
