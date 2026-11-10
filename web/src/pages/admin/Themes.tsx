import { adminPath } from "../../lib/adminBase";
import { useRef, useState } from "react";
import { Link } from "react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, ExternalLink, Palette, Settings2, Trash2, Upload } from "lucide-react";
import { api, type ThemeList, type ThemeManifest } from "../../lib/api";
import { useI18n } from "../../lib/i18n";
import { Badge, Button, Card, IconButton, Spinner, cx, errorText, useConfirm, useToast } from "../../components/ui";
import { PageHeader } from "./AdminLayout";

function SettingsLink({ short }: { short: string }) {
  const { t } = useI18n();
  return (
    <Link
      to={adminPath(`themes/${short}/settings`)}
      title={t("Settings")}
      className="inline-flex size-8 items-center justify-center rounded-md text-muted transition-colors hover:bg-panel-2 hover:text-fg"
    >
      <Settings2 className="size-4" />
    </Link>
  );
}

export default function ThemesPage() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const confirm = useConfirm();
  const list = useQuery({ queryKey: ["themes"], queryFn: () => api.get<ThemeList>("/api/admin/themes") });
  const input = useRef<HTMLInputElement>(null);
  const [uploading, setUploading] = useState(false);

  const refresh = () => {
    qc.invalidateQueries({ queryKey: ["themes"] });
    qc.invalidateQueries({ queryKey: ["site"] });
    qc.invalidateQueries({ queryKey: ["public-theme"] });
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
  const skins = list.data?.themes.filter((m) => m.builtin) ?? [];
  const installed = list.data?.themes.filter((m) => !m.builtin) ?? [];
  return (
    <>
      <PageHeader
        title={t("Themes")}
        sub={
          <>
            {t("Themes replace the public pages. Admin and login always use the built-in UI.")}{" "}
            {t("Branding, colors, fonts and background shared by every theme:")}{" "}
            <Link to={adminPath("appearance")} className="text-fg underline-offset-2 hover:underline">
              {t("Global theme settings")}
            </Link>
          </>
        }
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
            description={t("The default dashboard. Its layout and cards are set on its settings page.")}
            preview={<BuiltinPreview />}
            active={active === "default"}
            onActivate={() => activate("default")}
            actions={<SettingsLink short="default" />}
          />
          {skins.map((m) => (
            <ThemeCard
              key={m.short}
              name={m.name}
              meta={`Vespera · ${t("Built-in")}`}
              description={t(m.description)}
              preview={m.short === "ios6" ? <Ios6Preview /> : <AuroraPreview />}
              active={active === m.short}
              onActivate={() => activate(m.short)}
              actions={<SettingsLink short={m.short} />}
            />
          ))}
          {installed.map((m) => (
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
                  {m.configuration.length > 0 && <SettingsLink short={m.short} />}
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
          href="https://github.com/CIXMEDTECH/Vespera/blob/main/docs/THEME.md"
          target="_blank"
          rel="noopener"
          className="inline-flex items-center gap-0.5 text-muted hover:text-fg"
        >
          {t("Theme development guide")}
          <ExternalLink className="size-3" />
        </a>
      </p>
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

/** Glossy navigation bar over pinstripes and grouped cells. */
function Ios6Preview() {
  return (
    <div
      className="flex h-full w-full flex-col"
      style={{ background: "repeating-linear-gradient(90deg, #c5ccd4 0 5px, #cbd2d8 5px 7px)" }}
    >
      <div
        className="flex h-[18%] items-center justify-center border-b border-[#2d3642]"
        style={{ background: "linear-gradient(#b0bccd, #889bb3 50%, #8195af 51%, #6d84a2)" }}
      >
        <div className="h-1.5 w-1/4 rounded-full bg-white/90" />
      </div>
      <div className="grid flex-1 grid-cols-2 gap-2 p-3">
        {Array.from({ length: 4 }, (_, i) => (
          <div key={i} className="rounded-md border border-[#a5aab2] bg-white p-1.5 shadow-[0_1px_0_#fff]">
            <div className="h-1 w-1/2 rounded bg-[#4c566c]/60" />
            <div className="mt-1.5 h-1.5 rounded-full bg-[#c9ced6] shadow-[inset_0_1px_1px_rgba(0,0,0,.3)]">
              <div className="h-full rounded-full" style={{ width: `${35 + i * 15}%`, background: "linear-gradient(#8bc0ff, #2a6fdb)" }} />
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}

/** Frosted cards over an aurora gradient. */
function AuroraPreview() {
  return (
    <div
      className="relative h-full w-full overflow-hidden"
      style={{ background: "radial-gradient(at 15% 20%, #6ee7b7, transparent 55%), radial-gradient(at 85% 30%, #93c5fd, transparent 55%), radial-gradient(at 50% 90%, #c4b5fd, transparent 60%), #e2e8f0" }}
    >
      <div className="absolute top-[14%] left-[10%] grid w-[80%] grid-cols-3 gap-1.5">
        {Array.from({ length: 3 }, (_, i) => (
          <div key={i} className="rounded-md border border-white/60 bg-white/45 p-1.5 backdrop-blur-sm">
            <div className="h-1 w-2/3 rounded bg-slate-600/40" />
            <div className="mt-1 h-2 w-1/2 rounded bg-slate-800/70" />
          </div>
        ))}
      </div>
      <div className="absolute top-[48%] left-[10%] flex w-[80%] gap-1.5">
        <div className="relative aspect-square w-1/3 rounded-full border border-white/60 bg-slate-900/70">
          <div className="absolute top-1/3 left-1/3 size-1 rounded-full bg-emerald-400" />
          <div className="absolute top-1/2 left-2/3 size-1 rounded-full bg-emerald-400" />
        </div>
        <div className="flex-1 space-y-1 rounded-md border border-white/60 bg-white/45 p-1.5 backdrop-blur-sm">
          <div className="h-1 rounded bg-emerald-500/70" />
          <div className="h-1 w-2/3 rounded bg-sky-500/60" />
          <div className="h-1 w-1/2 rounded bg-violet-500/60" />
        </div>
      </div>
    </div>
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
