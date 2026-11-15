import { useAdminNodes } from "../../lib/hooks";
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ExternalLink, Gauge, Pencil, Plus, Trash2 } from "lucide-react";
import { api, type AdminNode, type PingTask, type StatusPageConfig } from "../../lib/api";
import { useI18n } from "../../lib/i18n";
import { Badge, Button, Card, Checkbox, Empty, Field, IconButton, Input, Modal, Spinner, Switch, Textarea, errorText, useConfirm, useToast } from "../../components/ui";
import { BadgeSnippet } from "../../components/BadgeSnippet";
import { NodeSelector } from "../../components/NodeSelector";
import { PageHeader } from "./AdminLayout";

export default function StatusPages() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const confirm = useConfirm();
  const pages = useQuery({ queryKey: ["status-pages"], queryFn: () => api.get<StatusPageConfig[]>("/api/admin/status-pages") });
  const nodes = useAdminNodes();
  const tasks = useQuery({ queryKey: ["ping-tasks"], queryFn: () => api.get<PingTask[]>("/api/admin/ping-tasks") });
  const [edit, setEdit] = useState<StatusPageConfig | "new" | null>(null);

  const remove = async (p: StatusPageConfig) => {
    if (!(await confirm({ title: t("Delete status page"), body: p.title, confirmText: t("Delete"), danger: true }))) return;
    try {
      await api.del(`/api/admin/status-pages/${p.id}`);
      qc.invalidateQueries({ queryKey: ["status-pages"] });
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };

  return (
    <>
      <PageHeader
        title={t("Status pages")}
        sub={t("Publish the availability of chosen nodes at a path of your own.")}
        right={
          <Button variant="primary" onClick={() => setEdit("new")}>
            <Plus className="size-4" />
            {t("Add page")}
          </Button>
        }
      />
      <Card>
        {pages.isLoading ? (
          <div className="flex justify-center py-14">
            <Spinner />
          </div>
        ) : !pages.data?.length ? (
          <Empty icon={<Gauge className="size-6" />} title={t("No status pages yet")} />
        ) : (
          <div className="divide-y divide-line">
            {pages.data.map((p) => (
              <div key={p.id} className="flex items-center gap-3 px-5 py-3">
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2 text-sm font-medium">
                    {p.title}
                    {!p.enabled && <Badge>{t("Off")}</Badge>}
                  </div>
                  <div className="mt-0.5 text-xs text-faint">
                    <span className="font-mono">/{p.slug}</span> · {t("{n} nodes", { n: p.node_ids.length })}
                  </div>
                </div>
                {p.enabled && (
                  <a href={`/${p.slug}`} target="_blank" rel="noreferrer" title={t("Open")} className="inline-flex size-8 items-center justify-center rounded-md text-muted hover:bg-panel-2 hover:text-fg">
                    <ExternalLink className="size-4" />
                  </a>
                )}
                <IconButton onClick={() => setEdit(p)}>
                  <Pencil className="size-4" />
                </IconButton>
                <IconButton onClick={() => remove(p)} className="hover:text-bad">
                  <Trash2 className="size-4" />
                </IconButton>
              </div>
            ))}
          </div>
        )}
      </Card>
      {edit && (
        <PageEditor
          page={edit === "new" ? null : edit}
          nodes={nodes.data ?? []}
          tasks={tasks.data ?? []}
          onClose={() => setEdit(null)}
          onSaved={() => {
            setEdit(null);
            qc.invalidateQueries({ queryKey: ["status-pages"] });
          }}
        />
      )}
    </>
  );
}

function PageEditor({ page, nodes, tasks, onClose, onSaved }: { page: StatusPageConfig | null; nodes: AdminNode[]; tasks: PingTask[]; onClose: () => void; onSaved: () => void }) {
  const { t } = useI18n();
  const toast = useToast();
  const [d, setD] = useState({
    slug: page?.slug ?? "status",
    title: page?.title ?? "",
    description: page?.description ?? "",
    node_ids: page?.node_ids ?? [],
    task_ids: page?.task_ids ?? [],
    show_latency: page?.show_latency ?? true,
    enabled: page?.enabled ?? true,
  });
  const [busy, setBusy] = useState(false);
  const save = async () => {
    setBusy(true);
    try {
      if (page) await api.put(`/api/admin/status-pages/${page.id}`, d);
      else await api.post("/api/admin/status-pages", d);
      onSaved();
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  const toggleTask = (id: number, on: boolean) => setD({ ...d, task_ids: on ? [...d.task_ids, id] : d.task_ids.filter((x) => x !== id) });
  return (
    <Modal
      open
      wide
      onClose={onClose}
      title={page ? t("Edit") : t("Add page")}
      footer={
        <>
          <Button onClick={onClose}>{t("Cancel")}</Button>
          <Button variant="primary" loading={busy} onClick={save} disabled={!d.title.trim() || !d.slug.trim()}>
            {t("Save")}
          </Button>
        </>
      }
    >
      <div className="grid gap-3.5 sm:grid-cols-2">
        <Field label={t("Title")}>
          <Input autoFocus value={d.title} onChange={(e) => setD({ ...d, title: e.target.value })} />
        </Field>
        <Field label={t("Path")} hint={t("Lowercase letters, digits and dashes.")}>
          <div className="flex items-center gap-1.5">
            <span className="text-sm text-faint">/</span>
            <Input value={d.slug} className="font-mono" onChange={(e) => setD({ ...d, slug: e.target.value.toLowerCase() })} />
          </div>
        </Field>
        <Field label={t("Description")} className="sm:col-span-2">
          <Textarea rows={2} value={d.description} onChange={(e) => setD({ ...d, description: e.target.value })} />
        </Field>
        <div className="space-y-1.5 sm:col-span-2">
          <span className="text-xs font-medium text-muted">{t("Nodes")}</span>
          <NodeSelector fixedList nodes={nodes} value={{ all_nodes: false, node_ids: d.node_ids }} onChange={(v) => setD({ ...d, node_ids: v.node_ids })} />
        </div>
        <div className="flex flex-col gap-2.5 sm:col-span-2">
          <Switch checked={d.show_latency} onChange={(v) => setD({ ...d, show_latency: v })} label={t("Show current latency")} />
          {d.show_latency && tasks.length > 0 && (
            <div className="flex flex-wrap gap-x-4 gap-y-1.5">
              {tasks.map((x) => (
                <Checkbox key={x.id} checked={d.task_ids.includes(x.id)} onChange={(v) => toggleTask(x.id, v)} label={x.name} />
              ))}
            </div>
          )}
          <Switch checked={d.enabled} onChange={(v) => setD({ ...d, enabled: v })} label={t("Published")} />
        </div>
        {page && (
          <div className="space-y-1.5 sm:col-span-2">
            <span className="text-xs font-medium text-muted">{t("Badge")}</span>
            <BadgeSnippet path={`/badge/status/${page.slug}.svg`} link={`/${page.slug}`} name={page.title} unavailable={page.enabled ? undefined : t("Publish the page to get its badge.")} />
          </div>
        )}
        <p className="text-xs text-warn sm:col-span-2">
          {t("Anyone with the link can see this page without logging in, even on a private site, and hidden nodes picked here are shown. It lists node names, regions, availability and the chosen task names, never IP addresses or probe targets.")}
        </p>
      </div>
    </Modal>
  );
}
