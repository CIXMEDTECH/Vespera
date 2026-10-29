import { useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { RotateCcw, Trash2, Upload } from "lucide-react";
import { api, type Settings } from "../../../lib/api";
import { useSite } from "../../../lib/hooks";
import { useI18n } from "../../../lib/i18n";
import { Logo } from "../../../components/TopBar";
import { Button, Field, IconButton, Input, Select, Textarea, errorText, useToast } from "../../../components/ui";
import { Section, SettingsForm } from "./SettingsForm";

/** Global theme settings: branding, colors, fonts, background and custom code shared by every theme. */
export default function ThemeGlobal() {
  const { t } = useI18n();
  return (
    <SettingsForm
      title={t("Global theme settings")}
      sub={t("Styles shared by every theme, built-in or installed. Each theme's own options are behind the gear on its card.")}
    >
      {(d, set) => (
        <>
          <Section title={t("Branding")}>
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
          </Section>

          <Section title={t("Colors and type")}>
            <Field label={t("Default color mode")} hint={t("For visitors who have not picked light or dark themselves.")}>
              <Select value={d.color_mode} onChange={(e) => set("color_mode", e.target.value as Settings["color_mode"])}>
                <option value="auto">{t("Follow the system")}</option>
                <option value="light">{t("Always light")}</option>
                <option value="dark">{t("Always dark")}</option>
              </Select>
            </Field>
            <Field label={t("Corner radius")}>
              <Select value={d.radius} onChange={(e) => set("radius", e.target.value as Settings["radius"])}>
                <option value="none">{t("Square")}</option>
                <option value="small">{t("Small")}</option>
                <option value="default">{t("Default")}</option>
                <option value="large">{t("Large")}</option>
              </Select>
            </Field>
            <Field
              label={t("Font family")}
              hint={t("A CSS font-family list. Web fonts can be loaded in the custom <head> HTML below.")}
              className="sm:col-span-2"
            >
              <Input
                value={d.font_family}
                placeholder={t("Default")}
                onChange={(e) => set("font_family", e.target.value)}
                className="font-mono"
              />
            </Field>
          </Section>

          <Section title={t("Background")} sub={t("An image behind the public pages. Admin pages keep a plain background.")}>
            <Field label={t("Light mode image URL")}>
              <Input value={d.bg_light} placeholder="https://…" onChange={(e) => set("bg_light", e.target.value)} />
            </Field>
            <Field label={t("Dark mode image URL")} hint={t("Leave empty to use the light mode image.")}>
              <Input value={d.bg_dark} placeholder="https://…" onChange={(e) => set("bg_dark", e.target.value)} />
            </Field>
            <Field label={t("Blur (px)")}>
              <Input type="number" min={0} max={40} value={d.bg_blur} onChange={(e) => set("bg_blur", Number(e.target.value))} />
            </Field>
            <Field label={t("Dimming (%)")}>
              <Input type="number" min={0} max={90} value={d.bg_overlay} onChange={(e) => set("bg_overlay", Number(e.target.value))} />
            </Field>
          </Section>

          <Section title={t("Custom code")}>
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
