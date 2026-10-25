import { useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, ExternalLink, Palette, Settings2, Trash2, Upload } from "lucide-react";
import { api, type ThemeConfigItem, type ThemeManifest } from "../../lib/api";
import { useI18n } from "../../lib/i18n";
import {
  Badge,
  Button,
  Card,
  Field,
  IconButton,
  Input,
  Modal,
  Select,
  Spinner,
  Switch,
  Textarea,
  cx,
  errorText,
  useConfirm,
  useToast,
} from "../../components/ui";
import { PageHeader } from "./AdminLayout";

interface ThemeList {
  active: string;
  themes: ThemeManifest[];
}

export default function ThemesPage() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const confirm = useConfirm();
  const list = useQuery({ queryKey: ["themes"], queryFn: () => api.get<ThemeList>("/api/admin/themes") });
  const input = useRef<HTMLInputElement>(null);
  const [uploading, setUploading] = useState(false);
  const [configuring, setConfiguring] = useState<ThemeManifest | null>(null);

  const refresh = () => {
    qc.invalidateQueries({ queryKey: ["themes"] });
    qc.invalidateQueries({ queryKey: ["site"] });
  };
  const upload = async (file: File) => {
    setUploading(true);
    try {
      const res = await fetch("/api/admin/themes", { method: "POST", headers: { "content-type": "application/zip" }, body: file });
      const body = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(body.error ?? res.statusText);
      toast(t("Installed {name}", { name: body.name }));
      refresh();
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setUploading(false);
    }
  };
  const activate = async (short: string) => {
    try {
      await api.post(`/api/admin/themes/${short}/activate`);
      refresh();
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };
  const remove = async (m: ThemeManifest) => {
    if (!(await confirm({ title: t("Delete theme"), body: m.name, confirmText: t("Delete"), danger: true }))) return;
    try {
      await api.del(`/api/admin/themes/${m.short}`);
      refresh();
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };

  const active = list.data?.active ?? "default";
  return (
    <>
      <PageHeader
        title={t("Themes")}
        sub={t("Themes replace the public pages. Admin and login always use the built-in UI.")}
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
              {t("Upload theme")}
            </Button>
          </>
        }
      />
      {list.isLoading ? (
        <div className="flex justify-center py-14">
          <Spinner />
        </div>
      ) : (
        <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
          <ThemeCard
            name={t("Built-in")}
            meta={`Vespera · ${t("Default theme")}`}
            description={t("The default dashboard, customizable under Settings → Public page.")}
            preview={<BuiltinPreview />}
            active={active === "default"}
            onActivate={() => activate("default")}
          />
          {list.data?.themes.map((m) => (
            <ThemeCard
              key={m.short}
              name={m.name}
              meta={[m.version && `v${m.version}`, m.author].filter(Boolean).join(" · ")}
              description={m.description}
              preview={
                m.preview ? (
                  <img src={`/api/admin/themes/${m.short}/preview`} alt="" className="h-full w-full object-cover" />
                ) : (
                  <Palette className="size-8 text-faint" />
                )
              }
              active={active === m.short}
              onActivate={() => activate(m.short)}
              actions={
                <>
                  {m.configuration.length > 0 && (
                    <IconButton title={t("Configure")} onClick={() => setConfiguring(m)}>
                      <Settings2 className="size-4" />
                    </IconButton>
                  )}
                  <IconButton title={t("Delete")} onClick={() => remove(m)} className="hover:text-bad">
                    <Trash2 className="size-4" />
                  </IconButton>
                </>
              }
            />
          ))}
        </div>
      )}
      <p className="mt-5 text-xs text-faint">
        {t("Only install themes you trust: theme scripts run on the panel's origin.")}{" "}
        <a
          href="https://github.com/cidmex/Vespera/blob/main/docs/THEME.md"
          target="_blank"
          rel="noopener"
          className="inline-flex items-center gap-0.5 text-muted hover:text-fg"
        >
          {t("Theme development guide")}
          <ExternalLink className="size-3" />
        </a>
      </p>
      {configuring && <ThemeConfig theme={configuring} onClose={() => setConfiguring(null)} />}
    </>
  );
}

function ThemeCard({
  name,
  meta,
  description,
  preview,
  active,
  onActivate,
  actions,
}: {
  name: string;
  meta: string;
  description: string;
  preview: React.ReactNode;
  active: boolean;
  onActivate: () => void;
  actions?: React.ReactNode;
}) {
  const { t } = useI18n();
  return (
    <Card className={cx("overflow-hidden", active && "ring-2 ring-accent/60")}>
      <div className="flex aspect-[16/9] items-center justify-center overflow-hidden border-b border-line bg-panel-2">{preview}</div>
      <div className="p-4">
        <div className="flex items-start gap-2">
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-2">
              <h3 className="truncate text-sm font-semibold">{name}</h3>
              {active && (
                <Badge tone="accent">
                  <Check className="size-3" />
                  {t("Active")}
                </Badge>
              )}
            </div>
            <p className="mt-0.5 truncate text-xs text-faint">{meta}</p>
          </div>
          <div className="flex shrink-0">{actions}</div>
        </div>
        {description && <p className="mt-2 line-clamp-2 text-xs text-muted">{description}</p>}
        {!active && (
          <Button size="sm" className="mt-3 w-full" onClick={onActivate}>
            {t("Use this theme")}
          </Button>
        )}
      </div>
    </Card>
  );
}

function BuiltinPreview() {
  return (
    <div className="grid w-3/4 grid-cols-3 gap-1.5">
      {Array.from({ length: 6 }, (_, i) => (
        <div key={i} className="rounded border border-line bg-panel p-1.5">
          <div className="h-1 w-2/3 rounded bg-faint/40" />
          <div className="mt-1.5 h-1 rounded bg-accent/70" style={{ width: `${30 + ((i * 37) % 60)}%` }} />
          <div className="mt-1 h-1 rounded bg-ok/60" style={{ width: `${20 + ((i * 53) % 70)}%` }} />
        </div>
      ))}
    </div>
  );
}

function ThemeConfig({ theme, onClose }: { theme: ThemeManifest; onClose: () => void }) {
  const { t } = useI18n();
  const toast = useToast();
  const cfg = useQuery({
    queryKey: ["theme-config", theme.short],
    queryFn: () => api.get<{ configuration: ThemeConfigItem[]; values: Record<string, unknown> }>(`/api/admin/themes/${theme.short}/config`),
  });
  const [values, setValues] = useState<Record<string, unknown> | null>(null);
  const [busy, setBusy] = useState(false);
  const v = values ?? cfg.data?.values ?? {};
  const set = (k: string, val: unknown) => setValues({ ...v, [k]: val });

  const save = async () => {
    setBusy(true);
    try {
      await api.put(`/api/admin/themes/${theme.short}/config`, v);
      toast(t("Saved"));
      onClose();
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      open
      onClose={onClose}
      title={`${t("Configure")} · ${theme.name}`}
      footer={
        <>
          <Button onClick={onClose}>{t("Cancel")}</Button>
          <Button variant="primary" loading={busy} onClick={save}>
            {t("Save")}
          </Button>
        </>
      }
    >
      {!cfg.data ? (
        <Spinner />
      ) : (
        <div className="space-y-3.5">
          {cfg.data.configuration.map((item) => (
            <ConfigField key={item.key} item={item} value={v[item.key]} onChange={(val) => set(item.key, val)} />
          ))}
        </div>
      )}
    </Modal>
  );
}

function ConfigField({ item, value, onChange }: { item: ThemeConfigItem; value: unknown; onChange: (v: unknown) => void }) {
  const label = item.name || item.key;
  const hint = item.help ?? undefined;
  switch (item.type) {
    case "switch":
      return (
        <div>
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
        <Field label={label} hint={hint}>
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
