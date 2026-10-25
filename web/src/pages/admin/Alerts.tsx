import { useState } from "react";
import { NavLink, Route, Routes } from "react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { motion } from "motion/react";
import { BellRing, KeyRound, Mail, MessageCircle, Pencil, Plus, Send, Trash2, Webhook } from "lucide-react";
import { api, type AdminNode, type Channel, type Rule } from "../../lib/api";
import { useI18n } from "../../lib/i18n";
import {
  Badge,
  Button,
  Card,
  CardHeader,
  Empty,
  Field,
  IconButton,
  Input,
  Modal,
  Select,
  Switch,
  Textarea,
  errorText,
  useConfirm,
  useToast,
} from "../../components/ui";
import { PageHeader } from "./AdminLayout";
import { NodePicker } from "./PingTasks";
import Ssh from "./Ssh";

const KIND_ICON = { telegram: MessageCircle, webhook: Webhook, smtp: Mail };

const RULE_LABEL: Record<Rule["kind"], string> = {
  offline: "Node offline",
  load: "High load",
  expiry: "Expiry reminder",
  traffic: "Traffic quota",
  ssh_login: "SSH login",
  ssh_bruteforce: "SSH brute force",
  admin_login: "Admin login",
  traffic_report: "Traffic report",
};

const RULE_VARS: Record<Rule["kind"], string> = {
  offline: "{node} {duration} {time}",
  load: "{node} {metric} {value} {threshold} {duration} {time}",
  expiry: "{node} {expire_date} {days}",
  traffic: "{node} {used} {limit} {percent} {cycle_start}",
  ssh_login: "{node} {user} {ip} {port} {method} {key_fp} {time}",
  ssh_bruteforce: "{node} {count} {duration} {top_ips}",
  admin_login: "{user} {ip} {location} {country} {user_agent} {count} {time}",
  traffic_report: "{period_name} {period} {lines} {total_tx} {total_rx} {total}",
};

/** Rule kinds that are not tied to a node. */
const GLOBAL_KINDS: Rule["kind"][] = ["admin_login"];

/** Notifications: alert rules and channels, plus the SSH login history they report on. */
export default function Alerts() {
  const { t } = useI18n();
  const tabs = [
    { to: "/admin/alerts", label: t("Rules & channels"), icon: BellRing, end: true },
    { to: "/admin/alerts/ssh", label: t("SSH logins"), icon: KeyRound },
  ];
  return (
    <>
      <PageHeader title={t("Notifications")} />
      <nav className="mb-5 flex gap-1 border-b border-line">
        {tabs.map((tab) => (
          <NavLink
            key={tab.to}
            to={tab.to}
            end={tab.end}
            className={({ isActive }) =>
              `relative inline-flex h-9 items-center gap-1.5 px-3 text-sm transition-colors ${isActive ? "font-medium text-fg" : "text-muted hover:text-fg"}`
            }
          >
            {({ isActive }) => (
              <>
                <tab.icon className="size-4" />
                {tab.label}
                {isActive && (
                  <motion.span
                    layoutId="alerts-tab"
                    className="absolute inset-x-2 -bottom-px h-0.5 rounded-full bg-accent"
                    transition={{ type: "spring", stiffness: 500, damping: 40 }}
                  />
                )}
              </>
            )}
          </NavLink>
        ))}
      </nav>
      <Routes>
        <Route index element={<AlertRules />} />
        <Route path="ssh" element={<Ssh />} />
      </Routes>
    </>
  );
}

function AlertRules() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const confirm = useConfirm();
  const channels = useQuery({ queryKey: ["channels"], queryFn: () => api.get<Channel[]>("/api/admin/channels") });
  const rules = useQuery({ queryKey: ["rules"], queryFn: () => api.get<Rule[]>("/api/admin/rules") });
  const nodes = useQuery({ queryKey: ["admin-nodes"], queryFn: () => api.get<AdminNode[]>("/api/admin/nodes") });
  const [chEdit, setChEdit] = useState<Channel | "new" | null>(null);
  const [ruleEdit, setRuleEdit] = useState<Rule | "new" | null>(null);
  const [testing, setTesting] = useState<number | null>(null);

  const test = async (c: Channel) => {
    setTesting(c.id);
    try {
      await api.post(`/api/admin/channels/${c.id}/test`);
      toast(t("Test sent"));
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setTesting(null);
    }
  };
  const del = async (path: string, key: string) => {
    if (!(await confirm({ title: t("Are you sure?"), confirmText: t("Delete"), danger: true }))) return;
    try {
      await api.del(path);
      qc.invalidateQueries({ queryKey: [key] });
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };
  const toggleRule = async (r: Rule) => {
    await api.put(`/api/admin/rules/${r.id}`, { ...r, enabled: !r.enabled });
    qc.invalidateQueries({ queryKey: ["rules"] });
  };

  return (
    <>
      <Card>
        <CardHeader
          title={t("Notification channels")}
          right={
            <Button size="sm" onClick={() => setChEdit("new")}>
              <Plus className="size-3.5" />
              {t("Add channel")}
            </Button>
          }
        />
        {!channels.data?.length ? (
          <Empty title={t("No channels yet. Add one so alerts can reach you.")} />
        ) : (
          <div className="divide-y divide-line">
            {channels.data.map((c) => {
              const Icon = KIND_ICON[c.kind] ?? Webhook;
              return (
                <div key={c.id} className="flex items-center gap-3 px-5 py-3">
                  <div className="flex size-8 items-center justify-center rounded-lg bg-panel-2 text-muted">
                    <Icon className="size-4" />
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="text-sm font-medium">{c.name}</div>
                    <div className="text-xs text-faint">{c.kind}</div>
                  </div>
                  {!c.enabled && <Badge>{t("Disabled")}</Badge>}
                  <Button size="sm" variant="ghost" loading={testing === c.id} onClick={() => test(c)}>
                    <Send className="size-3.5" />
                    {t("Test")}
                  </Button>
                  <IconButton onClick={() => setChEdit(c)}>
                    <Pencil className="size-4" />
                  </IconButton>
                  <IconButton onClick={() => del(`/api/admin/channels/${c.id}`, "channels")} className="hover:text-bad">
                    <Trash2 className="size-4" />
                  </IconButton>
                </div>
              );
            })}
          </div>
        )}
      </Card>

      <Card className="mt-5">
        <CardHeader
          title={t("Alert rules")}
          sub={t("Rules without a channel use all enabled channels.")}
          right={
            <Button size="sm" onClick={() => setRuleEdit("new")}>
              <Plus className="size-3.5" />
              {t("Add rule")}
            </Button>
          }
        />
        <div className="divide-y divide-line">
          {(rules.data ?? []).map((r) => (
            <div key={r.id} className="flex items-center gap-3 px-5 py-3">
              <Switch checked={r.enabled} onChange={() => toggleRule(r)} />
              <div className="min-w-0 flex-1">
                <div className="text-sm font-medium">{r.name}</div>
                <div className="mt-0.5 flex flex-wrap gap-1.5 text-xs text-faint">
                  <Badge tone="accent">{t(RULE_LABEL[r.kind])}</Badge>
                  {!GLOBAL_KINDS.includes(r.kind) && (
                    <>
                      <span>{r.all_nodes ? t("All nodes") : `${r.node_ids.length} ${t("Nodes")}`}</span>
                      <span>·</span>
                    </>
                  )}
                  <span>
                    {r.channel_ids.length
                      ? (channels.data ?? [])
                          .filter((c) => r.channel_ids.includes(c.id))
                          .map((c) => c.name)
                          .join(", ")
                      : t("All enabled channels")}
                  </span>
                </div>
              </div>
              <IconButton onClick={() => setRuleEdit(r)}>
                <Pencil className="size-4" />
              </IconButton>
              <IconButton onClick={() => del(`/api/admin/rules/${r.id}`, "rules")} className="hover:text-bad">
                <Trash2 className="size-4" />
              </IconButton>
            </div>
          ))}
        </div>
      </Card>

      {chEdit && (
        <ChannelEditor
          channel={chEdit === "new" ? null : chEdit}
          onClose={() => setChEdit(null)}
          onSaved={() => {
            setChEdit(null);
            qc.invalidateQueries({ queryKey: ["channels"] });
          }}
        />
      )}
      {ruleEdit && (
        <RuleEditor
          rule={ruleEdit === "new" ? null : ruleEdit}
          nodes={nodes.data ?? []}
          channels={channels.data ?? []}
          onClose={() => setRuleEdit(null)}
          onSaved={() => {
            setRuleEdit(null);
            qc.invalidateQueries({ queryKey: ["rules"] });
          }}
        />
      )}
    </>
  );
}

type Cfg = Record<string, string>;

function ChannelEditor({ channel, onClose, onSaved }: { channel: Channel | null; onClose: () => void; onSaved: () => void }) {
  const { t } = useI18n();
  const toast = useToast();
  const [name, setName] = useState(channel?.name ?? "");
  const [kind, setKind] = useState<Channel["kind"]>(channel?.kind ?? "telegram");
  const [enabled, setEnabled] = useState(channel?.enabled ?? true);
  const initial: Cfg = {};
  for (const [k, v] of Object.entries(channel?.config ?? {})) initial[k] = typeof v === "string" ? v : JSON.stringify(v);
  const [cfg, setCfg] = useState<Cfg>(initial);
  const [busy, setBusy] = useState(false);
  const f = (key: string, label: string, opts: { type?: string; placeholder?: string; mono?: boolean } = {}) => (
    <Field label={label}>
      <Input
        type={opts.type}
        value={cfg[key] ?? ""}
        placeholder={opts.placeholder}
        className={opts.mono ? "font-mono text-xs" : undefined}
        onChange={(e) => setCfg({ ...cfg, [key]: e.target.value })}
      />
    </Field>
  );

  const save = async () => {
    const config: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(cfg)) {
      if (v === "") continue;
      if (k === "headers") {
        try {
          config[k] = JSON.parse(v);
        } catch {
          toast("headers: invalid JSON", "bad");
          return;
        }
      } else if (k === "port" || k === "thread_id") config[k] = Number(v);
      else config[k] = v;
    }
    setBusy(true);
    try {
      const body = { name, kind, enabled, config };
      if (channel) await api.put(`/api/admin/channels/${channel.id}`, body);
      else await api.post("/api/admin/channels", body);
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
      onClose={onClose}
      title={channel ? t("Edit") : t("Add channel")}
      footer={
        <>
          <Button onClick={onClose}>{t("Cancel")}</Button>
          <Button variant="primary" loading={busy} onClick={save} disabled={!name.trim()}>
            {t("Save")}
          </Button>
        </>
      }
    >
      <div className="grid gap-3.5 sm:grid-cols-2">
        <Field label={t("Name")}>
          <Input autoFocus value={name} onChange={(e) => setName(e.target.value)} />
        </Field>
        <Field label={t("Kind")}>
          <Select value={kind} onChange={(e) => setKind(e.target.value as Channel["kind"])} disabled={!!channel}>
            <option value="telegram">Telegram</option>
            <option value="webhook">Webhook</option>
            <option value="smtp">Email (SMTP)</option>
          </Select>
        </Field>
        {kind === "telegram" && (
          <>
            <div className="sm:col-span-2">{f("bot_token", t("Bot token"), { mono: true, placeholder: "123456:ABC-DEF..." })}</div>
            {f("chat_id", t("Chat ID"), { mono: true })}
            {f("thread_id", t("Topic / thread ID (optional)"), { type: "number" })}
            <div className="sm:col-span-2">{f("api_base", t("API base (optional)"), { placeholder: "https://api.telegram.org" })}</div>
          </>
        )}
        {kind === "webhook" && (
          <>
            <div className="sm:col-span-2">{f("url", t("Webhook URL"), { placeholder: "https://example.com/hook" })}</div>
            <Field label={t("Extra headers (JSON)")} className="sm:col-span-2">
              <Textarea
                rows={3}
                className="font-mono text-xs"
                placeholder='{"Authorization": "Bearer ..."}'
                value={cfg.headers ?? ""}
                onChange={(e) => setCfg({ ...cfg, headers: e.target.value })}
              />
            </Field>
          </>
        )}
        {kind === "smtp" && (
          <>
            {f("host", t("SMTP host"), { placeholder: "smtp.example.com" })}
            {f("port", t("Port"), { type: "number", placeholder: "587" })}
            {f("username", t("Username"))}
            {f("password", t("Password"), { type: "password" })}
            {f("from", t("From"), { placeholder: "Vespera <alert@example.com>" })}
            {f("to", t("To (comma separated)"))}
            <Field label={t("Security")}>
              <Select value={cfg.security ?? "starttls"} onChange={(e) => setCfg({ ...cfg, security: e.target.value })}>
                <option value="starttls">STARTTLS</option>
                <option value="tls">TLS</option>
                <option value="none">None</option>
              </Select>
            </Field>
          </>
        )}
        <div className="sm:col-span-2">
          <Switch checked={enabled} onChange={setEnabled} label={t("Enabled")} />
        </div>
      </div>
    </Modal>
  );
}

function RuleEditor({
  rule,
  nodes,
  channels,
  onClose,
  onSaved,
}: {
  rule: Rule | null;
  nodes: AdminNode[];
  channels: Channel[];
  onClose: () => void;
  onSaved: () => void;
}) {
  const { t } = useI18n();
  const toast = useToast();
  const [kind, setKind] = useState<Rule["kind"]>(rule?.kind ?? "offline");
  const [name, setName] = useState(rule?.name ?? "");
  const [params, setParams] = useState<Record<string, unknown>>(rule?.params ?? {});
  const [allNodes, setAllNodes] = useState(rule?.all_nodes ?? true);
  const [nodeIds, setNodeIds] = useState<number[]>(rule?.node_ids ?? []);
  const [channelIds, setChannelIds] = useState<number[]>(rule?.channel_ids ?? []);
  const [cooldown, setCooldown] = useState(rule?.cooldown_s ?? 0);
  const [enabled, setEnabled] = useState(rule?.enabled ?? true);
  const [busy, setBusy] = useState(false);
  const p = (k: string, d: unknown) => (params[k] ?? d) as never;
  const setP = (k: string, v: unknown) => setParams({ ...params, [k]: v });
  const num = (k: string, label: string, d: number, step = 1) => (
    <Field label={label}>
      <Input type="number" step={step} value={p(k, d)} onChange={(e) => setP(k, Number(e.target.value))} />
    </Field>
  );

  const save = async () => {
    setBusy(true);
    try {
      const body = { name: name || t(RULE_LABEL[kind]), kind, params, all_nodes: allNodes, node_ids: nodeIds, channel_ids: channelIds, cooldown_s: cooldown, enabled };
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
      title={rule ? t("Edit") : t("Add rule")}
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
        <Field label={t("Kind")}>
          <Select
            value={kind}
            disabled={!!rule}
            onChange={(e) => {
              setKind(e.target.value as Rule["kind"]);
              setParams({});
            }}
          >
            {(Object.keys(RULE_LABEL) as Rule["kind"][]).map((k) => (
              <option key={k} value={k}>
                {t(RULE_LABEL[k])}
              </option>
            ))}
          </Select>
        </Field>
        <Field label={t("Name")}>
          <Input value={name} placeholder={t(RULE_LABEL[kind])} onChange={(e) => setName(e.target.value)} />
        </Field>

        {kind === "offline" && (
          <>
            {num("grace_s", t("Grace period (s)"), 180)}
            <div className="flex items-end pb-2">
              <Switch checked={p("notify_recover", true)} onChange={(v) => setP("notify_recover", v)} label={t("Notify on recovery")} />
            </div>
          </>
        )}
        {kind === "load" && (
          <>
            <Field label={t("Metric")}>
              <Select value={p("metric", "cpu")} onChange={(e) => setP("metric", e.target.value)}>
                <option value="cpu">CPU %</option>
                <option value="mem">{t("Memory")} %</option>
                <option value="swap">{t("Swap")} %</option>
                <option value="disk">{t("Disk")} %</option>
                <option value="load1">{t("Load")} (1m)</option>
                <option value="net_rx">{t("Download")} Mbps</option>
                <option value="net_tx">{t("Upload")} Mbps</option>
              </Select>
            </Field>
            {num("threshold", t("Threshold"), 90, 0.1)}
            {num("duration_s", t("Duration (s)"), 300)}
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
            <div className="flex flex-col gap-2.5 pt-1 sm:col-span-2 sm:flex-row sm:gap-6">
              <Switch checked={p("on_success", true)} onChange={(v) => setP("on_success", v)} label={t("Notify on successful login")} />
              <Switch checked={p("on_failure", true)} onChange={(v) => setP("on_failure", v)} label={t("Notify on repeated failures")} />
            </div>
            {num("failure_threshold", t("Failures within 10 minutes"), 3)}
          </>
        )}
        {kind === "traffic_report" && (
          <>
            <div className="flex flex-col gap-2.5 pt-1 sm:col-span-2 sm:flex-row sm:gap-6">
              <Switch checked={p("daily", true)} onChange={(v) => setP("daily", v)} label={t("Daily (yesterday)")} />
              <Switch checked={p("weekly", false)} onChange={(v) => setP("weekly", v)} label={t("Weekly (Mondays)")} />
              <Switch checked={p("monthly", true)} onChange={(v) => setP("monthly", v)} label={t("Monthly (1st)")} />
            </div>
            {num("hour", t("Send at hour (server time)"), 9)}
          </>
        )}

        <Field label={t("Cooldown (s)")}>
          <Input type="number" min={0} value={cooldown} onChange={(e) => setCooldown(Number(e.target.value))} />
        </Field>
        <div className="flex items-end pb-2">
          <Switch checked={enabled} onChange={setEnabled} label={t("Enabled")} />
        </div>

        {!GLOBAL_KINDS.includes(kind) && (
          <div className="space-y-2 sm:col-span-2">
            <Switch checked={allNodes} onChange={setAllNodes} label={t("All nodes")} />
            {!allNodes && <NodePicker nodes={nodes} value={nodeIds} onChange={setNodeIds} />}
          </div>
        )}
        <Field label={t("Channels")} hint={channelIds.length === 0 ? t("All enabled channels") : undefined} className="sm:col-span-2">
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
        </Field>
        <Field label={t("Message template (optional)")} hint={`${t("Available variables")}: ${RULE_VARS[kind]}`} className="sm:col-span-2">
          <Textarea rows={3} value={p("template", "")} onChange={(e) => setP("template", e.target.value)} />
        </Field>
      </div>
    </Modal>
  );
}
