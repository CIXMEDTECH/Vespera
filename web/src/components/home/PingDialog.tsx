import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, type PingResponse } from "../../lib/api";
import { useI18n } from "../../lib/i18n";
import { PALETTE, TimeChart } from "../Chart";
import { Empty, Modal, Spinner, Tabs } from "../ui";

const RANGES = ["6h", "24h", "7d"] as const;

/** Latency of one node over a short range, opened from a home page card. */
export function PingDialog({ uuid, name, open, onClose }: { uuid: string; name: string; open: boolean; onClose: () => void }) {
  const { t } = useI18n();
  const [range, setRange] = useState<(typeof RANGES)[number]>("24h");
  const q = useQuery({
    queryKey: ["ping", uuid, range],
    queryFn: () => api.get<PingResponse>(`/api/public/nodes/${uuid}/ping?range=${range}`),
    enabled: open,
    refetchInterval: 60_000,
  });
  const d = q.data;
  const loss = (id: number) => {
    const v = (d?.series[id]?.loss ?? []).filter((x): x is number => x != null);
    return v.length ? (v.reduce((a, b) => a + b, 0) / v.length) * 100 : 0;
  };
  return (
    <Modal open={open} onClose={onClose} title={`${name} · ${t("Latency")}`} wide>
      <div className="space-y-3">
        <Tabs value={range} onChange={setRange} items={RANGES.map((r) => ({ value: r, label: r }))} />
        {!d ? (
          <div className="flex h-56 items-center justify-center">
            <Spinner />
          </div>
        ) : d.tasks.length === 0 ? (
          <Empty title={t("No latency data")}>{t("Add a ping task in the admin panel to measure latency.")}</Empty>
        ) : d.ts.length === 0 ? (
          <Empty title={t("No data yet")} />
        ) : (
          <>
            <div className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted">
              {d.tasks.map((task, i) => (
                <span key={task.id} className="inline-flex items-center gap-1.5">
                  <span className="size-2 rounded-sm" style={{ background: PALETTE[i % PALETTE.length] }} />
                  {task.name}
                  <span className="text-faint">
                    {t("Packet loss")} {loss(task.id).toFixed(1)}%
                  </span>
                </span>
              ))}
            </div>
            <TimeChart
              ts={d.ts}
              height={240}
              format={(v) => `${v.toFixed(v < 10 ? 1 : 0)} ms`}
              series={d.tasks.map((task, i) => ({ label: task.name, color: PALETTE[i % PALETTE.length], values: d.series[task.id]?.avg ?? [] }))}
            />
          </>
        )}
      </div>
    </Modal>
  );
}
