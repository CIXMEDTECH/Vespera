import { adminPath } from "../../lib/adminBase";
import { useEffect, useState } from "react";
import { Link, Navigate, useParams } from "react-router";
import { ChevronRight } from "lucide-react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, localText, type ThemeConfigItem, type ThemeList } from "../../lib/api";
import { useI18n } from "../../lib/i18n";
import { Button, Card, Empty, Field, Input, Select, Spinner, Switch, Tabs, Textarea, errorText, useToast } from "../../components/ui";
import { PageHeader } from "./AdminLayout";
import BuiltinThemeSettings from "./settings/BuiltinTheme";

/** `themes/:short/settings`: the built-in theme's settings, or the options a theme declares. */
export default function ThemeSettings() {
  const { short = "default" } = useParams();
  if (short === "default") return <BuiltinThemeSettings />;
  return <ManagedThemeSettings key={short} short={short} />;
}

interface Group {
  title: string;
  items: ThemeConfigItem[];
}

/** Split the items at `title` entries; items before the first title form an untitled group. */
function groups(items: ThemeConfigItem[], lang: string): Group[] {
  const out: Group[] = [];
  for (const item of items) {
    if (item.type === "title") out.push({ title: localText(item.name, lang), items: [] });
    else if (item.key) {
      if (!out.length) out.push({ title: "", items: [] });
      out[out.length - 1].items.push(item);
    }
  }
  return out.filter((g) => g.items.length);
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
  const [tab, setTab] = useState("0");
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
  const gs = groups(cfg.data.configuration, lang);
  const current = gs[Number(tab)] ?? gs[0];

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
      {!gs.length ? (
        <Card>
          <Empty title={t("This theme has no settings.")} />
        </Card>
      ) : (
        <>
          {gs.length > 1 && (
            <Tabs
              className="mb-4"
              value={String(gs.indexOf(current))}
              onChange={setTab}
              items={gs.map((g, i) => ({ value: String(i), label: g.title || t("General") }))}
            />
          )}
          <Card>
            <div className="grid gap-4 p-5 sm:grid-cols-2">
              {current.items.map((item) => (
                <ConfigField key={item.key} item={item} value={values[item.key]} onChange={(v) => setValues({ ...values, [item.key]: v })} />
              ))}
            </div>
          </Card>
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

function ConfigField({ item, value, onChange }: { item: ThemeConfigItem; value: unknown; onChange: (v: unknown) => void }) {
  const { lang } = useI18n();
  const label = localText(item.name, lang) || item.key;
  const hint = localText(item.help, lang) || undefined;
  switch (item.type) {
    case "switch":
      return (
        <div className="sm:col-span-2">
          <Switch checked={Boolean(value)} onChange={onChange} label={label} />
          {hint && <p className="mt-1 text-xs text-faint">{hint}</p>}
        </div>
      );
    case "number":
      return (
        <Field label={label} hint={hint}>
          <Input type="number" value={Number(value ?? 0)} onChange={(e) => onChange(Number(e.target.value))} />
        </Field>
      );
    case "textarea":
      return (
        <Field label={label} hint={hint} className="sm:col-span-2">
          <Textarea rows={4} value={String(value ?? "")} onChange={(e) => onChange(e.target.value)} />
        </Field>
      );
    case "color":
      return (
        <Field label={label} hint={hint}>
          <div className="flex gap-2">
            <input
              type="color"
              value={String(value || "#000000")}
              onChange={(e) => onChange(e.target.value)}
              className="h-9 w-12 shrink-0 cursor-pointer rounded-md border border-line bg-panel p-1"
            />
            <Input value={String(value ?? "")} onChange={(e) => onChange(e.target.value)} className="font-mono" />
          </div>
        </Field>
      );
    case "select":
      return (
        <Field label={label} hint={hint}>
          <Select value={String(value ?? "")} onChange={(e) => onChange(e.target.value)}>
            {item.options.map((o) => {
              const opt = typeof o === "string" ? { value: o, label: o } : o;
              return (
                <option key={opt.value} value={opt.value}>
                  {opt.label ?? opt.value}
                </option>
              );
            })}
          </Select>
        </Field>
      );
    default:
      return (
        <Field label={label} hint={hint}>
          <Input value={String(value ?? "")} onChange={(e) => onChange(e.target.value)} />
        </Field>
      );
  }
}
