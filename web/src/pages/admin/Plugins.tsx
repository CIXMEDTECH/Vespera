import { useRef, useState } from "react";
import { Link } from "react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AppWindow, ExternalLink, Puzzle, ScrollText, Settings2, ShieldAlert, Trash2, Upload } from "lucide-react";
import { adminPath } from "../../lib/adminBase";
import { api, ApiError, localText, type PluginInfo } from "../../lib/api";
import { bytes } from "../../lib/format";
import { useI18n } from "../../lib/i18n";
import { PERMISSION_TEXT, SENSITIVE, pluginIcon, usePlugins } from "../../lib/plugins";
import { hasSettings } from "../../components/ConfigForm";
import { Badge, Button, Card, Empty, IconButton, Modal, Spinner, Switch, cx, errorText, useConfirm, useToast } from "../../components/ui";
import { PageHeader } from "./AdminLayout";

/** Installed plugins: upload, review what one asks for, turn it on and off, read its log. */
export default function PluginsPage() {
  const { t, lang } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const confirm = useConfirm();
  const list = usePlugins();
  const input = useRef<HTMLInputElement>(null);
  const [uploading, setUploading] = useState(false);
  const [review, setReview] = useState<PluginInfo | null>(null);
  const [logs, setLogs] = useState<PluginInfo | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const refresh = () => qc.invalidateQueries({ queryKey: ["plugins"] });

  const upload = async (file: File) => {
    setUploading(true);
    try {
      const res = await fetch("/api/admin/plugins", { method: "POST", headers: { "content-type": "application/zip" }, body: file });
      const body = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(body.error ?? res.statusText);
      toast(t("Installed {name}", { name: `${body.id} ${body.version}` }));
      await refresh();
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setUploading(false);
    }
  };
  const enable = async (p: PluginInfo, approve: string) => {
    setBusy(p.id);
    try {
      await api.post(`/api/admin/plugins/${p.id}/enable`, { approve });
      setReview(null);
    } catch (e) {
      // Not approved yet: show what it asks for.
      if (e instanceof ApiError && e.status === 409) setReview(p);
      else toast(errorText(e), "bad");
    } finally {
      setBusy(null);
      refresh();
    }
  };
  const disable = async (p: PluginInfo) => {
    setBusy(p.id);
    try {
      await api.post(`/api/admin/plugins/${p.id}/disable`);
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(null);
      refresh();
    }
  };
  const remove = async (p: PluginInfo) => {
    const name = localText(p.manifest?.name, lang) || p.id;
    if (!(await confirm({ title: t("Delete plugin"), body: t("{name}, with its settings and everything it stored.", { name }), confirmText: t("Delete"), danger: true }))) return;
    try {
      await api.del(`/api/admin/plugins/${p.id}`);
      refresh();
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };

  return (
    <>
      <PageHeader
        title={t("Plugins")}
        sub={t("Plugins add to what the panel does. Each runs in a sandbox and can only do what you approve, but a plugin you approve does act on your panel: install ones you trust.")}
        right={
          <>
            <input
              ref={input}
              type="file"
              accept=".zip,application/zip"
              className="hidden"
              onChange={(e) => {
                const f = e.target.files?.[0];
                if (f) upload(f);
                e.target.value = "";
              }}
            />
            <Button variant="primary" loading={uploading} onClick={() => input.current?.click()}>
              <Upload className="size-4" />
              {t("Upload plugin")}
            </Button>
          </>
        }
      />
      {list.isLoading ? (
        <div className="flex justify-center py-14">
          <Spinner />
        </div>
      ) : !list.data?.length ? (
        <Card>
          <Empty icon={<Puzzle className="size-6" />} title={t("No plugins installed")}>
            <a
              href="https://github.com/CIXMEDTECH/Vespera/blob/main/docs/PLUGIN.md"
              target="_blank"
              rel="noopener"
              className="inline-flex items-center gap-1 text-sm text-muted hover:text-fg"
            >
              {t("Plugin development")}
              <ExternalLink className="size-3.5" />
            </a>
          </Empty>
        </Card>
      ) : (
        <div className="grid gap-4 lg:grid-cols-2">
          {list.data.map((p) => {
            const m = p.manifest;
            const Icon = pluginIcon(m?.icon);
            return (
              <Card key={p.id} className="flex flex-col">
                <div className="flex items-start gap-3 p-5">
                  <span className="flex size-10 shrink-0 items-center justify-center rounded-lg border border-line bg-panel-2 text-muted">
                    <Icon className="size-5" />
                  </span>
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                      <span className="truncate text-sm font-semibold">{localText(m?.name, lang) || p.id}</span>
                      <span className="num text-xs text-faint">v{p.version}</span>
                      {p.builtin && <Badge>{t("Built in")}</Badge>}
                      {p.running ? (
                        <Badge tone="ok">{t("Running")}</Badge>
                      ) : p.last_error ? (
                        <Badge tone="bad">{t("Stopped")}</Badge>
                      ) : p.needs_approval && m ? (
                        <Badge tone="warn">{t("Needs approval")}</Badge>
                      ) : (
                        <Badge>{t("Off")}</Badge>
                      )}
                    </div>
                    <p className="mt-1 line-clamp-2 text-xs text-muted">{localText(m?.description, lang)}</p>
                    {m?.author && <p className="mt-1 text-[11px] text-faint">{m.author}</p>}
                  </div>
                  {m && (
                    <span className={cx(busy === p.id && "pointer-events-none opacity-60")}>
                      <Switch checked={p.enabled} onChange={(on) => (on ? (p.needs_approval ? setReview(p) : enable(p, p.approval_hash)) : disable(p))} />
                    </span>
                  )}
                </div>
                {p.last_error && (
                  <p className="mx-5 mb-4 rounded-md border border-bad/20 bg-bad/10 px-3 py-2 text-xs break-words text-bad">{p.last_error}</p>
                )}
                <div className="mt-auto flex flex-wrap items-center gap-1 border-t border-line px-3 py-2">
                  {p.running &&
                    m?.pages.map((page, i) => (
                      <Link
                        key={page.file}
                        to={adminPath(`plugins/${p.id}/page/${i}`)}
                        className="inline-flex h-8 items-center gap-1.5 rounded-md px-2 text-xs font-medium text-muted transition-colors hover:bg-panel-2 hover:text-fg"
                      >
                        <AppWindow className="size-3.5" />
                        {localText(page.title, lang)}
                      </Link>
                    ))}
                  {m && hasSettings(m.configuration) && (
                    <Link
                      to={adminPath(`plugins/${p.id}/settings`)}
                      className="inline-flex h-8 items-center gap-1.5 rounded-md px-2 text-xs font-medium text-muted transition-colors hover:bg-panel-2 hover:text-fg"
                    >
                      <Settings2 className="size-3.5" />
                      {t("Settings")}
                    </Link>
                  )}
                  {p.stats && <span className="num ml-2 text-[11px] text-faint">{bytes(p.stats.memory)}</span>}
                  <span className="ml-auto flex">
                    <IconButton title={t("Log")} onClick={() => setLogs(p)}>
                      <ScrollText className="size-4" />
                    </IconButton>
                    {m?.url && (
                      <a
                        href={m.url}
                        target="_blank"
                        rel="noopener"
                        title={t("Website")}
                        className="inline-flex size-8 items-center justify-center rounded-md text-muted transition-colors hover:bg-panel-2 hover:text-fg"
                      >
                        <ExternalLink className="size-4" />
                      </a>
                    )}
                    {!p.builtin && (
                      <IconButton title={t("Delete")} onClick={() => remove(p)} className="hover:text-bad">
                        <Trash2 className="size-4" />
                      </IconButton>
                    )}
                  </span>
                </div>
              </Card>
            );
          })}
        </div>
      )}
      {review && <ReviewDialog plugin={review} busy={busy === review.id} onClose={() => setReview(null)} onApprove={() => enable(review, review.approval_hash)} />}
      {logs && <LogDialog plugin={logs} onClose={() => setLogs(null)} />}
    </>
  );
}

/** What a plugin asks for, to be agreed to before it runs. */
function ReviewDialog({ plugin, busy, onClose, onApprove }: { plugin: PluginInfo; busy: boolean; onClose: () => void; onApprove: () => void }) {
  const { t, lang } = useI18n();
  const m = plugin.manifest!;
  return (
    <Modal
      open
      onClose={onClose}
      title={t("Enable {name}?", { name: localText(m.name, lang) || plugin.id })}
      footer={
        <>
          <Button onClick={onClose}>{t("Cancel")}</Button>
          <Button variant="primary" loading={busy} onClick={onApprove}>
            {t("Approve and enable")}
          </Button>
        </>
      }
    >
      <div className="space-y-3 text-sm">
        <p className="text-muted">{t("It will be able to do the following, and nothing else. An update that asks for more is turned off until you approve it again.")}</p>
        <ul className="divide-y divide-line rounded-lg border border-line">
          <li className="px-3 py-2">{t("Keep its own settings and stored values, and run on a schedule")}</li>
          {m.permissions.map((perm) => (
            <li key={perm} className="flex items-start gap-2 px-3 py-2">
              {SENSITIVE.includes(perm) && <ShieldAlert className="mt-0.5 size-4 shrink-0 text-warn" />}
              <span className="min-w-0">
                {t(PERMISSION_TEXT[perm] ?? perm)}
                {perm === "http" && m.http.length > 0 && <span className="num mt-0.5 block font-mono text-xs text-muted">{m.http.join(", ")}</span>}
                {perm === "routes:public" && m.public_routes.length > 0 && (
                  <span className="num mt-0.5 block font-mono text-xs text-muted">{m.public_routes.map((r) => `/api/plugin/${plugin.id}${r}`).join(", ")}</span>
                )}
              </span>
            </li>
          ))}
        </ul>
        <p className="text-xs text-faint">{t("Limits: {mem} MB of memory, {ms} ms per run.", { mem: m.limits.memory_mb, ms: m.limits.timeout_ms })}</p>
      </div>
    </Modal>
  );
}

function LogDialog({ plugin, onClose }: { plugin: PluginInfo; onClose: () => void }) {
  const { t } = useI18n();
  const q = useQuery({
    queryKey: ["plugin-logs", plugin.id],
    queryFn: () => api.get<{ lines: string[] }>(`/api/admin/plugins/${plugin.id}/logs`),
    refetchInterval: 3000,
  });
  return (
    <Modal open wide onClose={onClose} title={t("Log of {name}", { name: plugin.id })} footer={<Button onClick={onClose}>{t("Close")}</Button>}>
      {!q.data ? (
        <div className="flex justify-center py-10">
          <Spinner />
        </div>
      ) : !q.data.lines.length ? (
        <p className="py-8 text-center text-sm text-faint">{t("Nothing logged since the panel started.")}</p>
      ) : (
        <pre className="num max-h-[60vh] overflow-auto rounded-lg border border-line bg-panel-2 p-3 font-mono text-xs leading-relaxed break-words whitespace-pre-wrap">
          {q.data.lines.join("\n")}
        </pre>
      )}
      <p className="mt-2 text-xs text-faint">{t("The last 64 KB, kept in memory only.")}</p>
    </Modal>
  );
}
