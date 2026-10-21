import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type Settings } from "../../lib/api";
import { bytes, dateTime, duration } from "../../lib/format";
import { useI18n } from "../../lib/i18n";
import { Button, Card, CardHeader, Field, Input, Spinner, Textarea, errorText, useToast } from "../../components/ui";
import { PageHeader } from "./AdminLayout";

interface SystemInfo {
  version: string;
  git_sha: string;
  db_kind: string;
  db_size: number;
  nodes: number;
  online: number;
  uptime_s: number;
}

interface AuditRow {
  id: number;
  ts: number;
  kind: string;
  message: string;
  ip: string;
}

export default function SettingsPage() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const settings = useQuery({ queryKey: ["settings"], queryFn: () => api.get<Settings>("/api/admin/settings") });
  const system = useQuery({ queryKey: ["system"], queryFn: () => api.get<SystemInfo>("/api/admin/system") });
  const audit = useQuery({ queryKey: ["audit"], queryFn: () => api.get<AuditRow[]>("/api/admin/audit") });
  const [d, setD] = useState<Settings | null>(null);
  const [busy, setBusy] = useState(false);
  const [vacuuming, setVacuuming] = useState(false);
  useEffect(() => {
    if (settings.data) setD(settings.data);
  }, [settings.data]);

  if (!d)
    return (
      <div className="flex justify-center py-20">
        <Spinner />
      </div>
    );

  const save = async () => {
    setBusy(true);
    try {
      await api.put("/api/admin/settings", d);
      toast(t("Saved"));
      qc.invalidateQueries({ queryKey: ["settings"] });
      qc.invalidateQueries({ queryKey: ["site"] });
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  const vacuum = async () => {
    setVacuuming(true);
    try {
      await api.post("/api/admin/system/vacuum");
      await system.refetch();
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setVacuuming(false);
    }
  };

  return (
    <>
      <PageHeader title={t("Settings")} />
      <div className="grid gap-4 lg:grid-cols-3">
        <Card className="lg:col-span-2">
          <div className="grid gap-4 p-5 sm:grid-cols-2">
            <Field label={t("Site name")}>
              <Input value={d.site_name} onChange={(e) => setD({ ...d, site_name: e.target.value })} />
            </Field>
            <Field label={t("Site description")}>
              <Input value={d.site_description} onChange={(e) => setD({ ...d, site_description: e.target.value })} />
            </Field>
            <Field label={t("Panel URL")} hint={t("Used in agent install commands. Leave empty to use the address in your browser.")} className="sm:col-span-2">
              <Input value={d.panel_url} placeholder="https://status.example.com" onChange={(e) => setD({ ...d, panel_url: e.target.value })} />
            </Field>
            <Field
              label={t("Download mirror prefix")}
              hint={t("e.g. https://ghfast.top/ — speeds up GitHub downloads in mainland China.")}
              className="sm:col-span-2"
            >
              <Input value={d.install_mirror} placeholder="https://ghfast.top/" onChange={(e) => setD({ ...d, install_mirror: e.target.value })} />
            </Field>
            <Field label={t("Custom <head> HTML")} className="sm:col-span-2">
              <Textarea rows={4} className="font-mono text-xs" value={d.custom_head} onChange={(e) => setD({ ...d, custom_head: e.target.value })} />
            </Field>
          </div>
          <div className="flex justify-end border-t border-line px-5 py-3">
            <Button variant="primary" loading={busy} onClick={save}>
              {t("Save")}
            </Button>
          </div>
        </Card>
        <Card>
          <CardHeader title={t("System")} />
          {system.data && (
            <dl className="num space-y-2.5 p-5 text-sm">
              <Row k={t("Version")} v={`${system.data.version} (${system.data.git_sha})`} />
              <Row k={t("Database")} v={system.data.db_kind} />
              <Row k={t("Database size")} v={bytes(system.data.db_size)} />
              <Row k={t("Nodes")} v={`${system.data.online} / ${system.data.nodes}`} />
              <Row k={t("Panel uptime")} v={duration(system.data.uptime_s)} />
              <Button size="sm" className="mt-2 w-full" loading={vacuuming} onClick={vacuum}>
                {t("Compact database")}
              </Button>
            </dl>
          )}
        </Card>
      </div>
      <Card className="mt-4 overflow-x-auto">
        <CardHeader title={t("Audit log")} />
        <table className="w-full min-w-[640px] text-sm">
          <tbody>
            {(audit.data ?? []).slice(0, 100).map((a) => (
              <tr key={a.id} className="border-b border-line last:border-0">
                <td className="num px-5 py-2 text-xs whitespace-nowrap text-muted">{dateTime(a.ts)}</td>
                <td className="px-3 text-xs font-medium">{a.kind}</td>
                <td className="max-w-md truncate px-3 text-xs text-muted" title={a.message}>
                  {a.message}
                </td>
                <td className="px-5 font-mono text-xs text-faint">{a.ip}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </Card>
    </>
  );
}

function Row({ k, v }: { k: string; v: string }) {
  return (
    <div className="flex justify-between gap-3">
      <dt className="text-muted">{k}</dt>
      <dd className="truncate text-right">{v}</dd>
    </div>
  );
}
