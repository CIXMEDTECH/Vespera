import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { CalendarClock, Pencil, Plus, Trash2 } from "lucide-react";
import { api, type AdminNode, type MaintenanceWindow } from "../../../lib/api";
import { dateTime } from "../../../lib/format";
import { useI18n } from "../../../lib/i18n";
import { Badge, Button, Card, Empty, Field, IconButton, Input, Modal, Spinner, errorText, useConfirm, useToast } from "../../../components/ui";
import { NodeSelector, selectionSummary } from "../../../components/NodeSelector";
import { PageHeader } from "../AdminLayout";

const nowSecs = () => Math.floor(Date.now() / 1000);

/** Unix seconds as the value of a `datetime-local` input, in local time. */
function toInput(ts: number): string {
  const d = new Date(ts * 1000);
  return new Date(d.getTime() - d.getTimezoneOffset() * 60_000).toISOString().slice(0, 16);
}

export default function Maintenance() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const confirm = useConfirm();
  const list = useQuery({ queryKey: ["maintenance"], queryFn: () => api.get<MaintenanceWindow[]>("/api/admin/maintenance") });
  const nodes = useQuery({ queryKey: ["admin-nodes"], queryFn: () => api.get<AdminNode[]>("/api/admin/nodes") });
  const [edit, setEdit] = useState<MaintenanceWindow | "new" | null>(null);
  const refresh = () => qc.invalidateQueries({ queryKey: ["maintenance"] });

  const remove = async (m: MaintenanceWindow) => {
    if (!(await confirm({ title: t("Delete maintenance window"), body: m.name, confirmText: t("Delete"), danger: true }))) return;
    try {
      await api.del(`/api/admin/maintenance/${m.id}`);
      refresh();
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };
  const endNow = async (m: MaintenanceWindow) => {
    try {
      await api.put(`/api/admin/maintenance/${m.id}`, { ...m, ends_at: nowSecs() });
      refresh();
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };

  const now = nowSecs();
  return (
    <>
      <PageHeader
        title={t("Maintenance windows")}
        sub={t("Offline, high load and latency alerts stay quiet during a window. SSH, login, traffic and expiry alerts are still sent.")}
        right={
          <Button variant="primary" onClick={() => setEdit("new")}>
            <Plus className="size-4" />
            {t("Add window")}
          </Button>
        }
      />
      <Card>
        {list.isLoading ? (
          <div className="flex justify-center py-14">
            <Spinner />
          </div>
        ) : !list.data?.length ? (
          <Empty icon={<CalendarClock className="size-6" />} title={t("No maintenance windows")} />
        ) : (
          <div className="divide-y divide-line">
            {list.data.map((m) => {
              const active = m.starts_at <= now && now < m.ends_at;
              const over = m.ends_at <= now;
              return (
                <div key={m.id} className="flex items-center gap-3 px-5 py-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2 text-sm font-medium">
                      {m.name}
                      {active ? <Badge tone="info">{t("Active")}</Badge> : over ? <Badge>{t("Ended")}</Badge> : <Badge tone="accent">{t("Scheduled")}</Badge>}
                    </div>
                    <div className="num mt-0.5 text-xs text-faint">
                      {dateTime(m.starts_at)} – {dateTime(m.ends_at)} · {selectionSummary(t, m)}
                    </div>
                  </div>
                  {active && (
                    <Button size="sm" variant="ghost" onClick={() => endNow(m)}>
                      {t("End now")}
                    </Button>
                  )}
                  <IconButton onClick={() => setEdit(m)}>
                    <Pencil className="size-4" />
                  </IconButton>
                  <IconButton onClick={() => remove(m)} className="hover:text-bad">
                    <Trash2 className="size-4" />
                  </IconButton>
                </div>
              );
            })}
          </div>
        )}
      </Card>
      {edit && (
        <WindowEditor
          window={edit === "new" ? null : edit}
          nodes={nodes.data ?? []}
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

function WindowEditor({ window: w, nodes, onClose, onSaved }: { window: MaintenanceWindow | null; nodes: AdminNode[]; onClose: () => void; onSaved: () => void }) {
  const { t } = useI18n();
  const toast = useToast();
  const [d, setD] = useState({
    name: w?.name ?? "",
    all_nodes: w?.all_nodes ?? false,
    node_ids: w?.node_ids ?? [],
    starts_at: w?.starts_at ?? nowSecs(),
    ends_at: w?.ends_at ?? nowSecs() + 3600,
  });
  const [busy, setBusy] = useState(false);
  const save = async () => {
    setBusy(true);
    try {
      if (w) await api.put(`/api/admin/maintenance/${w.id}`, d);
      else await api.post("/api/admin/maintenance", d);
      onSaved();
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  const time = (k: "starts_at" | "ends_at", label: string) => (
    <Field label={label}>
      <Input
        type="datetime-local"
        value={toInput(d[k])}
        onChange={(e) => {
          const v = new Date(e.target.value).getTime();
          if (!Number.isNaN(v)) setD({ ...d, [k]: Math.floor(v / 1000) });
        }}
      />
    </Field>
  );
  const quiet = (hours: number) => {
    const start = nowSecs();
    setD({ ...d, starts_at: start, ends_at: start + hours * 3600 });
  };
  return (
    <Modal
      open
      wide
      onClose={onClose}
      title={w ? t("Edit") : t("Add window")}
      footer={
        <>
          <Button onClick={onClose}>{t("Cancel")}</Button>
          <Button variant="primary" loading={busy} onClick={save} disabled={!d.name.trim() || d.ends_at <= d.starts_at}>
            {t("Save")}
          </Button>
        </>
      }
    >
      <div className="grid gap-3.5 sm:grid-cols-2">
        <Field label={t("Name")} className="sm:col-span-2">
          <Input autoFocus value={d.name} placeholder={t("e.g. Kernel upgrade")} onChange={(e) => setD({ ...d, name: e.target.value })} />
        </Field>
        {time("starts_at", t("Starts"))}
        {time("ends_at", t("Ends"))}
        <div className="flex flex-wrap items-center gap-1.5 sm:col-span-2">
          <span className="text-xs text-muted">{t("From now for")}</span>
          {[1, 4, 24].map((h) => (
            <Button key={h} size="sm" onClick={() => quiet(h)}>
              {t("{n}h", { n: h })}
            </Button>
          ))}
        </div>
        <div className="space-y-1.5 sm:col-span-2">
          <span className="text-xs font-medium text-muted">{t("Nodes")}</span>
          <NodeSelector nodes={nodes} value={d} onChange={(v) => setD({ ...d, ...v })} />
        </div>
      </div>
    </Modal>
  );
}
