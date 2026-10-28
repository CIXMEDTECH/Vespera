import { useI18n } from "../../lib/i18n";
import { PingChart, PingLegend, PingRangeTabs, usePing, usePingRange } from "../PingChart";
import { Modal } from "../ui";

/** Latency of one node, opened from a home page card. */
export function PingDialog({ uuid, name, open, onClose }: { uuid: string; name: string; open: boolean; onClose: () => void }) {
  const { t } = useI18n();
  const r = usePingRange();
  const d = usePing(uuid, r.range, open).data;
  return (
    <Modal open={open} onClose={onClose} title={`${name} · ${t("Latency")}`} wide>
      <div className="space-y-3">
        <PingRangeTabs {...r} />
        {d && d.tasks.length > 0 && d.ts.length > 0 && <PingLegend data={d} />}
        <PingChart data={d} height={240} />
      </div>
    </Modal>
  );
}
