import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { BellRing, Mail, MessageCircle, Pencil, Plus, Send, Smartphone, Trash2, Webhook } from "lucide-react";
import { api, type Channel } from "../../../lib/api";
import { useI18n } from "../../../lib/i18n";
import {
  Badge,
  Button,
  Card,
  Empty,
  Field,
  IconButton,
  Input,
  Modal,
  Select,
  Spinner,
  Switch,
  Textarea,
  errorText,
  useConfirm,
  useToast,
} from "../../../components/ui";
import { PageHeader } from "../AdminLayout";
import { useNotifyData } from "./shared";

const KIND_ICON = { telegram: MessageCircle, webhook: Webhook, smtp: Mail, bark: Smartphone };
const KIND_LABEL = { telegram: "Telegram", webhook: "Webhook", smtp: "Email (SMTP)", bark: "Bark" };

export default function Channels() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const confirm = useConfirm();
  const { channels } = useNotifyData();
  const [edit, setEdit] = useState<Channel | "new" | null>(null);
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
  const remove = async (c: Channel) => {
    if (!(await confirm({ title: t("Are you sure?"), body: c.name, confirmText: t("Delete"), danger: true }))) return;
    try {
      await api.del(`/api/admin/channels/${c.id}`);
      qc.invalidateQueries({ queryKey: ["channels"] });
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };

  return (
    <>
      <PageHeader
        title={t("Notification channels")}
        sub={t("Where alerts and reports are delivered.")}
        right={
          <Button variant="primary" onClick={() => setEdit("new")}>
            <Plus className="size-4" />
            {t("Add channel")}
          </Button>
        }
      />
      <Card>
        {channels.isLoading ? (
          <div className="flex justify-center py-14">
            <Spinner />
          </div>
        ) : !channels.data?.length ? (
          <Empty icon={<BellRing className="size-6" />} title={t("No channels yet. Add one so alerts can reach you.")} />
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
                    <div className="text-xs text-faint">{KIND_LABEL[c.kind] ?? c.kind}</div>
                  </div>
                  {!c.enabled && <Badge>{t("Disabled")}</Badge>}
                  <Button size="sm" variant="ghost" loading={testing === c.id} onClick={() => test(c)}>
                    <Send className="size-3.5" />
                    {t("Test")}
                  </Button>
                  <IconButton onClick={() => setEdit(c)}>
                    <Pencil className="size-4" />
                  </IconButton>
                  <IconButton onClick={() => remove(c)} className="hover:text-bad">
                    <Trash2 className="size-4" />
                  </IconButton>
                </div>
              );
            })}
          </div>
        )}
      </Card>
      {edit && (
        <ChannelEditor
          channel={edit === "new" ? null : edit}
          onClose={() => setEdit(null)}
          onSaved={() => {
            setEdit(null);
            qc.invalidateQueries({ queryKey: ["channels"] });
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
  const f = (key: string, label: string, opts: { type?: string; placeholder?: string; mono?: boolean; hint?: string } = {}) => (
    <Field label={label} hint={opts.hint}>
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
            {(Object.keys(KIND_LABEL) as Channel["kind"][]).map((k) => (
              <option key={k} value={k}>
                {KIND_LABEL[k]}
              </option>
            ))}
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
        {kind === "bark" && (
          <>
            <div className="sm:col-span-2">
              {f("device_keys", t("Device keys"), {
                mono: true,
                hint: t("The key in the URL the Bark app shows. Separate several devices with commas."),
              })}
            </div>
            <div className="sm:col-span-2">
              {f("server", t("Server (optional)"), { placeholder: "https://api.day.app", hint: t("For a self-hosted bark-server.") })}
            </div>
            {f("group", t("Group (optional)"), { placeholder: "Vespera" })}
            <Field label={t("Interruption level")}>
              <Select value={cfg.level ?? ""} onChange={(e) => setCfg({ ...cfg, level: e.target.value })}>
                <option value="">{t("Default")}</option>
                <option value="active">active</option>
                <option value="timeSensitive">timeSensitive</option>
                <option value="passive">passive</option>
                <option value="critical">critical</option>
              </Select>
            </Field>
            {f("sound", t("Sound (optional)"), { placeholder: "minuet" })}
            {f("icon", t("Icon URL (optional)"))}
            <div className="sm:col-span-2">{f("url", t("Open URL on tap (optional)"), { placeholder: "https://status.example.com" })}</div>
          </>
        )}
        <div className="sm:col-span-2">
          <Switch checked={enabled} onChange={setEnabled} label={t("Enabled")} />
        </div>
      </div>
    </Modal>
  );
}
