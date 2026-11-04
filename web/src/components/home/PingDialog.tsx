import { useI18n } from "../../lib/i18n";
import { PingChart, PingLegend, PingRangeTabs, PingViewOptions, usePing, usePingRange, usePingView } from "../PingChart";
import { Modal } from "../ui";

/** Latency of one node, opened from a home page card. */
export function PingDialog({ uuid, name, open, onClose }: { uuid: string; name: string; open: boolean; onClose: () => void }) {
  const { t } = useI18n();
  const r = usePingRange();
  const d = usePing(uuid, r.range, open).data;
  const view = usePingView();
  return (
    <Modal open={open} onClose={onClose} title={`${name} · ${t("Latency")}`} wide>
      <div className="space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <PingRangeTabs {...r} />
          <PingViewOptions {...view} />
        </div>
        {d && d.tasks.length > 0 && d.ts.length > 0 && <PingLegend data={d} />}
        <PingChart data={d} height={240} connect={view.connect} smooth={view.smooth} />
      </div>
    </Modal>
  );
}
