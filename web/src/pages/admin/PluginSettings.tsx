import { useEffect, useState } from "react";
import { Navigate, useParams } from "react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { adminPath } from "../../lib/adminBase";
import { api, localText, type ThemeConfigItem } from "../../lib/api";
import { useI18n } from "../../lib/i18n";
import { usePlugins } from "../../lib/plugins";
import { ConfigForm, hasSettings } from "../../components/ConfigForm";
import { Button, Card, Empty, Spinner, errorText, useToast } from "../../components/ui";
import { PageHeader } from "./AdminLayout";

/** `plugins/:id/settings`: the options a plugin declares. Saving restarts a running plugin with them. */
export default function PluginSettings() {
  const { id = "" } = useParams();
  return <Settings key={id} id={id} />;
}

function Settings({ id }: { id: string }) {
  const { t, lang } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const list = usePlugins();
  const cfg = useQuery({
    queryKey: ["plugin-config", id],
    queryFn: () => api.get<{ configuration: ThemeConfigItem[]; values: Record<string, unknown> }>(`/api/admin/plugins/${id}/config`),
  });
  const [values, setValues] = useState<Record<string, unknown> | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (cfg.data) setValues(cfg.data.values);
  }, [cfg.data]);

  const plugin = list.data?.find((p) => p.id === id);
  if ((list.data && !plugin) || cfg.isError) return <Navigate to={adminPath("plugins")} replace />;
  if (!plugin || !cfg.data || !values)
    return (
      <div className="flex justify-center py-20">
        <Spinner />
      </div>
    );

  const dirty = JSON.stringify(values) !== JSON.stringify(cfg.data.values);
  const save = async () => {
    setBusy(true);
    try {
      const r = await api.put<{ error: string | null }>(`/api/admin/plugins/${id}/config`, values);
      if (r.error) toast(t("Saved, but the plugin did not start: {error}", { error: r.error }), "bad");
      else toast(t("Saved"));
      qc.invalidateQueries({ queryKey: ["plugin-config", id] });
      qc.invalidateQueries({ queryKey: ["plugins"] });
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <PageHeader
        title={t("{theme} settings", { theme: localText(plugin.manifest?.name, lang) || id })}
        sub={[`v${plugin.version}`, plugin.manifest?.author, !plugin.enabled && t("The plugin is off")].filter(Boolean).join(" · ")}
        right={
          <Button variant="primary" loading={busy} disabled={!dirty} onClick={save}>
            {t("Save")}
          </Button>
        }
      />
      {!hasSettings(cfg.data.configuration) ? (
        <Card>
          <Empty title={t("This plugin has no settings.")} />
        </Card>
      ) : (
        <ConfigForm items={cfg.data.configuration} values={values} onChange={setValues} />
      )}
    </>
  );
}
