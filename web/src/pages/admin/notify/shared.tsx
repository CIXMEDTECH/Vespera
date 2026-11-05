import { useEffect, useState, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type AdminNode, type Channel, type PingTask, type Rule } from "../../../lib/api";
import { useI18n } from "../../../lib/i18n";
import { Button, Field, Input, Modal, Select, Switch, Textarea, errorText, useConfirm, useToast } from "../../../components/ui";
import { NodeSelector, selectionSummary } from "../../../components/NodeSelector";

export const RULE_LABEL: Record<Rule["kind"], string> = {
  offline: "Node offline",
  load: "High load",
  ping: "Latency / packet loss",
  expiry: "Expiry reminder",
  traffic: "Traffic quota",
  ssh_login: "SSH login",
  ssh_bruteforce: "SSH brute force",
  admin_login: "Admin login",
  traffic_report: "Traffic report",
};

const RULE_VARS: Record<Rule["kind"], string> = {
  offline: "{node} {duration} {time} {diagnosis}",
  load: "{node} {metric} {avg} {peak} {ratio} {threshold} {duration} {time}",
  ping: "{node} {task} {metric} {value} {threshold} {duration} {time}",
  expiry: "{node} {expire_date} {days}",
  traffic: "{node} {used} {limit} {percent} {cycle_start}",
  ssh_login: "{node} {user} {ip} {port} {method} {key_fp} {time}",
  ssh_bruteforce: "{node} {count} {duration} {top_ips}",
  admin_login: "{user} {ip} {location} {country} {user_agent} {count} {time}",
  traffic_report: "{period_name} {period} {lines} {nodes} {total_tx} {total_rx} {total}",
};

/** Saved with new rules, so what the form shows is what the engine uses. */
const DEFAULT_PARAMS: Partial<Record<Rule["kind"], Record<string, unknown>>> = {
  load: { metric: "cpu", threshold: 90, duration_s: 600, ratio: 0.8, notify_recover: true },
  ping: { metric: "latency", threshold: 200, duration_s: 300, notify_recover: true },
  traffic_report: { daily: true, weekly: false, monthly: true, hour: 9, weekday: 1 },
};

/** Rule kinds that watch a value against a threshold. */
const THRESHOLD_KINDS: Rule["kind"][] = ["load", "ping"];

/** Rule kinds that are not tied to a node. */
export const GLOBAL_KINDS: Rule["kind"][] = ["admin_login"];

export const LOAD_METRICS = ["cpu", "mem", "disk", "swap", "load1", "net_rx", "net_tx"] as const;

export function metricLabel(t: (k: string) => string, m: string): string {
  return (
    {
      cpu: "CPU %",
      mem: `${t("Memory")} %`,
      swap: `${t("Swap")} %`,
      disk: `${t("Disk")} %`,
      load1: `${t("Load")} (1m)`,
      net_rx: `${t("Download")} Mbps`,
      net_tx: `${t("Upload")} Mbps`,
    }[m] ?? m
  );
}

/** Everything the notification pages need, shared through the query cache. */
export function useNotifyData() {
  const channels = useQuery({ queryKey: ["channels"], queryFn: () => api.get<Channel[]>("/api/admin/channels") });
  const rules = useQuery({ queryKey: ["rules"], queryFn: () => api.get<Rule[]>("/api/admin/rules") });
  const nodes = useQuery({ queryKey: ["admin-nodes"], queryFn: () => api.get<AdminNode[]>("/api/admin/nodes") });
  return { channels, rules, nodes };
}

/** Enable/disable and delete helpers for rule lists. */
export function useRuleActions() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const confirm = useConfirm();
  const toggle = async (r: Rule) => {
    try {
      await api.put(`/api/admin/rules/${r.id}`, { ...r, enabled: !r.enabled });
    } catch (e) {
      toast(errorText(e), "bad");
    }
    qc.invalidateQueries({ queryKey: ["rules"] });
  };
  const remove = async (r: Rule) => {
    if (!(await confirm({ title: t("Are you sure?"), body: r.name, confirmText: t("Delete"), danger: true }))) return;
    try {
      await api.del(`/api/admin/rules/${r.id}`);
      qc.invalidateQueries({ queryKey: ["rules"] });
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };
  return { toggle, remove };
}

/** "All nodes · Telegram, Mail" for a rule list row. */
export function RuleTargets({ rule, channels }: { rule: Rule; channels: Channel[] }) {
  const { t } = useI18n();
  const names = channels.filter((c) => rule.channel_ids.includes(c.id)).map((c) => c.name);
  return (
    <>
      {!GLOBAL_KINDS.includes(rule.kind) && (
        <>
          <span>{selectionSummary(t, rule)}</span>
          <span>·</span>
        </>
      )}
      <span>{names.length ? names.join(", ") : t("All enabled channels")}</span>
    </>
  );
}

const WEEKDAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

export function weekdayName(t: (k: string) => string, n: number): string {
  return t(WEEKDAYS[(n - 1 + 7) % 7]);
}

/**
 * Create or edit an alert rule. `kinds` limits the kinds on offer; with a single
 * kind the selector is hidden.
 */
export function RuleEditor({
  rule,
  kinds,
  nodes,
  channels,
  onClose,
  onSaved,
}: {
  rule: Rule | null;
  kinds: Rule["kind"][];
  nodes: AdminNode[];
  channels: Channel[];
  onClose: () => void;
  onSaved: () => void;
}) {
  const { t } = useI18n();
  const toast = useToast();
  const [kind, setKind] = useState<Rule["kind"]>(rule?.kind ?? kinds[0]);
  const [name, setName] = useState(rule?.name ?? "");
  const [params, setParams] = useState<Record<string, unknown>>(rule?.params ?? { ...DEFAULT_PARAMS[kinds[0]] });
  const [nodeSel, setNodeSel] = useState({ all_nodes: rule?.all_nodes ?? true, node_ids: rule?.node_ids ?? [] });
  const [channelIds, setChannelIds] = useState<number[]>(rule?.channel_ids ?? []);
  const [cooldown, setCooldown] = useState(rule?.cooldown_s ?? (THRESHOLD_KINDS.includes(kind) ? 3600 : 0));
  const [enabled, setEnabled] = useState(rule?.enabled ?? true);
  const [busy, setBusy] = useState(false);
  const p = (k: string, d: unknown) => (params[k] ?? d) as never;
  const setP = (k: string, v: unknown) => setParams({ ...params, [k]: v });
  const num = (k: string, label: ReactNode, d: number, opts: { step?: number; min?: number; max?: number; hint?: ReactNode } = {}) => (
    <Field label={label} hint={opts.hint}>
      <Input type="number" step={opts.step ?? 1} min={opts.min} max={opts.max} value={p(k, d)} onChange={(e) => setP(k, Number(e.target.value))} />
    </Field>
  );
  const switches = (children: ReactNode) => <div className="flex flex-col gap-2.5 pt-1 sm:col-span-2 sm:flex-row sm:flex-wrap sm:gap-6">{children}</div>;

  const save = async () => {
    setBusy(true);
    try {
      const body = { name: name || t(RULE_LABEL[kind]), kind, params, ...nodeSel, channel_ids: channelIds, cooldown_s: cooldown, enabled };
      if (rule) await api.put(`/api/admin/rules/${rule.id}`, body);
      else await api.post("/api/admin/rules", body);
      onSaved();
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      open
      wide
      onClose={onClose}
      title={rule ? t("Edit") : kinds.length === 1 ? t(RULE_LABEL[kind]) : t("Add rule")}
      footer={
        <>
          <Button onClick={onClose}>{t("Cancel")}</Button>
          <Button variant="primary" loading={busy} onClick={save}>
            {t("Save")}
          </Button>
        </>
      }
    >
      <div className="grid gap-3.5 sm:grid-cols-2">
        {kinds.length > 1 && (
          <Field label={t("Kind")}>
            <Select
              value={kind}
              disabled={!!rule}
              onChange={(e) => {
                const k = e.target.value as Rule["kind"];
                setKind(k);
                setParams({ ...DEFAULT_PARAMS[k] });
                setCooldown(THRESHOLD_KINDS.includes(k) ? 3600 : 0);
              }}
            >
              {kinds.map((k) => (
                <option key={k} value={k}>
                  {t(RULE_LABEL[k])}
                </option>
              ))}
            </Select>
          </Field>
        )}
        <Field label={t("Name")} className={kinds.length > 1 ? undefined : "sm:col-span-2"}>
          <Input value={name} placeholder={t(RULE_LABEL[kind])} onChange={(e) => setName(e.target.value)} />
        </Field>

        {kind === "offline" && (
          <>
            {num("grace_s", t("Grace period (s)"), 180)}
            <div className="flex items-end pb-2">
              <Switch checked={p("notify_recover", true)} onChange={(v) => setP("notify_recover", v)} label={t("Notify on recovery")} />
            </div>
            <div className="flex items-end pb-2">
              <Switch checked={p("diagnose", true)} onChange={(v) => setP("diagnose", v)} label={t("Check from other nodes")} />
            </div>
            {p("diagnose", true) && num("diagnose_port", t("TCP port to check"), 22)}
            <p className="text-xs text-faint sm:col-span-2">
              {t("Online nodes try to reach the offline node by ICMP and TCP, and the result goes in the alert. Custom templates need the {diagnosis} variable.")}
            </p>
          </>
        )}
        {kind === "load" && (
          <>
            <Field label={t("Metric")}>
              <Select value={p("metric", "cpu")} onChange={(e) => setP("metric", e.target.value)}>
                {LOAD_METRICS.map((m) => (
                  <option key={m} value={m}>
                    {metricLabel(t, m)}
                  </option>
                ))}
              </Select>
            </Field>
            {num("threshold", t("Threshold"), 90, { step: 0.1 })}
            <Field label={t("Duration (minutes)")} hint={t("1 minute to 24 hours")}>
              <Input
                type="number"
                min={1}
                max={1440}
                value={Math.round(p("duration_s", 300) / 60)}
                onChange={(e) => setP("duration_s", Math.round(Number(e.target.value) * 60))}
              />
            </Field>
            <Field label={t("Share of time above threshold (%)")} hint={t("Brief spikes below this share are ignored.")}>
              <Input
                type="number"
                min={1}
                max={100}
                value={Math.round(p("ratio", 0.8) * 100)}
                onChange={(e) => setP("ratio", Number(e.target.value) / 100)}
              />
            </Field>
            {switches(<Switch checked={p("notify_recover", true)} onChange={(v) => setP("notify_recover", v)} label={t("Notify on recovery")} />)}
          </>
        )}
        {kind === "ping" && (
          <>
            <PingTaskField value={p("task_id", 0)} onChange={(v) => setP("task_id", v)} />
            <Field label={t("Metric")}>
              <Select
                value={p("metric", "latency")}
                onChange={(e) => setParams({ ...params, metric: e.target.value, threshold: e.target.value === "loss" ? 20 : 200 })}
              >
                <option value="latency">{t("Latency")} (ms)</option>
                <option value="loss">{t("Packet loss")} (%)</option>
              </Select>
            </Field>
            {num("threshold", t("Threshold"), 200, { step: 0.1, min: 0 })}
            <Field label={t("Duration (minutes)")} hint={t("1 to 60 minutes. Averaged over this window, with at least 3 probes.")}>
              <Input
                type="number"
                min={1}
                max={60}
                value={Math.round(p("duration_s", 300) / 60)}
                onChange={(e) => setP("duration_s", Math.round(Number(e.target.value) * 60))}
              />
            </Field>
            {switches(<Switch checked={p("notify_recover", true)} onChange={(v) => setP("notify_recover", v)} label={t("Notify on recovery")} />)}
          </>
        )}
        {kind === "expiry" && num("days_before", t("Days before expiry"), 7)}
        {kind === "traffic" && num("percent", t("Percent of limit"), 80)}
        {kind === "ssh_login" && (
          <Field label={t("Trusted IPs / CIDRs (no notification)")} hint={t("One per line")} className="sm:col-span-2">
            <Textarea
              rows={3}
              className="font-mono text-xs"
              value={((params.trusted_cidrs as string[]) ?? []).join("\n")}
              onChange={(e) =>
                setP(
                  "trusted_cidrs",
                  e.target.value.split("\n").map((s) => s.trim()).filter((s, i, a) => s || i === a.length - 1),
                )
              }
              placeholder={"10.0.0.0/8\n203.0.113.7"}
            />
          </Field>
        )}
        {kind === "ssh_bruteforce" && (
          <>
            {num("threshold", t("Failures threshold"), 30)}
            {num("window_s", t("Window (s)"), 300)}
          </>
        )}
        {kind === "admin_login" && (
          <>
            {switches(
              <>
                <Switch checked={p("on_success", true)} onChange={(v) => setP("on_success", v)} label={t("Notify on successful login")} />
                <Switch checked={p("on_failure", true)} onChange={(v) => setP("on_failure", v)} label={t("Notify on repeated failures")} />
              </>,
            )}
            {num("failure_threshold", t("Failures within 10 minutes"), 3)}
          </>
        )}
        {kind === "traffic_report" && (
          <>
            {switches(
              <>
                <Switch checked={p("daily", true)} onChange={(v) => setP("daily", v)} label={t("Daily report")} />
                <Switch checked={p("weekly", false)} onChange={(v) => setP("weekly", v)} label={t("Weekly report")} />
                <Switch checked={p("monthly", true)} onChange={(v) => setP("monthly", v)} label={t("Monthly report (on the 1st)")} />
              </>,
            )}
            {num("hour", t("Send at hour (server time)"), 9, { min: 0, max: 23 })}
            <Field label={t("Weekly report day")}>
              <Select value={p("weekday", 1)} disabled={!p("weekly", false)} onChange={(e) => setP("weekday", Number(e.target.value))}>
                {[1, 2, 3, 4, 5, 6, 7].map((d) => (
                  <option key={d} value={d}>
                    {weekdayName(t, d)}
                  </option>
                ))}
              </Select>
            </Field>
          </>
        )}

        {kind !== "traffic_report" && (
          <Field label={t("Cooldown (s)")} hint={THRESHOLD_KINDS.includes(kind) ? t("Minimum time between two alerts for the same node.") : undefined}>
            <Input type="number" min={0} value={cooldown} onChange={(e) => setCooldown(Number(e.target.value))} />
          </Field>
        )}
        <div className="flex items-end pb-2">
          <Switch checked={enabled} onChange={setEnabled} label={t("Enabled")} />
        </div>

        {!GLOBAL_KINDS.includes(kind) && (
          <div className="space-y-1.5 sm:col-span-2">
            <span className="text-xs font-medium text-muted">{t("Nodes")}</span>
            <NodeSelector nodes={nodes} value={nodeSel} onChange={setNodeSel} />
          </div>
        )}
        <div className="space-y-1.5 sm:col-span-2">
          <span className="text-xs font-medium text-muted">{t("Channels")}</span>
          <div className="flex flex-wrap gap-1.5">
            {channels.map((c) => {
              const on = channelIds.includes(c.id);
              return (
                <button
                  type="button"
                  key={c.id}
                  onClick={() => setChannelIds(on ? channelIds.filter((x) => x !== c.id) : [...channelIds, c.id])}
                  className={`h-7 rounded-md border px-2.5 text-xs ${on ? "border-accent bg-accent/10 text-accent" : "border-line bg-panel text-muted hover:text-fg"}`}
                >
                  {c.name}
                </button>
              );
            })}
          </div>
          {channelIds.length === 0 && <span className="block text-xs text-faint">{t("All enabled channels")}</span>}
        </div>
        <Field label={t("Message template (optional)")} hint={`${t("Available variables")}: ${RULE_VARS[kind]}`} className="sm:col-span-2">
          <Textarea rows={3} value={p("template", "")} onChange={(e) => setP("template", e.target.value)} />
        </Field>
        {kind === "load" && p("notify_recover", true) && (
          <Field label={t("Recovery message template (optional)")} className="sm:col-span-2">
            <Textarea rows={2} value={p("recover_template", "")} onChange={(e) => setP("recover_template", e.target.value)} />
          </Field>
        )}
      </div>
    </Modal>
  );
}

/** Which ping task a latency rule watches; picks the first one for a new rule. */
function PingTaskField({ value, onChange }: { value: number; onChange: (id: number) => void }) {
  const { t } = useI18n();
  const tasks = useQuery({ queryKey: ["ping-tasks"], queryFn: () => api.get<PingTask[]>("/api/admin/ping-tasks") });
  const first = tasks.data?.[0]?.id;
  useEffect(() => {
    if (!value && first) onChange(first);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [value, first]);
  return (
    <Field label={t("Ping task")} hint={tasks.data?.length === 0 ? t("Add a ping task first.") : undefined}>
      <Select value={value} onChange={(e) => onChange(Number(e.target.value))}>
        {!tasks.data?.some((x) => x.id === value) && <option value={value}>{t("Deleted task")}</option>}
        {tasks.data?.map((x) => (
          <option key={x.id} value={x.id}>
            {x.name}
          </option>
        ))}
      </Select>
    </Field>
  );
}
