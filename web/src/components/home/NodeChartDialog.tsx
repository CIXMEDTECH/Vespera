import { useState } from "react";
import { CARD_CHARTS, type CardChart } from "../../lib/api";
import { useI18n } from "../../lib/i18n";
import { useLive } from "../../lib/live";
import { usePingTest } from "../../lib/pingTest";
import { MetricChart, MetricRangeTabs, useSeries, type MetricKind, type MetricRange } from "../MetricCharts";
import { PingChart, PingLegend, PingRangeTabs, PingViewOptions, usePing, usePingRange, usePingView } from "../PingChart";
import { PingTestButton, PingTestPanel } from "../PingTestResults";
import { Empty, Modal, Skeleton, Tabs } from "../ui";
import { NodeReportLink } from "../NodeReportLink";
import { CARD_CHART_LABELS } from "./NodeCard";

function PingPanel({ uuid }: { uuid: string }) {
  const r = usePingRange();
  const d = usePing(uuid, r.range).data;
  const view = usePingView();
  const test = usePingTest();
  return (
    <>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <PingRangeTabs {...r} />
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
          <PingViewOptions {...view} />
          {!!d?.tasks.length && <PingTestButton uuid={uuid} test={test} />}
        </div>
      </div>
      <PingTestPanel test={test} />
      {d && d.tasks.length > 0 && d.ts.length > 0 && <PingLegend data={d} />}
      <PingChart data={d} height={240} connect={view.connect} smooth={view.smooth} />
    </>
  );
}

function MetricPanel({ uuid, kind }: { uuid: string; kind: MetricKind }) {
  const { t } = useI18n();
  const [range, setRange] = useState<MetricRange>("live");
  const { data, loading } = useSeries(uuid, range);
  const memTotal = useLive().nodes[uuid]?.r?.mem_total;
  return (
    <>
      <MetricRangeTabs range={range} onChange={setRange} />
      {loading || !data ? (
        <Skeleton className="h-60 rounded-xl" />
      ) : data.ts.length === 0 ? (
        <Empty title={t("No data yet")} />
      ) : (
        <MetricChart kind={kind} data={data} range={range} memTotal={memTotal} height={240} />
      )}
    </>
  );
}

/** A node's charts, opened from a home page card or the latency overview. */
export function NodeChartDialog({ uuid, name, initial = "ping", onClose }: { uuid: string; name: string; initial?: CardChart; onClose: () => void }) {
  const { t } = useI18n();
  const [kind, setKind] = useState<CardChart>(initial);
  return (
    <Modal open onClose={onClose} title={`${name} · ${t(CARD_CHART_LABELS[kind])}`} wide>
      <div className="space-y-3">
        <div className="-mx-1 overflow-x-auto px-1 pb-0.5">
          <Tabs value={kind} onChange={setKind} items={CARD_CHARTS.map((c) => ({ value: c, label: t(CARD_CHART_LABELS[c]) }))} />
        </div>
        {kind === "ping" ? <PingPanel uuid={uuid} /> : <MetricPanel key={kind} uuid={uuid} kind={kind} />}
        <NodeReportLink uuid={uuid} />
      </div>
    </Modal>
  );
}
