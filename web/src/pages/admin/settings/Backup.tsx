import { adminPath } from "../../../lib/adminBase";
import { useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Download, RotateCcw, Upload } from "lucide-react";
import { api } from "../../../lib/api";
import { bytes } from "../../../lib/format";
import { useI18n } from "../../../lib/i18n";
import { Button, Card, CardHeader, Modal, Spinner, Switch, errorText, useConfirm, useToast } from "../../../components/ui";
import { PageHeader } from "../AdminLayout";

interface BackupInfo {
  meta_size: number;
  mon_kind: string;
  mon_size: number;
  metrics_available: boolean;
}

export default function BackupSettings() {
  const { t } = useI18n();
  const toast = useToast();
  const confirm = useConfirm();
  const info = useQuery({ queryKey: ["backup"], queryFn: () => api.get<BackupInfo>("/api/admin/backup") });
  const [metrics, setMetrics] = useState(false);
  const [uploading, setUploading] = useState(false);
  const [restarting, setRestarting] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const d = info.data;

  const restore = async (file: File) => {
    const ok = await confirm({
      title: t("Restore this backup?"),
      body: t("Settings, nodes, rules, themes and accounts are replaced by the backup's, and the panel restarts. The current files are kept in a pre-restore folder."),
      confirmText: t("Restore"),
      danger: true,
    });
    if (!ok) return;
    setUploading(true);
    try {
      const res = await fetch("/api/admin/backup/restore", { method: "POST", headers: { "content-type": "application/zip" }, body: file });
      const body = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(body.error ?? res.statusText);
      setRestarting(true);
      waitForRestart();
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setUploading(false);
    }
  };

  return (
    <>
      <PageHeader title={t("Backup & restore")} sub={t("Download the panel's data, or bring it back from a backup.")} />
      {!d ? (
        <div className="flex justify-center py-14">
          <Spinner />
        </div>
      ) : (
        <div className="space-y-4">
          <Card>
            <CardHeader title={t("Download a backup")} />
            <div className="space-y-4 p-5">
              <p className="text-sm text-muted">
                {t("Contains settings, nodes, alert rules and channels, ping tasks, accounts, installed themes and the site icon ({size}).", {
                  size: bytes(d.meta_size),
                })}
              </p>
              {d.metrics_available ? (
                <Switch
                  checked={metrics}
                  onChange={setMetrics}
                  label={t("Include monitoring history ({size})", { size: bytes(d.mon_size) })}
                />
              ) : (
                <p className="text-xs text-faint">
                  {d.mon_kind === "postgres"
                    ? t("Monitoring history is in PostgreSQL; back it up with pg_dump.")
                    : t("Monitoring history is stored outside the data directory and is not included.")}
                </p>
              )}
              <a href={`/api/admin/backup/download${metrics ? "?metrics=true" : ""}`} download>
                <Button variant="primary">
                  <Download className="size-4" />
                  {t("Download backup")}
                </Button>
              </a>
            </div>
          </Card>
          <Card>
            <CardHeader title={t("Restore")} />
            <div className="space-y-4 p-5">
              <p className="text-sm text-muted">
                {t("Upload a backup zip. The panel restarts to apply it, so it must run under Docker or a service manager that restarts it (e.g. systemd Restart=always).")}
              </p>
              <input
                ref={input}
                type="file"
                accept=".zip,application/zip"
                className="hidden"
                onChange={(e) => {
                  const f = e.target.files?.[0];
                  if (f) restore(f);
                  e.target.value = "";
                }}
              />
              <Button variant="danger" loading={uploading} onClick={() => input.current?.click()}>
                <Upload className="size-4" />
                {t("Upload and restore")}
              </Button>
            </div>
          </Card>
        </div>
      )}
      <Modal open={restarting} onClose={() => {}} title={t("Restoring")}>
        <div className="flex items-center gap-3 py-2 text-sm text-muted">
          <RotateCcw className="size-4 animate-spin" />
          {t("The panel is restarting. This page reloads when it is back.")}
        </div>
      </Modal>
    </>
  );
}

/** Poll until the panel answers again, then reload (the session may be gone with the restored accounts). */
function waitForRestart() {
  let down = false;
  let tries = 0;
  const tick = async () => {
    tries++;
    try {
      const res = await fetch("/api/health", { cache: "no-store" });
      // A fast restart may go unnoticed; reload after a while anyway.
      if (res.ok && (down || tries > 12)) {
        window.location.href = adminPath();
        return;
      }
      if (!res.ok) down = true;
    } catch {
      down = true;
    }
    setTimeout(tick, 1500);
  };
  setTimeout(tick, 1000);
}
