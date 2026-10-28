import { Link } from "react-router";
import { ArrowDown, ArrowUp } from "lucide-react";
import type { PublicNode } from "../../lib/api";
import { bytes, duration, levelColor, pct, speed } from "../../lib/format";
import { useI18n } from "../../lib/i18n";
import { nodeStatus, type LiveState } from "../../lib/live";
import { osLabel } from "../../lib/os";
import { OsLogo } from "../OsLogo";
import { RegionFlag } from "../RegionFlag";
import { Bar, Card, StatusDot, cx } from "../ui";
import { StatusNote, nodeTraffic } from "./NodeCard";

export function NodeTable({ nodes, live: state, now }: { nodes: PublicNode[]; live: LiveState; now: number }) {
  const live = state.nodes;
  const { t } = useI18n();
  return (
    <Card className="overflow-x-auto rounded-2xl">
      <table className="w-full min-w-[960px] text-sm">
        <thead>
          <tr className="border-b border-line bg-panel-2/50 text-left text-xs text-muted">
            <th className="px-5 py-3 font-medium">{t("Name")}</th>
            <th className="px-3 py-3 font-medium">{t("System")}</th>
            <th className="px-3 py-3 font-medium">CPU</th>
            <th className="px-3 py-3 font-medium">{t("Memory")}</th>
            <th className="px-3 py-3 font-medium">{t("Disk")}</th>
            <th className="px-3 py-3 font-medium">{t("Network")}</th>
            <th className="px-3 py-3 font-medium">{t("Traffic")}</th>
            <th className="px-3 py-3 font-medium">{t("Load")}</th>
            <th className="px-5 py-3 font-medium">{t("Uptime")}</th>
          </tr>
        </thead>
        <tbody className="num">
          {nodes.map((n) => {
            const l = live[n.uuid];
            const status = nodeStatus(state, n.uuid, now);
            const r = l?.online ? l.r : undefined;
            const tr = nodeTraffic(n, l);
            return (
              <tr
                key={n.uuid}
                className={cx("border-b border-line transition-colors last:border-0 hover:bg-panel-2/60", status === "offline" && "opacity-60")}
              >
                <td className="px-5 py-3">
                  <Link to={`/node/${n.uuid}`} className="flex items-center gap-2.5 font-medium hover:text-accent">
                    <StatusDot state={status} />
                    <RegionFlag code={n.region} fallback />
                    <span className="truncate">{n.name}</span>
                  </Link>
                </td>
                <td className="px-3 text-xs">
                  <span className="inline-flex items-center gap-1.5 whitespace-nowrap text-muted">
                    <OsLogo os={n.os} className="size-3.5" />
                    {osLabel(n.os)}
                  </span>
                </td>
                {r ? (
                  <>
                    <td className="w-32 px-3">
                      <MiniMeter p={r.cpu} />
                    </td>
                    <td className="w-32 px-3">
                      <MiniMeter p={pct(r.mem, r.mem_total)} />
                    </td>
                    <td className="w-32 px-3">
                      <MiniMeter p={pct(r.disk, r.disk_total)} />
                    </td>
                    <td className="px-3 text-xs whitespace-nowrap">
                      <span className="inline-flex items-center gap-0.5">
                        <ArrowUp className="size-3 text-info" />
                        {speed(r.tx)}
                      </span>
                      <span className="ml-2 inline-flex items-center gap-0.5">
                        <ArrowDown className="size-3 text-ok" />
                        {speed(r.rx)}
                      </span>
                    </td>
                    <td className="px-3 text-xs whitespace-nowrap">{bytes(tr.rx + tr.tx)}</td>
                    <td className="px-3 text-xs">{r.load[0].toFixed(2)}</td>
                    <td className="px-5 text-xs whitespace-nowrap">{duration(r.uptime)}</td>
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
      <Bar value={p} color={levelColor(p)} className="w-16" />
      <span className="w-10 text-right text-xs">{p.toFixed(0)}%</span>
    </div>
  );
}
