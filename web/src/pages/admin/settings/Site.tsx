import { useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link2, RotateCcw, Trash2, Upload } from "lucide-react";
import { api } from "../../../lib/api";
import { useSite } from "../../../lib/hooks";
import { useI18n } from "../../../lib/i18n";
import { Logo } from "../../../components/TopBar";
import { dateTime } from "../../../lib/format";
import { Button, CopyButton, Field, IconButton, Input, Switch, Textarea, errorText, useConfirm, useToast } from "../../../components/ui";
import { Section, SettingsForm } from "./SettingsForm";

export default function SiteSettings() {
  const { t } = useI18n();
  return (
    <SettingsForm title={t("Site")} sub={t("Name, address and who can see the panel.")}>
      {(d, set) => (
        <>
          <Section title={t("Basic")}>
            <Field label={t("Site name")}>
              <Input value={d.site_name} onChange={(e) => set("site_name", e.target.value)} />
            </Field>
            <Field label={t("Site description")}>
              <Input value={d.site_description} onChange={(e) => set("site_description", e.target.value)} />
            </Field>
            <Field
              label={t("Panel URL")}
              hint={t("Used in agent install commands. Leave empty to use the address in your browser.")}
              className="sm:col-span-2"
            >
              <Input value={d.panel_url} placeholder="https://status.example.com" onChange={(e) => set("panel_url", e.target.value)} />
            </Field>
          </Section>
          <Section title={t("Access")}>
            <div className="space-y-1.5 sm:col-span-2">
              <Switch checked={d.private_site} onChange={(v) => set("private_site", v)} label={t("Private site")} />
              <p className="text-xs text-faint">{t("Visitors must sign in to see any page or public API.")}</p>
            </div>
            {d.private_site && <ShareLink base={d.panel_url} />}
          </Section>
          <Section title={t("Visitors")} sub={t("What guests can see, whatever the theme.")}>
            <div className="flex flex-col items-start gap-2.5 sm:col-span-2">
              <Switch checked={d.show_billing} onChange={(v) => set("show_billing", v)} label={t("Show price and expiry to visitors")} />
              <Switch checked={d.show_traffic} onChange={(v) => set("show_traffic", v)} label={t("Show cycle traffic and limits to visitors")} />
              <Switch checked={d.public_show_ip} onChange={(v) => set("public_show_ip", v)} label={t("Show IP addresses to visitors")} />
            </div>
          </Section>

          <Section title={t("Branding and custom code")} sub={t("Applies to every theme.")}>
            <LogoField />
            <Field label={t("Accent color")}>
              <div className="flex gap-2">
                <input
                  type="color"
                  value={d.accent_color || "#c7841a"}
                  onChange={(e) => set("accent_color", e.target.value)}
                  className="h-9 w-12 shrink-0 cursor-pointer rounded-md border border-line bg-panel p-1"
                />
                <Input
                  value={d.accent_color}
                  placeholder={t("Default")}
                  onChange={(e) => set("accent_color", e.target.value)}
                  className="min-w-0 font-mono"
                />
                {d.accent_color && (
                  <IconButton title={t("Reset")} onClick={() => set("accent_color", "")} className="size-9 shrink-0">
                    <RotateCcw className="size-4" />
                  </IconButton>
                )}
              </div>
            </Field>
            <Field label={t("Custom <head> HTML")} className="sm:col-span-2">
              <Textarea rows={3} className="font-mono text-xs" value={d.custom_head} onChange={(e) => set("custom_head", e.target.value)} />
            </Field>
            <Field label={t("Custom <body> HTML")} hint={t("Inserted before </body>, e.g. analytics or a footer notice.")} className="sm:col-span-2">
              <Textarea rows={3} className="font-mono text-xs" value={d.custom_body} onChange={(e) => set("custom_body", e.target.value)} />
            </Field>
          </Section>
        </>
      )}
    </SettingsForm>
  );
}

function LogoField() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const site = useSite();
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const upload = async (file: File) => {
    setBusy(true);
    try {
      const res = await fetch("/api/admin/branding/logo", { method: "POST", headers: { "content-type": file.type }, body: file });
      if (!res.ok) throw new Error((await res.json().catch(() => ({}))).error ?? res.statusText);
      await qc.invalidateQueries({ queryKey: ["site"] });
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  const remove = async () => {
    await api.del("/api/admin/branding/logo");
    qc.invalidateQueries({ queryKey: ["site"] });
  };
  return (
    <Field label={t("Site icon")} hint={t("PNG, SVG, ICO, WebP or JPEG up to 1 MB. Used as logo and favicon.")} className="sm:col-span-2">
      <div className="flex items-center gap-3">
        <Logo className="size-10" />
        <input
          ref={input}
          type="file"
          accept="image/png,image/svg+xml,image/x-icon,image/webp,image/jpeg"
          className="hidden"
          onChange={(e) => {
            const f = e.target.files?.[0];
            if (f) upload(f);
            e.target.value = "";
          }}
        />
        <Button size="sm" loading={busy} onClick={() => input.current?.click()}>
          <Upload className="size-3.5" />
          {t("Upload")}
        </Button>
        {(site.data?.logo_version ?? 0) > 0 && (
          <Button size="sm" variant="ghost" onClick={remove}>
            <Trash2 className="size-3.5" />
            {t("Reset")}
          </Button>
        )}
      </div>
    </Field>
  );
}

/** Temporary guest links for a private site. */
function ShareLink({ base }: { base: string }) {
  const { t } = useI18n();
  const toast = useToast();
  const confirm = useConfirm();
  const qc = useQueryClient();
  const share = useQuery({
    queryKey: ["share"],
    queryFn: () => api.get<{ path: string | null; expires_at: number | null }>("/api/admin/share"),
  });
  const [hours, setHours] = useState(24);
  const [busy, setBusy] = useState(false);
  const url = share.data?.path ? `${(base || window.location.origin).replace(/\/+$/, "")}${share.data.path}` : null;

  const create = async () => {
    if (url && !(await confirm({ title: t("Replace the current link?"), body: t("The current link stops working."), confirmText: t("Create") }))) return;
    setBusy(true);
    try {
      qc.setQueryData(["share"], await api.post("/api/admin/share", { hours }));
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  const revoke = async () => {
    try {
      await api.del("/api/admin/share");
      qc.invalidateQueries({ queryKey: ["share"] });
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };

  return (
    <div className="space-y-3 rounded-lg border border-line bg-panel-2/40 p-4 sm:col-span-2">
      <div>
        <div className="flex items-center gap-1.5 text-sm font-medium">
          <Link2 className="size-4 text-muted" />
          {t("Temporary share link")}
        </div>
        <p className="mt-0.5 text-xs text-faint">{t("Anyone with the link sees the public pages as a guest until it expires. It never grants admin access.")}</p>
      </div>
      {url && (
        <div className="space-y-1.5">
          <div className="flex gap-2">
            <Input readOnly value={url} className="min-w-0 font-mono text-xs" onFocus={(e) => e.target.select()} />
            <CopyButton text={url} />
            <Button size="sm" variant="danger" className="h-9" onClick={revoke}>
              {t("Revoke link")}
            </Button>
          </div>
          <p className="text-xs text-faint">{t("Expires {time}", { time: dateTime(share.data!.expires_at!) })}</p>
        </div>
      )}
      <div className="flex flex-wrap items-end gap-2">
        <Field label={t("Valid for (hours)")} className="w-36">
          <Input type="number" min={1} max={2160} value={hours} onChange={(e) => setHours(Number(e.target.value))} />
        </Field>
        <Button loading={busy} onClick={create}>
          {url ? t("Create a new link") : t("Create link")}
        </Button>
      </div>
    </div>
  );
}
