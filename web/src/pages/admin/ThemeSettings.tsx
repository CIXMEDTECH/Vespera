import { adminPath } from "../../lib/adminBase";
import { useEffect, useState } from "react";
import { Link, Navigate, useParams } from "react-router";
import { ChevronRight } from "lucide-react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, localText, type ThemeConfigItem, type ThemeList } from "../../lib/api";
import { useI18n } from "../../lib/i18n";
import { ConfigForm, hasSettings } from "../../components/ConfigForm";
import { Button, Card, Empty, Spinner, errorText, useToast } from "../../components/ui";
import { PageHeader } from "./AdminLayout";
import BuiltinThemeSettings from "./settings/BuiltinTheme";

/** `themes/:short/settings`: the built-in theme's settings, or the options a theme declares. */
export default function ThemeSettings() {
  const { short = "default" } = useParams();
  if (short === "default") return <BuiltinThemeSettings />;
  return <ManagedThemeSettings key={short} short={short} />;
}

function ManagedThemeSettings({ short }: { short: string }) {
  const { t, lang } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const list = useQuery({ queryKey: ["themes"], queryFn: () => api.get<ThemeList>("/api/admin/themes") });
  const cfg = useQuery({
    queryKey: ["theme-config", short],
    queryFn: () => api.get<{ configuration: ThemeConfigItem[]; values: Record<string, unknown> }>(`/api/admin/themes/${short}/config`),
  });
  const [values, setValues] = useState<Record<string, unknown> | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (cfg.data) setValues(cfg.data.values);
  }, [cfg.data]);

  const theme = list.data?.themes.find((m) => m.short === short);
  if (list.data && !theme) return <Navigate to={adminPath("themes")} replace />;
  if (!theme || !cfg.data || !values)
    return (
      <div className="flex justify-center py-20">
        <Spinner />
      </div>
    );

  const dirty = JSON.stringify(values) !== JSON.stringify(cfg.data.values);
  const save = async () => {
    setBusy(true);
    try {
      await api.put(`/api/admin/themes/${short}/config`, values);
      toast(t("Saved"));
      qc.invalidateQueries({ queryKey: ["theme-config", short] });
      qc.invalidateQueries({ queryKey: ["public-theme"] });
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <PageHeader
        title={localText(theme.menu_name, lang) || t("{theme} settings", { theme: theme.name })}
        sub={[theme.version && `v${theme.version}`, theme.author, list.data?.active !== short && t("Not the active theme")].filter(Boolean).join(" · ")}
        right={
          <Button variant="primary" loading={busy} disabled={!dirty} onClick={save}>
            {t("Save")}
          </Button>
        }
      />
      {!hasSettings(cfg.data.configuration) ? (
        <Card>
          <Empty title={t("This theme has no settings.")} />
        </Card>
      ) : (
        <>
          <ConfigForm items={cfg.data.configuration} values={values} onChange={setValues} />
        </>
      )}
      {theme.builtin && (
        <Link to={adminPath("themes/default/settings")} className="mt-4 block">
          <Card className="flex items-center gap-3 p-4 transition-colors hover:bg-panel-2">
            <div className="min-w-0 flex-1">
              <div className="text-sm font-medium">{t("Layout and node cards")}</div>
              <p className="mt-0.5 text-xs text-muted">{t("Default layout, summary items and node card contents are shared by all built-in themes.")}</p>
            </div>
            <ChevronRight className="size-4 shrink-0 text-faint" />
          </Card>
        </Link>
      )}
    </>
  );
}
