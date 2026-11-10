import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { BellOff, Pencil, Plus } from "lucide-react";
import { api, type AdminNode, type AlertEventItem, type Mute } from "../../../lib/api";
import { dateTime, duration } from "../../../lib/format";
import { useI18n } from "../../../lib/i18n";
import { useNow } from "../../../lib/hooks";
import { MUTE_DURATIONS, useMuteRefresh } from "../../../components/MuteMenu";
import { Badge, Button, Card, CardHeader, Empty, Field, IconButton, Input, Modal, Select, Spinner, errorText, useToast } from "../../../components/ui";
import { PageHeader } from "../AdminLayout";
import { RULE_LABEL } from "./shared";

/** Kinds a mute can name. The last two are only muted when ticked. */
const KINDS = ["offline", "load", "ping", "expiry", "traffic", "ssh_login", "ssh_bruteforce"] as const;
const SECURITY = ["ssh_login", "ssh_bruteforce"];

export function muteEnds(t: (s: string, v?: Record<string, string | number>) => string, m: Mute, now: number): string {
  return m.until === null ? t("Until unmuted") : t("{time} left", { time: duration(m.until - now, true) });
}

export default function Mutes() {
  const { t } = useI18n();
  const toast = useToast();
  const refresh = useMuteRefresh();
  const now = useNow(30_000);
  const list = useQuery({ queryKey: ["mutes"], queryFn: () => api.get<Mute[]>("/api/admin/mutes"), refetchInterval: 60_000 });
  const nodes = useQuery({ queryKey: ["admin-nodes"], queryFn: () => api.get<AdminNode[]>("/api/admin/nodes") });
  const events = useQuery({
    queryKey: ["alert-events"],
    queryFn: () => api.get<AlertEventItem[]>("/api/admin/alert-events?limit=50"),
    refetchInterval: 60_000,
  });
  const [edit, setEdit] = useState<Mute | "new" | null>(null);

  const unmute = async (m: Mute) => {
    try {
      await api.del(`/api/admin/mutes/${m.node_id}`);
      refresh();
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };

  return (
    <>
      <PageHeader
        title={t("Muted nodes")}
        sub={t("Notifications about a muted node are still recorded below, but not sent. Unlike a maintenance window, a mute does not change how outages are counted.")}
        right={
          <Button variant="primary" onClick={() => setEdit("new")}>
            <Plus className="size-4" />
            {t("Mute a node")}
          </Button>
        }
      />
      <div className="space-y-4">
        <Card>
          {list.isLoading ? (
            <div className="flex justify-center py-14">
              <Spinner />
            </div>
          ) : !list.data?.length ? (
            <Empty icon={<BellOff className="size-6" />} title={t("No muted nodes")} />
          ) : (
            <div className="divide-y divide-line">
              {list.data.map((m) => (
                <div key={m.node_id} className="flex items-center gap-3 px-5 py-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2 text-sm font-medium">
                      {m.node_name ?? `#${m.node_id}`}
                      <Badge tone={m.until === null ? "warn" : "neutral"}>{muteEnds(t, m, now)}</Badge>
                    </div>
                    <div className="mt-0.5 text-xs text-faint">
                      {m.kinds.length ? m.kinds.map((k) => t(RULE_LABEL[k as keyof typeof RULE_LABEL] ?? k)).join(" · ") : t("Everything but SSH alerts")}
                      {m.until !== null && <span className="num"> · {dateTime(m.until).slice(0, 16)}</span>}
                      {m.reason && <span> · {m.reason}</span>}
                    </div>
                  </div>
                  <Button size="sm" onClick={() => unmute(m)}>
                    {t("Unmute")}
                  </Button>
                  <IconButton onClick={() => setEdit(m)} title={t("Edit")}>
                    <Pencil className="size-4" />
                  </IconButton>
                </div>
              ))}
            </div>
          )}
        </Card>
        <Card>
          <CardHeader title={t("Recent notifications")} sub={t("The last 50, sent or muted.")} />
          {!events.data?.length ? (
            <div className="px-5 py-8 text-center text-xs text-faint">{t("No alerts yet")}</div>
          ) : (
            <div className="divide-y divide-line">
              {events.data.map((e) => (
                <div key={e.id} className="px-5 py-2.5">
                  <div className="flex items-baseline gap-2">
                    <span className={"min-w-0 flex-1 truncate text-sm " + (e.muted ? "text-muted" : "")}>{e.title}</span>
                    {e.muted && <Badge>{t("Muted")}</Badge>}
                    {e.error && <Badge tone="bad">{t("Failed")}</Badge>}
                    <span className="num shrink-0 text-[11px] text-faint">{dateTime(e.ts).slice(5, 16)}</span>
                  </div>
                  <p className="mt-0.5 truncate text-xs text-faint" title={e.error || undefined}>
                    {e.body.replace(/\n/g, " / ")}
                  </p>
                </div>
              ))}
            </div>
          )}
        </Card>
      </div>
      {edit && (
        <MuteEditor
          mute={edit === "new" ? null : edit}
          nodes={(nodes.data ?? []).filter((n) => edit !== "new" || !list.data?.some((m) => m.node_id === n.id))}
          onClose={() => setEdit(null)}
          onSaved={() => {
            setEdit(null);
            refresh();
          }}
        />
      )}
    </>
  );
}

function MuteEditor({ mute, nodes, onClose, onSaved }: { mute: Mute | null; nodes: AdminNode[]; onClose: () => void; onSaved: () => void }) {
  const { t } = useI18n();
  const toast = useToast();
  const [node, setNode] = useState<number | null>(mute?.node_id ?? null);
  // Editing keeps the end it has unless a new length is picked.
  const [length, setLength] = useState<number | "keep">(mute ? "keep" : 2);
  const [kinds, setKinds] = useState<string[]>(mute?.kinds ?? []);
  const [reason, setReason] = useState(mute?.reason ?? "");
  const [busy, setBusy] = useState(false);
  const all = kinds.length === 0;
  const save = async () => {
    if (node === null) return;
    const duration_s =
      length === "keep" ? (mute!.until === null ? null : Math.max(60, mute!.until - Math.floor(Date.now() / 1000))) : MUTE_DURATIONS[length][1];
    setBusy(true);
    try {
      await api.put(`/api/admin/mutes/${node}`, { duration_s, kinds, reason });
      onSaved();
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  const toggle = (k: string) => setKinds(kinds.includes(k) ? kinds.filter((x) => x !== k) : [...kinds, k]);
  return (
    <Modal
      open
      onClose={onClose}
      title={mute ? t("Edit") : t("Mute a node")}
      footer={
        <>
          <Button onClick={onClose}>{t("Cancel")}</Button>
          <Button variant="primary" loading={busy} onClick={save} disabled={node === null}>
            {t("Save")}
          </Button>
        </>
      }
    >
      <div className="grid gap-3.5 sm:grid-cols-2">
        <Field label={t("Node")}>
          <Select value={node ?? ""} disabled={!!mute} onChange={(e) => setNode(e.target.value === "" ? null : Number(e.target.value))}>
            {!mute && <option value="">{t("Choose a node")}</option>}
            {mute && <option value={mute.node_id}>{mute.node_name ?? `#${mute.node_id}`}</option>}
            {!mute &&
              nodes.map((n) => (
                <option key={n.id} value={n.id}>
                  {n.name}
                </option>
              ))}
          </Select>
        </Field>
        <Field label={t("For")}>
          <Select value={length} onChange={(e) => setLength(e.target.value === "keep" ? "keep" : Number(e.target.value))}>
            {mute && <option value="keep">{t("Keep as it is")}</option>}
            {MUTE_DURATIONS.map(([label], i) => (
              <option key={label} value={i}>
                {t(label)}
              </option>
            ))}
          </Select>
        </Field>
        <div className="space-y-2 sm:col-span-2">
          <span className="text-xs font-medium text-muted">{t("What to mute")}</span>
          <label className="flex cursor-pointer items-center gap-2 text-sm">
            <input type="radio" checked={all} onChange={() => setKinds([])} className="accent-(--accent)" />
            {t("Everything but SSH alerts")}
          </label>
          <label className="flex cursor-pointer items-center gap-2 text-sm">
            <input type="radio" checked={!all} onChange={() => setKinds(["offline"])} className="accent-(--accent)" />
            {t("Only these")}
          </label>
          {!all && (
            <div className="grid gap-1.5 pl-6 sm:grid-cols-2">
              {KINDS.map((k) => (
                <label key={k} className="flex cursor-pointer items-center gap-2 text-sm">
                  <input type="checkbox" checked={kinds.includes(k)} onChange={() => toggle(k)} className="accent-(--accent)" />
                  {t(RULE_LABEL[k])}
                </label>
              ))}
            </div>
          )}
          {kinds.some((k) => SECURITY.includes(k)) && (
            <p className="rounded-md border border-warn/25 bg-warn/10 px-3 py-2 text-xs text-warn">
              {t("SSH alerts tell you about logins you did not make. While muted, you will only see them in the history here.")}
            </p>
          )}
        </div>
        <Field label={t("Note")} className="sm:col-span-2">
          <Input value={reason} maxLength={200} placeholder={t("Optional")} onChange={(e) => setReason(e.target.value)} />
        </Field>
      </div>
    </Modal>
  );
}
