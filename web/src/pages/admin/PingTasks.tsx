import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Pencil, Plus, Trash2 } from "lucide-react";
import { api, type AdminNode, type PingTask } from "../../lib/api";
import { useI18n } from "../../lib/i18n";
import { Badge, Button, Card, Empty, Field, IconButton, Input, Modal, Select, Spinner, Switch, errorText, useConfirm, useToast } from "../../components/ui";
import { PageHeader } from "./AdminLayout";

export function NodePicker({ nodes, value, onChange }: { nodes: AdminNode[]; value: number[]; onChange: (v: number[]) => void }) {
  return (
    <div className="flex max-h-44 flex-wrap gap-1.5 overflow-y-auto rounded-md border border-line bg-panel-2 p-2">
      {nodes.map((n) => {
        const on = value.includes(n.id);
        return (
          <button
            type="button"
            key={n.id}
            onClick={() => onChange(on ? value.filter((x) => x !== n.id) : [...value, n.id])}
            className={`h-7 rounded-md border px-2.5 text-xs transition-colors ${on ? "border-accent bg-accent/10 text-accent" : "border-line bg-panel text-muted hover:text-fg"}`}
          >
            {n.name}
          </button>
        );
      })}
    </div>
  );
}

export default function PingTasks() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const confirm = useConfirm();
  const tasks = useQuery({ queryKey: ["ping-tasks"], queryFn: () => api.get<PingTask[]>("/api/admin/ping-tasks") });
  const nodes = useQuery({ queryKey: ["admin-nodes"], queryFn: () => api.get<AdminNode[]>("/api/admin/nodes") });
  const [editing, setEditing] = useState<PingTask | "new" | null>(null);

  const remove = async (task: PingTask) => {
    if (!(await confirm({ title: t("Delete ping task"), body: task.name, confirmText: t("Delete"), danger: true }))) return;
    try {
      await api.del(`/api/admin/ping-tasks/${task.id}`);
      qc.invalidateQueries({ queryKey: ["ping-tasks"] });
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };

  return (
    <>
      <PageHeader
        title={t("Latency monitoring")}
        sub={t("Probes run on the agents and report round-trip time.")}
        right={
          <Button variant="primary" onClick={() => setEditing("new")}>
            <Plus className="size-4" />
            {t("Add task")}
          </Button>
        }
      />
      <Card className="overflow-x-auto">
        {tasks.isLoading ? (
          <div className="flex justify-center py-14">
            <Spinner />
          </div>
        ) : !tasks.data?.length ? (
          <Empty title={t("No ping tasks yet")} />
        ) : (
          <table className="w-full min-w-[640px] text-sm">
            <thead>
              <tr className="border-b border-line text-left text-xs text-muted">
                <th className="px-4 py-2.5 font-medium">{t("Name")}</th>
                <th className="px-3 py-2.5 font-medium">{t("Kind")}</th>
                <th className="px-3 py-2.5 font-medium">{t("Target")}</th>
                <th className="px-3 py-2.5 font-medium">{t("Interval (s)")}</th>
                <th className="px-3 py-2.5 font-medium">{t("Nodes")}</th>
                <th className="px-4 py-2.5 text-right font-medium">{t("Actions")}</th>
              </tr>
            </thead>
            <tbody>
              {tasks.data.map((task) => (
                <tr key={task.id} className="border-b border-line last:border-0">
                  <td className="px-4 py-2.5 font-medium">{task.name}</td>
                  <td className="px-3">
                    <Badge tone="info">{task.kind.toUpperCase()}</Badge>
                  </td>
                  <td className="px-3 font-mono text-xs">{task.target}</td>
                  <td className="num px-3 text-xs">{task.interval_s}</td>
                  <td className="px-3 text-xs text-muted">{task.all_nodes ? t("All nodes") : task.node_ids.length}</td>
                  <td className="px-4">
                    <div className="flex justify-end gap-0.5">
                      <IconButton onClick={() => setEditing(task)}>
                        <Pencil className="size-4" />
                      </IconButton>
                      <IconButton onClick={() => remove(task)} className="hover:text-bad">
                        <Trash2 className="size-4" />
                      </IconButton>
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
      {editing && (
        <TaskEditor
          task={editing === "new" ? null : editing}
          nodes={nodes.data ?? []}
          onClose={() => setEditing(null)}
          onSaved={() => {
            setEditing(null);
            qc.invalidateQueries({ queryKey: ["ping-tasks"] });
          }}
        />
      )}
    </>
  );
}

function TaskEditor({ task, nodes, onClose, onSaved }: { task: PingTask | null; nodes: AdminNode[]; onClose: () => void; onSaved: () => void }) {
  const { t } = useI18n();
  const toast = useToast();
  const [d, setD] = useState({
    name: task?.name ?? "",
    kind: task?.kind ?? "icmp",
    target: task?.target ?? "",
    interval_s: task?.interval_s ?? 60,
    all_nodes: task?.all_nodes ?? true,
    node_ids: task?.node_ids ?? [],
    weight: task?.weight ?? 0,
  });
  const [busy, setBusy] = useState(false);
  const save = async () => {
    setBusy(true);
    try {
      if (task) await api.put(`/api/admin/ping-tasks/${task.id}`, d);
      else await api.post("/api/admin/ping-tasks", d);
      onSaved();
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  const placeholder = d.kind === "tcp" ? "1.1.1.1:443" : d.kind === "http" ? "https://example.com" : "1.1.1.1";
  return (
    <Modal
      open
      onClose={onClose}
      title={task ? t("Edit") : t("Add task")}
      footer={
        <>
          <Button onClick={onClose}>{t("Cancel")}</Button>
          <Button variant="primary" loading={busy} onClick={save} disabled={!d.name.trim() || !d.target.trim()}>
            {t("Save")}
          </Button>
        </>
      }
    >
      <div className="grid gap-3.5 sm:grid-cols-2">
        <Field label={t("Name")} className="sm:col-span-2">
          <Input autoFocus value={d.name} onChange={(e) => setD({ ...d, name: e.target.value })} />
        </Field>
        <Field label={t("Kind")}>
          <Select value={d.kind} onChange={(e) => setD({ ...d, kind: e.target.value as PingTask["kind"] })}>
            <option value="icmp">ICMP</option>
            <option value="tcp">TCP</option>
            <option value="http">HTTP</option>
          </Select>
        </Field>
        <Field label={t("Interval (s)")}>
          <Input type="number" min={5} value={d.interval_s} onChange={(e) => setD({ ...d, interval_s: Number(e.target.value) })} />
        </Field>
        <Field label={t("Target")} className="sm:col-span-2">
          <Input value={d.target} placeholder={placeholder} onChange={(e) => setD({ ...d, target: e.target.value })} className="font-mono" />
        </Field>
        <div className="space-y-2 sm:col-span-2">
          <Switch checked={d.all_nodes} onChange={(v) => setD({ ...d, all_nodes: v })} label={t("All nodes")} />
          {!d.all_nodes && <NodePicker nodes={nodes} value={d.node_ids} onChange={(v) => setD({ ...d, node_ids: v })} />}
        </div>
      </div>
    </Modal>
  );
}
