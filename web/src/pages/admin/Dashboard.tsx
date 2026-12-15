import { adminPath } from "../../lib/adminBase";
import { useState, type ReactNode } from "react";
import { Link, useNavigate } from "react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Activity, BellOff, CalendarClock, Cpu, Database, FileChartColumn, HardDrive, MemoryStick, RefreshCw, Server, X } from "lucide-react";
import { api, type Mute } from "../../lib/api";
import { ago, bytes, date, dateTime, duration, levelColor, pct, speed } from "../../lib/format";
import { usePublicNodes } from "../../lib/hooks";
import { useI18n } from "../../lib/i18n";
import { TimeChart } from "../../components/Chart";
import { RegionFlag } from "../../components/RegionFlag";
import { MuteButton } from "../../components/MuteMenu";
import { Badge, Bar, Button, Card, CardHeader, Field, IconButton, Modal, Select, Skeleton, Tabs, cx, errorText, useToast } from "../../components/ui";
import { PageHeader } from "./AdminLayout";

interface NodeRef {
  id: number;
  uuid: string;
  name: string;
  region: string | null;
}
interface Ranked extends NodeRef {
  value: number;
  peak?: number;
}
interface PingStat {
  node: NodeRef;
  task: string;
  avg: number;
  loss: number;
  jitter: number;
}
interface DashboardData {
  ts: number;
  nodes: number;
  online: number;
  offline: (NodeRef & { since: number })[];
  resources: { cores: number; cpu: number; mem_total: number; mem_used: number; disk_total: number; disk_used: number };
  expiring: (NodeRef & { expired_at: number })[];
  traffic: { bucket: number; ts: number[]; rx: number[]; tx: number[]; total_rx: number; total_tx: number; top: { node: NodeRef; rx: number; tx: number }[] };
  cpu_top: Ranked[];
  mem_top: Ranked[];
  disk: Ranked[];
  ping: { stable: PingStat[]; unstable: PingStat[]; loss: PingStat[] };
  alerts: { ts: number; message: string; muted: boolean; node_id?: number | null; node_name?: string | null }[];
  mutes: Mute[];
  storage: { meta: number; mon: number; mon_kind: string };
}

/** Admin home: the state of every node at a glance. */
export default function Dashboard() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const [picking, setPicking] = useState(false);
  const q = useQuery({ queryKey: ["dashboard"], queryFn: () => api.get<DashboardData>("/api/admin/dashboard"), refetchInterval: 30_000 });
  const d = q.data;

  return (
    <>
      <PageHeader
        title={t("Dashboard")}
        sub={d ? t("Updated {time}", { time: dateTime(d.ts).slice(11, 16) }) : undefined}
        right={
          <>
            <Button size="sm" onClick={() => setPicking(true)} disabled={!d?.nodes}>
              <FileChartColumn className="size-4" />{t("Generate report")}
            </Button>
            <IconButton title={t("Refresh")} onClick={() => qc.invalidateQueries({ queryKey: ["dashboard"] })}>
              <RefreshCw className={cx("size-4", q.isFetching && "animate-spin")} />
            </IconButton>
          </>
        }
      />
      {picking && <ReportPicker close={() => setPicking(false)} />}
      {!d ? (
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
          {Array.from({ length: 8 }, (_, i) => (
            <Skeleton key={i} className={cx("h-28 rounded-xl", i === 4 && "sm:col-span-2 xl:col-span-3 h-72")} />
          ))}
        </div>
      ) : (
        <div className="space-y-4">
          <Stats d={d} />
          <div className="grid grid-cols-1 gap-4 xl:grid-cols-3">
            <TrafficCard d={d} />
            <Card>
              <CardHeader title={t("Top traffic (24h)")} />
              <List empty={!d.traffic.top.length}>
                {d.traffic.top.map((r) => (
                  <NodeRow key={r.node.id} node={r.node} right={<span className="num text-xs">{bytes(r.rx + r.tx)}</span>}>
                    <div className="num mt-0.5 text-[11px] text-faint">
                      ↑ {bytes(r.tx)} · ↓ {bytes(r.rx)}
                    </div>
                  </NodeRow>
                ))}
              </List>
            </Card>
          </div>
          <div className="grid grid-cols-1 gap-4 lg:grid-cols-3">
            <RankCard title={t("Top CPU (24h average)")} icon={<Cpu className="size-4" />} rows={d.cpu_top} peakLabel={t("Peak")} />
            <RankCard title={t("Top memory (24h average)")} icon={<MemoryStick className="size-4" />} rows={d.mem_top} />
            <RankCard title={t("Disk usage")} icon={<HardDrive className="size-4" />} rows={d.disk} />
          </div>
          <PingCard d={d} />
          <div className="grid grid-cols-1 gap-4 lg:grid-cols-3">
            <Card>
              <CardHeader title={t("Offline nodes")} right={<Badge tone={d.offline.length ? "bad" : "ok"}>{d.offline.length}</Badge>} />
              <List empty={!d.offline.length} emptyText={t("All nodes are online")}>
                {d.offline.slice(0, 8).map((n) => (
                  <NodeRow key={n.id} node={n} right={<span className="text-xs text-faint">{t("{time} ago", { time: ago(n.since, d.ts) })}</span>} />
                ))}
              </List>
            </Card>
            <Card>
              <CardHeader title={t("Expiring soon")} right={<CalendarClock className="size-4 text-faint" />} />
              <List empty={!d.expiring.length} emptyText={t("Nothing expires in the next 7 days")}>
                {d.expiring.map((n) => {
                  const days = Math.ceil((n.expired_at - d.ts) / 86400);
                  return (
                    <NodeRow
                      key={n.id}
                      node={n}
                      right={
                        <Badge tone={days <= 0 ? "bad" : days <= 3 ? "warn" : "neutral"}>
                          {days <= 0 ? t("Expired") : t("{n} days left", { n: days })}
                        </Badge>
                      }
                    >
                      <div className="num mt-0.5 text-[11px] text-faint">{date(n.expired_at)}</div>
                    </NodeRow>
                  );
                })}
              </List>
            </Card>
            <AlertsCard d={d} />
          </div>
        </div>
      )}
    </>
  );
}

function ReportPicker({ close }: { close: () => void }) {
  const { t } = useI18n();
  const navigate = useNavigate();
  const nodes = usePublicNodes();
  const [uuid, setUuid] = useState("");
  const [range, setRange] = useState("7d");
  const selected = nodes.data?.find((n) => n.uuid === uuid) ?? nodes.data?.[0];
  return (
    <Modal open onClose={close} title={t("Server audit report")} footer={
      <>
        <Button onClick={close}>{t("Cancel")}</Button>
        <Button variant="primary" disabled={!selected} onClick={() => selected && navigate(adminPath(`nodes/${selected.uuid}/report?range=${range}`))}>
          {t("Generate report")}
        </Button>
      </>
    }>
      <div className="space-y-4">
        <Field label={t("Node")}>
          <Select autoFocus value={selected?.uuid ?? ""} onChange={(e) => setUuid(e.target.value)} disabled={!selected}>
            {nodes.data?.map((node) => <option key={node.uuid} value={node.uuid}>{[node.group, node.name].filter(Boolean).join(" / ")}</option>)}
          </Select>
        </Field>
        {nodes.error && <p role="alert" className="text-sm text-bad">{errorText(nodes.error)}</p>}
        <Tabs value={range} onChange={setRange} items={["24h", "7d", "30d"].map((r) => ({ value: r, label: r }))} />
      </div>
    </Modal>
  );
}

/** The latest notifications. One about a node comes with a small button to mute that node for a while. */
function AlertsCard({ d }: { d: DashboardData }) {
  const { t } = useI18n();
  const toast = useToast();
  const qc = useQueryClient();
  const muted = new Map(d.mutes.map((m) => [m.node_id, m]));
  const left = (m: Mute) => (m.until === null ? t("Until unmuted") : t("{time} left", { time: duration(m.until - d.ts, true) }));
  const unmute = async (id: number) => {
    try {
      await api.del(`/api/admin/mutes/${id}`);
      qc.invalidateQueries({ queryKey: ["dashboard"] });
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };
  return (
    <Card>
      <CardHeader
        title={t("Recent alerts")}
        right={
          <Link to={adminPath("audit")} className="text-xs text-muted hover:text-fg">
            {t("Audit log")}
          </Link>
        }
      />
      {d.mutes.length > 0 && (
        <div className="flex flex-wrap items-center gap-1.5 border-b border-line px-5 py-2">
          <BellOff className="size-3.5 shrink-0 text-faint" />
          {d.mutes.map((m) => (
            <button
              key={m.node_id}
              type="button"
              onClick={() => unmute(m.node_id)}
              title={t("Unmute")}
              className="group inline-flex h-6 items-center gap-1 rounded-full border border-line bg-panel-2 pr-1.5 pl-2 text-[11px] text-muted transition-colors hover:text-fg"
            >
              <span className="max-w-28 truncate">{m.node_name ?? `#${m.node_id}`}</span>
              <span className="num text-faint">{left(m)}</span>
              <X className="size-3 text-faint group-hover:text-fg" />
            </button>
          ))}
        </div>
      )}
      <List empty={!d.alerts.length} emptyText={t("No alerts yet")}>
        {d.alerts.map((a, i) => {
          const [title, body] = a.message.split(" | ");
          const nodeMuted = a.node_id != null && muted.has(a.node_id);
          return (
            <div key={i} className="px-5 py-2.5">
              <div className="flex items-center gap-2">
                <span className={cx("min-w-0 flex-1 truncate text-sm", a.muted && "text-muted")}>{title}</span>
                {a.muted && <Badge>{t("Muted")}</Badge>}
                <span className="num shrink-0 text-[11px] text-faint">{dateTime(a.ts).slice(5, 16)}</span>
                {a.node_id != null && !nodeMuted && <MuteButton nodeId={a.node_id} name={a.node_name ?? `#${a.node_id}`} className="-mr-1.5" />}
              </div>
              {body && <p className="mt-0.5 truncate text-xs text-faint">{body}</p>}
            </div>
          );
        })}
      </List>
    </Card>
  );
}

function Stats({ d }: { d: DashboardData }) {
  const { t } = useI18n();
  const r = d.resources;
  const share = d.nodes ? d.online / d.nodes : 1;
  const health = !d.nodes ? null : share >= 0.95 ? "ok" : share >= 0.75 ? "warn" : "bad";
  const mem = pct(r.mem_used, r.mem_total);
  const disk = pct(r.disk_used, r.disk_total);
  return (
    <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
      <Stat
        icon={<Server className="size-4" />}
        label={t("Online")}
        value={
          <>
            {d.online}
            <span className="text-base text-faint"> / {d.nodes}</span>
          </>
        }
        extra={
          health && (
            <Badge tone={health}>{health === "ok" ? t("Healthy") : health === "warn" ? t("Some offline") : t("Many offline")}</Badge>
          )
        }
      />
      <Stat
        icon={<Cpu className="size-4" />}
        label={t("CPU")}
        value={`${r.cpu.toFixed(1)}%`}
        extra={<span className="text-xs text-faint">{t("{n} cores", { n: r.cores })}</span>}
        bar={r.cpu}
      />
      <Stat
        icon={<MemoryStick className="size-4" />}
        label={t("Memory")}
        value={`${mem.toFixed(1)}%`}
        extra={<span className="num text-xs text-faint">{`${bytes(r.mem_used)} / ${bytes(r.mem_total)}`}</span>}
        bar={mem}
      />
      <Stat
        icon={<Database className="size-4" />}
        label={t("Disk")}
        value={`${disk.toFixed(1)}%`}
        extra={<span className="num text-xs text-faint">{`${bytes(r.disk_used)} / ${bytes(r.disk_total)}`}</span>}
        bar={disk}
      />
    </div>
  );
}

function Stat({ icon, label, value, extra, bar }: { icon: ReactNode; label: string; value: ReactNode; extra?: ReactNode; bar?: number }) {
  return (
    <Card className="dashboard-stat p-4">
      <div className="flex items-center gap-2 text-xs text-muted">
        {icon}
        {label}
      </div>
      <div className="num mt-2 text-2xl font-semibold tracking-tight">{value}</div>
      <div className="mt-1.5 flex min-h-5 items-center">{extra}</div>
      {bar !== undefined && <Bar value={bar} color={levelColor(bar)} className="mt-2" />}
    </Card>
  );
}

function TrafficCard({ d }: { d: DashboardData }) {
  const { t } = useI18n();
  const tr = d.traffic;
  return (
    <Card className="xl:col-span-2">
      <CardHeader
        title={t("Bandwidth (24h, all nodes)")}
        right={
          <span className="num text-xs text-muted">
            ↑ {bytes(tr.total_tx)} · ↓ {bytes(tr.total_rx)}
          </span>
        }
      />
      <div className="p-3">
        {tr.ts.length > 1 ? (
          <TimeChart
            ts={tr.ts}
            height={220}
            format={(v) => speed(v)}
            series={[
              { label: t("Upload"), color: "var(--accent)", values: tr.tx, fill: true },
              { label: t("Download"), color: "#5b8def", values: tr.rx, fill: true },
            ]}
          />
        ) : (
          <p className="py-16 text-center text-sm text-faint">{t("No data yet")}</p>
        )}
      </div>
    </Card>
  );
}

function RankCard({ title, icon, rows, peakLabel }: { title: string; icon: ReactNode; rows: Ranked[]; peakLabel?: string }) {
  return (
    <Card>
      <CardHeader title={title} right={<span className="text-faint">{icon}</span>} />
      <List empty={!rows.length}>
        {rows.map((r) => (
          <NodeRow key={r.id} node={r} right={<span className="num text-xs">{r.value.toFixed(1)}%</span>}>
            <Bar value={r.value} color={levelColor(r.value)} className="mt-1.5" />
            {peakLabel && r.peak !== undefined && (
              <div className="num mt-1 text-[11px] text-faint">
                {peakLabel} {r.peak.toFixed(1)}%
              </div>
            )}
          </NodeRow>
        ))}
      </List>
    </Card>
  );
}

function PingCard({ d }: { d: DashboardData }) {
  const { t } = useI18n();
  const col = (title: string, rows: PingStat[], value: (p: PingStat) => string, tone: "ok" | "warn" | "bad") => (
    <div className="min-w-0">
      <div className="px-5 pt-3 pb-1 text-xs font-medium text-muted">{title}</div>
      <List empty={!rows.length}>
        {rows.map((p) => (
          <NodeRow key={`${p.node.id}-${p.task}`} node={p.node} right={<Badge tone={tone}>{value(p)}</Badge>}>
            <div className="mt-0.5 truncate text-[11px] text-faint">
              {p.task} · {p.avg.toFixed(1)} ms
            </div>
          </NodeRow>
        ))}
      </List>
    </div>
  );
  return (
    <Card>
      <CardHeader title={t("Latency (24h)")} right={<Activity className="size-4 text-faint" />} />
      <div className="grid grid-cols-1 divide-line md:grid-cols-3 md:divide-x">
        {col(t("Most stable"), d.ping.stable, (p) => `±${(p.jitter * 100).toFixed(0)}%`, "ok")}
        {col(t("Least stable"), d.ping.unstable, (p) => `±${(p.jitter * 100).toFixed(0)}%`, "warn")}
        {col(t("Highest packet loss"), d.ping.loss, (p) => `${(p.loss * 100).toFixed(1)}%`, "bad")}
      </div>
    </Card>
  );
}

function List({ empty, emptyText, children }: { empty: boolean; emptyText?: string; children: ReactNode }) {
  const { t } = useI18n();
  if (empty)
    return (
      <div className="px-5 py-8 text-center text-xs text-faint">{emptyText ?? t("No data yet")}</div>
    );
  return <div className="divide-y divide-line">{children}</div>;
}

function NodeRow({ node, right, children }: { node: NodeRef; right?: ReactNode; children?: ReactNode }) {
  return (
    <Link to={`/node/${node.uuid}`} className="block px-5 py-2.5 transition-colors hover:bg-panel-2/60">
      <div className="flex items-center gap-2">
        <RegionFlag code={node.region} />
        <span className="min-w-0 flex-1 truncate text-sm">{node.name}</span>
        {right}
      </div>
      {children}
    </Link>
  );
}
