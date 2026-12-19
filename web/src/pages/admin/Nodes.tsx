import { useEffect, useState } from "react";
import { motion } from "motion/react";
import { useNavigate } from "react-router";
import { adminPath } from "../../lib/adminBase";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowDown, ArrowUp, ArrowUpCircle, Check, FileChartColumn, GripVertical, Loader2, Pencil, Plus, RotateCcw, Terminal, Trash2 } from "lucide-react";
import { api, type AdminNode, type AgentReleaseInfo, type TrafficReset } from "../../lib/api";
import { bytes, date, duration, trafficUsed } from "../../lib/format";
import { osLabel } from "../../lib/os";
import { OsLogo } from "../../components/OsLogo";
import { useNow, useAdminNodes } from "../../lib/hooks";
import { useI18n } from "../../lib/i18n";
import { live, useLive } from "../../lib/live";
import {
  Badge,
  Button,
  Card,
  Code,
  CopyButton,
  Empty,
  Field,
  IconButton,
  Input,
  Modal,
  Select,
  Spinner,
  StatusDot,
  Switch,
  Tabs,
  Textarea,
  cx,
  errorText,
  useConfirm,
  useToast,
} from "../../components/ui";
import { RegionFlag } from "../../components/RegionFlag";
import { useDragReorder } from "../../components/reorder";
import { PageHeader } from "./AdminLayout";

const GB = 1024 ** 3;

export default function Nodes() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const confirm = useConfirm();
  const nodes = useAdminNodes(15_000);
  const navigate = useNavigate();
  const lv = useLive();
  const now = useNow(10_000);
  const [editing, setEditing] = useState<AdminNode | "new" | null>(null);
  const [installing, setInstalling] = useState<AdminNode | null>(null);
  const release = useQuery({ queryKey: ["agent-release"], queryFn: () => api.get<AgentReleaseInfo>("/api/admin/agent-release") });
  useEffect(() => live.onMeta(() => qc.invalidateQueries({ queryKey: ["admin-nodes"] })), [qc]);

  // Drag a row by its handle to reorder; saved as weights 1..n (the home page order too).
  const saveOrder = async (order: string[]) => {
    const byUuid = new Map((nodes.data ?? []).map((n) => [n.uuid, n]));
    const next = order.flatMap((u, i) => {
      const n = byUuid.get(u);
      return n ? [{ ...n, weight: i + 1 }] : [];
    });
    qc.setQueryData(["admin-nodes"], next);
    try {
      await api.post("/api/admin/nodes/order", next.map((n) => ({ id: n.id, weight: n.weight })));
      toast(t("Order saved"));
      qc.invalidateQueries({ queryKey: ["public-nodes"] });
    } catch (e) {
      toast(errorText(e), "bad");
      qc.invalidateQueries({ queryKey: ["admin-nodes"] });
    }
  };
  const drag = useDragReorder({ ids: (nodes.data ?? []).map((n) => n.uuid), enabled: (nodes.data?.length ?? 0) > 1, onCommit: saveOrder });
  const rows = drag.order ? drag.order.flatMap((u) => nodes.data?.find((n) => n.uuid === u) ?? []) : (nodes.data ?? []);

  const refreshSoon = () => {
    qc.invalidateQueries({ queryKey: ["admin-nodes"] });
    setTimeout(() => qc.invalidateQueries({ queryKey: ["admin-nodes"] }), 4000);
  };
  const upgrade = async (n: AdminNode) => {
    try {
      await api.post(`/api/admin/nodes/${n.id}/upgrade`);
      toast(t("Upgrade sent to {name}", { name: n.name }));
      refreshSoon();
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };
  const upgradeAll = async () => {
    try {
      const r = await api.post<{ sent: number }>("/api/admin/nodes/upgrade-all");
      toast(t("Upgrade sent to {n} nodes", { n: r.sent }));
      refreshSoon();
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };
  const outdated = nodes.data?.filter((n) => n.upgrade_available && n.can_upgrade && n.online).length ?? 0;

  const remove = async (n: AdminNode) => {
    if (!(await confirm({ title: t("Delete this node and all its history?"), body: n.name, confirmText: t("Delete"), danger: true }))) return;
    try {
      await api.del(`/api/admin/nodes/${n.id}`);
      qc.invalidateQueries({ queryKey: ["admin-nodes"] });
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };

  return (
    <>
      <PageHeader
        title={t("Nodes")}
        sub={
          release.data?.latest
            ? t("Latest agent: {v}", { v: release.data.latest.version })
            : undefined
        }
        right={
          <>
            {outdated > 0 && (
              <Button onClick={upgradeAll}>
                <ArrowUpCircle className="size-4" />
                {t("Upgrade all")} ({outdated})
              </Button>
            )}
            <Button variant="primary" onClick={() => setEditing("new")}>
              <Plus className="size-4" />
              {t("Add node")}
            </Button>
          </>
        }
      />
      <Card className="overflow-x-auto">
        {nodes.isLoading ? (
          <div className="flex justify-center py-14">
            <Spinner />
          </div>
        ) : !nodes.data?.length ? (
          <Empty title={t("No nodes yet")}>{t("Add a node in the admin panel to get started.")}</Empty>
        ) : (
          <table className="w-full text-sm md:min-w-[760px]">
            <thead>
              <tr className="border-b border-line text-left text-xs text-muted">
                <th className="w-8 py-2.5 pl-2" aria-label={t("Order")} />
                <th className="px-2 py-2.5 font-medium">{t("Name")}</th>
                <th className="px-3 py-2.5 font-medium">{t("Status")}</th>
                <th className="hidden px-3 py-2.5 font-medium md:table-cell">IP</th>
                <th className="hidden px-3 py-2.5 font-medium md:table-cell">{t("System")}</th>
                <th className="hidden px-3 py-2.5 font-medium md:table-cell">{t("Traffic")}</th>
                <th className="hidden px-3 py-2.5 font-medium md:table-cell">{t("Expires")}</th>
                <th className="sticky right-0 bg-panel px-4 py-2.5 text-right font-medium">{t("Actions")}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((n) => {
                const l = lv.nodes[n.uuid];
                const online = l?.online ?? n.online;
                const used = trafficUsed(n.traffic_limit_type, l?.cycle_rx ?? n.cycle_rx, l?.cycle_tx ?? n.cycle_tx);
                return (
                  <motion.tr
                    key={n.id}
                    layout="position"
                    transition={{ type: "spring", stiffness: 500, damping: 40 }}
                    {...drag.item(n.uuid)}
                    className={cx("border-b border-line last:border-0", drag.dragging === n.uuid && "relative z-10 bg-panel-2 shadow-lg")}
                  >
                    <td className="py-3 pl-2 align-middle">
                      <span
                        {...drag.handle(n.uuid)}
                        title={t("Drag to reorder")}
                        className="inline-flex size-7 items-center justify-center rounded-md text-faint hover:bg-panel-2 hover:text-fg"
                      >
                        <GripVertical className="size-4" />
                      </span>
                    </td>
                    <td className="px-2 py-3">
                      <div className="flex items-center gap-2">
                        <RegionFlag code={n.region} />
                        <span className="font-medium">{n.name}</span>
                        {n.hidden && <Badge>{t("Hidden")}</Badge>}
                      </div>
                      <div className="mt-0.5 flex gap-1 text-xs text-faint">
                        {n.group_name && <span>{n.group_name}</span>}
                        {n.tags.length > 0 && <span>· {n.tags.join(", ")}</span>}
                      </div>
                    </td>
                    <td className="px-3">
                      <div className="flex items-center gap-2 text-xs">
                        <StatusDot online={online} />
                        {online ? (
                          <span>{t("Online")}</span>
                        ) : n.last_seen ? (
                          <span className="text-muted">{duration(now - n.last_seen, true)}</span>
                        ) : (
                          <span className="text-faint">{t("Never connected")}</span>
                        )}
                      </div>
                    </td>
                    <td className="num hidden px-3 font-mono text-xs text-muted md:table-cell">
                      <div>{n.ipv4 ?? ""}</div>
                      <div className="max-w-[180px] truncate">{n.ipv6 ?? ""}</div>
                    </td>
                    <td className="hidden px-3 text-xs md:table-cell">
                      {n.os ? (
                        <>
                          <div className="inline-flex items-center gap-1.5">
                            <OsLogo os={n.os} className="size-3.5" />
                            {osLabel(n.os)}
                          </div>
                          <div className="flex items-center gap-1.5 text-faint">
                            {n.agent_version}
                            {n.upgrade_available &&
                              (n.can_upgrade && online ? (
                                <button onClick={() => upgrade(n)} className="font-medium text-accent hover:underline">
                                  {t("Upgrade")}
                                </button>
                              ) : (
                                <Badge tone="warn">{t("Update available")}</Badge>
                              ))}
                          </div>
                          {n.upgrade && <UpgradeLine u={n.upgrade} />}
                        </>
                      ) : (
                        <span className="text-faint">–</span>
                      )}
                    </td>
                    <td className="num hidden px-3 text-xs md:table-cell">
                      {bytes(used)}
                      {n.traffic_limit > 0 && <span className="text-faint"> / {bytes(n.traffic_limit, 0)}</span>}
                    </td>
                    <td className="num hidden px-3 text-xs md:table-cell">{n.expired_at ? date(n.expired_at) : <span className="text-faint">–</span>}</td>
                    <td className="sticky right-0 bg-panel px-4">
                      <div className="flex justify-end gap-0.5">
                        <IconButton
                          title={t("Generate report")}
                          aria-label={t("Generate report for {name}", { name: n.name })}
                          onClick={() => navigate(adminPath(`nodes/${n.uuid}/report`))}
                        >
                          <FileChartColumn className="size-4" />
                        </IconButton>
                        <IconButton title={t("Install agent")} onClick={() => setInstalling(n)}>
                          <Terminal className="size-4" />
                        </IconButton>
                        <IconButton title={t("Edit")} onClick={() => setEditing(n)}>
                          <Pencil className="size-4" />
                        </IconButton>
                        <IconButton title={t("Delete")} onClick={() => remove(n)} className="hover:text-bad">
                          <Trash2 className="size-4" />
                        </IconButton>
                      </div>
                    </td>
                  </motion.tr>
                );
              })}
            </tbody>
          </table>
        )}
      </Card>
      {editing && (
        <NodeEditor
          node={editing === "new" ? null : editing}
          onClose={() => setEditing(null)}
          onSaved={(n, created) => {
            setEditing(null);
            qc.invalidateQueries({ queryKey: ["admin-nodes"] });
            if (created) setInstalling(n);
          }}
        />
      )}
      {installing && <InstallDialog node={installing} onClose={() => setInstalling(null)} />}
    </>
  );
}

function UpgradeLine({ u }: { u: NonNullable<AdminNode["upgrade"]> }) {
  const { t } = useI18n();
  if (u.ok === null)
    return (
      <div className="mt-0.5 flex items-center gap-1 text-[11px] text-info">
        <Loader2 className="size-3 animate-spin" />
        {t("Upgrading to {v}", { v: u.version })}
      </div>
    );
  return u.ok ? (
    <div className="mt-0.5 inline-flex items-center gap-1 text-[11px] text-ok">
      <Check className="size-3" />
      {u.version}
    </div>
  ) : (
    <div className="mt-0.5 max-w-[220px] truncate text-[11px] text-bad" title={u.message}>
      {t("Upgrade failed")}: {u.message}
    </div>
  );
}

interface Draft {
  name: string;
  group_name: string;
  tags: string;
  weight: number;
  hidden: boolean;
  remark: string;
  public_remark: string;
  price: number;
  currency: string;
  billing_cycle: number;
  expired_at: string;
  auto_renew: boolean;
  traffic_limit_gb: number;
  traffic_limit_type: string;
  traffic_reset: TrafficReset;
  traffic_reset_day: number;
  traffic_reset_days: number;
  traffic_persist: boolean;
}

function toDraft(n: AdminNode | null): Draft {
  return {
    name: n?.name ?? "",
    group_name: n?.group_name ?? "",
    tags: n?.tags.join(", ") ?? "",
    weight: n?.weight ?? 0,
    hidden: n?.hidden ?? false,
    remark: n?.remark ?? "",
    public_remark: n?.public_remark ?? "",
    price: n?.price ?? 0,
    currency: n?.currency ?? "$",
    billing_cycle: n?.billing_cycle ?? 30,
    expired_at: n?.expired_at ? date(n.expired_at) : "",
    auto_renew: n?.auto_renew ?? false,
    traffic_limit_gb: n ? Math.round((n.traffic_limit / GB) * 100) / 100 : 0,
    traffic_limit_type: n?.traffic_limit_type ?? "sum",
    traffic_reset: n?.traffic_reset ?? "none",
    traffic_reset_day: n?.traffic_reset_day ?? 1,
    traffic_reset_days: n?.traffic_reset_days ?? 30,
    traffic_persist: n?.traffic_persist ?? false,
  };
}

function NodeEditor({ node, onClose, onSaved }: { node: AdminNode | null; onClose: () => void; onSaved: (n: AdminNode, created: boolean) => void }) {
  const { t } = useI18n();
  const toast = useToast();
  const [d, setD] = useState<Draft>(() => toDraft(node));
  const [tab, setTab] = useState<"basic" | "billing" | "traffic">("basic");
  const [busy, setBusy] = useState(false);
  const set = <K extends keyof Draft>(k: K, v: Draft[K]) => setD((p) => ({ ...p, [k]: v }));

  const save = async () => {
    setBusy(true);
    const body = {
      name: d.name,
      group_name: d.group_name,
      tags: d.tags.split(/[,，]/).map((s) => s.trim()).filter(Boolean),
      weight: Number(d.weight) || 0,
      hidden: d.hidden,
      remark: d.remark,
      public_remark: d.public_remark,
      price: Number(d.price) || 0,
      currency: d.currency,
      billing_cycle: Number(d.billing_cycle),
      expired_at: d.expired_at ? Math.floor(new Date(`${d.expired_at}T00:00:00`).getTime() / 1000) : null,
      auto_renew: d.auto_renew,
      traffic_limit: Math.round((Number(d.traffic_limit_gb) || 0) * GB),
      traffic_limit_type: d.traffic_limit_type,
      traffic_reset: d.traffic_reset,
      traffic_reset_day: Number(d.traffic_reset_day) || 1,
      traffic_reset_days: Number(d.traffic_reset_days) || 30,
      traffic_persist: d.traffic_persist,
    };
    try {
      const saved = node ? await api.put<AdminNode>(`/api/admin/nodes/${node.id}`, body) : await api.post<AdminNode>("/api/admin/nodes", body);
      onSaved(saved, !node);
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      open
      onClose={onClose}
      title={node ? `${t("Edit")} · ${node.name}` : t("Add node")}
      footer={
        <>
          <Button onClick={onClose}>{t("Cancel")}</Button>
          <Button variant="primary" loading={busy} onClick={save} disabled={!d.name.trim()}>
            {node ? t("Save") : t("Create")}
          </Button>
        </>
      }
    >
      <Tabs
        value={tab}
        onChange={setTab}
        className="mb-4"
        items={[
          { value: "basic", label: t("Basic") },
          { value: "billing", label: t("Billing") },
          { value: "traffic", label: t("Traffic") },
        ]}
      />
      {tab === "basic" && (
        <div className="grid gap-3.5 sm:grid-cols-2">
          <Field label={t("Name")} className="sm:col-span-2">
            <Input autoFocus value={d.name} onChange={(e) => set("name", e.target.value)} />
          </Field>
          <Field label={t("Group")}>
            <Input value={d.group_name} onChange={(e) => set("group_name", e.target.value)} />
          </Field>
          <Field label={t("Weight")} hint={t("Lower comes first")}>
            <Input type="number" value={d.weight} onChange={(e) => set("weight", Number(e.target.value))} />
          </Field>
          <Field label={t("Tags")} hint={t("Comma separated")} className="sm:col-span-2">
            <Input value={d.tags} onChange={(e) => set("tags", e.target.value)} />
          </Field>
          <Field label={t("Public remark")} className="sm:col-span-2">
            <Input value={d.public_remark} onChange={(e) => set("public_remark", e.target.value)} />
          </Field>
          <Field label={t("Private remark")} className="sm:col-span-2">
            <Textarea rows={2} value={d.remark} onChange={(e) => set("remark", e.target.value)} />
          </Field>
          <div className="sm:col-span-2">
            <Switch checked={d.hidden} onChange={(v) => set("hidden", v)} label={t("Hide from public page")} />
          </div>
        </div>
      )}
      {tab === "billing" && (
        <div className="grid gap-3.5 sm:grid-cols-2">
          <Field label={t("Price")}>
            <Input type="number" step="0.01" value={d.price} onChange={(e) => set("price", Number(e.target.value))} />
          </Field>
          <Field label={t("Currency")}>
            <Select value={d.currency} onChange={(e) => set("currency", e.target.value)}>
              {["$", "¥", "€", "£", "HK$", "₩", "₽"].map((c) => (
                <option key={c}>{c}</option>
              ))}
            </Select>
          </Field>
          <Field label={t("Billing cycle")}>
            <Select value={d.billing_cycle} onChange={(e) => set("billing_cycle", Number(e.target.value))}>
              <option value={30}>{t("Monthly")}</option>
              <option value={90}>{t("Quarterly")}</option>
              <option value={180}>{t("Semi-annually")}</option>
              <option value={365}>{t("Yearly")}</option>
              <option value={0}>{t("One-time")}</option>
            </Select>
          </Field>
          <Field label={t("Expiry date")}>
            <Input type="date" value={d.expired_at} onChange={(e) => set("expired_at", e.target.value)} />
          </Field>
          <div className="sm:col-span-2">
            <Switch checked={d.auto_renew} onChange={(v) => set("auto_renew", v)} label={t("Auto renew")} />
          </div>
        </div>
      )}
      {tab === "traffic" && (
        <div className="space-y-4">
          <div className="grid gap-3.5 sm:grid-cols-2">
            <Field label={t("Reset schedule")} className="sm:col-span-2">
              <Select value={d.traffic_reset} onChange={(e) => set("traffic_reset", e.target.value as TrafficReset)}>
                <option value="none">{t("Never (default)")}</option>
                <option value="monthly">{t("On a day of every month")}</option>
                <option value="days">{t("Every N days")}</option>
              </Select>
            </Field>
            {d.traffic_reset === "monthly" && (
              <Field label={t("Reset day")} hint={t("Days past the end of a month reset on its last day.")}>
                <Input type="number" min={1} max={31} value={d.traffic_reset_day} onChange={(e) => set("traffic_reset_day", Number(e.target.value))} />
              </Field>
            )}
            {d.traffic_reset === "days" && (
              <Field label={t("Period (days)")} hint={t("Counted from the start of the current period.")}>
                <Input type="number" min={1} max={3650} value={d.traffic_reset_days} onChange={(e) => set("traffic_reset_days", Number(e.target.value))} />
              </Field>
            )}
            <div className="space-y-1.5 sm:col-span-2">
              <Switch checked={d.traffic_persist} onChange={(v) => set("traffic_persist", v)} label={t("Keep counting across reboots")} />
              <p className="text-xs text-faint">
                {t("Off: the figure matches the system's network interface counters and starts over when the server reboots. On: traffic keeps adding up until the next reset.")}
              </p>
            </div>
            <Field label={t("Limit (GB, 0 = unlimited)")}>
              <Input type="number" min={0} value={d.traffic_limit_gb} onChange={(e) => set("traffic_limit_gb", Number(e.target.value))} />
            </Field>
            <Field label={t("Traffic accounting")}>
              <Select value={d.traffic_limit_type} onChange={(e) => set("traffic_limit_type", e.target.value)}>
                <option value="sum">{t("Upload + download")}</option>
                <option value="max">{t("Max of up/down")}</option>
                <option value="min">{t("Min of up/down")}</option>
                <option value="up">{t("Upload only")}</option>
                <option value="down">{t("Download only")}</option>
              </Select>
            </Field>
          </div>
          {node && <TrafficTools node={node} />}
        </div>
      )}
    </Modal>
  );
}

/** Current period figures with manual reset and calibration. */
function TrafficTools({ node }: { node: AdminNode }) {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const confirm = useConfirm();
  const [calibrating, setCalibrating] = useState(false);
  const [rx, setRx] = useState(() => String(Math.round((node.cycle_rx / GB) * 100) / 100));
  const [tx, setTx] = useState(() => String(Math.round((node.cycle_tx / GB) * 100) / 100));
  const [since, setSince] = useState(() => (node.period_at ? date(node.period_at) : ""));
  const [busy, setBusy] = useState(false);
  const refresh = () => qc.invalidateQueries({ queryKey: ["admin-nodes"] });
  const reset = async () => {
    const ok = await confirm({
      title: t("Reset traffic now?"),
      body: t("The current period ends and counting starts again from zero."),
      confirmText: t("Reset now"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.post(`/api/admin/nodes/${node.id}/traffic/reset`);
      toast(t("Traffic reset"));
      refresh();
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };
  const calibrate = async () => {
    setBusy(true);
    try {
      const at = since ? Math.floor(new Date(`${since}T00:00:00`).getTime() / 1000) : undefined;
      await api.post(`/api/admin/nodes/${node.id}/traffic/calibrate`, {
        rx: Math.round((Number(rx) || 0) * GB),
        tx: Math.round((Number(tx) || 0) * GB),
        period_at: at && at !== node.period_at ? at : undefined,
      });
      toast(t("Saved"));
      setCalibrating(false);
      refresh();
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="rounded-lg border border-line bg-panel-2 p-3.5 text-xs">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
        <span className="text-muted">{t("Current period")}</span>
        <span className="num inline-flex items-center gap-1">
          <ArrowUp className="size-3 text-info" />
          {bytes(node.cycle_tx)}
        </span>
        <span className="num inline-flex items-center gap-1">
          <ArrowDown className="size-3 text-ok" />
          {bytes(node.cycle_rx)}
        </span>
        {node.period_at > 0 && <span className="text-faint">{t("Since {date}", { date: date(node.period_at) })}</span>}
      </div>
      <div className="mt-2.5 flex flex-wrap gap-2">
        <Button size="sm" onClick={() => setCalibrating(!calibrating)}>
          {t("Calibrate")}
        </Button>
        <Button size="sm" variant="ghost" onClick={reset}>
          <RotateCcw className="size-3.5" />
          {t("Reset now")}
        </Button>
      </div>
      {calibrating && (
        <div className="mt-3 space-y-2.5 border-t border-line pt-3">
          <p className="text-faint">{t("Enter the figures from your provider's control panel. Saved immediately, separately from the form.")}</p>
          <div className="grid gap-2.5 sm:grid-cols-3">
            <Field label={t("Upload (GB)")}>
              <Input type="number" min={0} step="0.01" value={tx} onChange={(e) => setTx(e.target.value)} />
            </Field>
            <Field label={t("Download (GB)")}>
              <Input type="number" min={0} step="0.01" value={rx} onChange={(e) => setRx(e.target.value)} />
            </Field>
            <Field label={t("Period started")}>
              <Input type="date" value={since} onChange={(e) => setSince(e.target.value)} />
            </Field>
          </div>
          <Button size="sm" variant="primary" loading={busy} onClick={calibrate}>
            {t("Apply")}
          </Button>
        </div>
      )}
    </div>
  );
}

interface InstallInfo {
  command: string;
  windows_command: string;
  endpoint: string;
  token: string;
  script_url: string;
  windows_script_url: string;
  mirror_available: boolean;
}

/** Complete removal without downloading anything: service, binary, config, state and logs. */
const UNINSTALL_SYSTEMD =
  "sudo systemctl disable --now vespera-agent; sudo rm -f /etc/systemd/system/vespera-agent.service && sudo systemctl daemon-reload && sudo rm -rf /opt/vespera-agent /var/lib/vespera-agent /etc/vespera-agent.env";
const UNINSTALL_OPENRC =
  "sudo rc-service vespera-agent stop; sudo rc-update del vespera-agent default; sudo rm -f /etc/init.d/vespera-agent && sudo rm -rf /opt/vespera-agent /var/lib/vespera-agent /etc/vespera-agent.env /var/log/vespera-agent.log";
/** The same on Windows, in an elevated PowerShell. */
const UNINSTALL_WINDOWS =
  'Stop-Service vespera-agent -Force -ErrorAction SilentlyContinue; sc.exe delete vespera-agent; Remove-Item -Recurse -Force -ErrorAction SilentlyContinue "$env:ProgramFiles\\Vespera Agent", "$env:ProgramData\\vespera-agent"';

/** Windows PowerShell 5.1 on older systems does not offer TLS 1.2 (3072), which GitHub requires. */
const PS_TLS12 = "[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor 3072; ";

type Platform = "linux" | "windows";

function InstallDialog({ node, onClose }: { node: AdminNode; onClose: () => void }) {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const confirm = useConfirm();
  const [mirror, setMirror] = useState(false);
  const [disableSsh, setDisableSsh] = useState(false);
  const [insecure, setInsecure] = useState(false);
  const [reportInterval, setReportInterval] = useState(1);
  const [tab, setTab] = useState<"install" | "uninstall">("install");
  // Start on the platform the agent last reported, Linux for a node never seen.
  const [platform, setPlatform] = useState<Platform>(/windows/i.test(node.os) ? "windows" : "linux");
  const windows = platform === "windows";
  const params = new URLSearchParams({
    mirror: String(mirror),
    disable_ssh: String(disableSsh),
    insecure: String(insecure),
    interval: String(reportInterval),
  });
  const q = useQuery({
    queryKey: ["install", node.id, params.toString()],
    queryFn: () => api.get<InstallInfo>(`/api/admin/nodes/${node.id}/install?${params}`),
  });
  const reset = async () => {
    if (!(await confirm({ title: t("Reset token"), body: t("Resetting disconnects the current agent. Continue?"), danger: true }))) return;
    try {
      await api.post(`/api/admin/nodes/${node.id}/token`);
      qc.invalidateQueries({ queryKey: ["install", node.id] });
      qc.invalidateQueries({ queryKey: ["admin-nodes"] });
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };
  return (
    <Modal open wide onClose={onClose} title={`${t("Install agent")} · ${node.name}`} footer={<Button onClick={onClose}>{t("Close")}</Button>}>
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <Tabs
          value={tab}
          onChange={setTab}
          items={[
            { value: "install", label: t("Install") },
            { value: "uninstall", label: t("Uninstall") },
          ]}
        />
        <Tabs
          value={platform}
          onChange={setPlatform}
          items={[
            { value: "linux", label: <><OsLogo os="Linux" className="size-3.5" />Linux</> },
            { value: "windows", label: <><OsLogo os="Windows" className="size-3.5" />Windows</> },
          ]}
        />
      </div>
      {tab === "uninstall" ? (
        windows ? (
          <div className="space-y-4">
            <p className="text-xs text-muted">
              {t("Run in an elevated PowerShell to remove the agent completely: service, program, configuration, state and logs.")}
            </p>
            <CommandBlock label={t("Without downloading the script")} command={UNINSTALL_WINDOWS} />
            {q.data && (
              <CommandBlock
                label={t("Using the install script")}
                command={`${PS_TLS12}& ([scriptblock]::Create((irm '${q.data.windows_script_url}'))) -Uninstall`}
              />
            )}
          </div>
        ) : (
          <div className="space-y-4">
            <p className="text-xs text-muted">
              {t("Run on the server as root to remove the agent completely: service, binary, configuration, state and logs.")}
            </p>
            <CommandBlock label={`${t("Without downloading the script")} · systemd`} command={UNINSTALL_SYSTEMD} />
            <CommandBlock label={`${t("Without downloading the script")} · OpenRC`} command={UNINSTALL_OPENRC} />
            {q.data && (
              <CommandBlock
                label={t("Using the install script")}
                command={`curl -fsSL '${q.data.script_url}' | sudo bash -s -- --uninstall`}
              />
            )}
          </div>
        )
      ) : (
        <div className="space-y-4">
          <div className="flex flex-wrap gap-x-5 gap-y-2.5">
            {q.data?.mirror_available && <Switch checked={mirror} onChange={setMirror} label={t("Use download mirror")} />}
            {!windows && <Switch checked={disableSsh} onChange={setDisableSsh} label={t("Disable SSH monitoring")} />}
            <Switch checked={insecure} onChange={setInsecure} label={t("Skip TLS verification")} />
            <label className="flex items-center gap-2 text-sm">
              {t("Report interval (s)")}
              <Input type="number" min={0.5} step={0.5} value={reportInterval} onChange={(e) => setReportInterval(Number(e.target.value))} className="h-8 w-20" />
            </label>
          </div>
          <div>
            <div className="mb-1.5 flex items-center justify-between">
              <span className="text-xs text-muted">
                {windows ? t("Run this in PowerShell opened with Run as administrator:") : t("Run this on the server as root:")}
              </span>
              {q.data && <CopyButton text={windows ? q.data.windows_command : q.data.command} />}
            </div>
            {q.data ? <Code>{windows ? q.data.windows_command : q.data.command}</Code> : <Spinner />}
          </div>
          {windows && (
            <p className="text-xs text-muted">
              {t("Windows 10 / Server 2016 or newer; the agent runs as the vespera-agent service. Logs:")}{" "}
              <code className="font-mono text-fg">{"C:\\ProgramData\\vespera-agent\\agent.log"}</code>
              {". "}
              {t("SSH login monitoring and load average are not available on Windows.")}
            </p>
          )}
          {q.data && (
            <div className="flex flex-wrap items-center gap-2 rounded-lg border border-line bg-panel-2 px-3 py-2 text-xs">
              <span className="text-muted">Token</span>
              <code className="font-mono text-fg">{q.data.token}</code>
              <div className="ml-auto flex gap-2">
                <CopyButton text={q.data.token} label={t("Copy token")} />
                <Button size="sm" variant="danger" onClick={reset}>
                  {t("Reset token")}
                </Button>
              </div>
            </div>
          )}
        </div>
      )}
    </Modal>
  );
}

function CommandBlock({ label, command }: { label: string; command: string }) {
  return (
    <div>
      <div className="mb-1.5 flex items-center justify-between">
        <span className="text-xs text-muted">{label}</span>
        <CopyButton text={command} />
      </div>
      <Code>{command}</Code>
    </div>
  );
}
