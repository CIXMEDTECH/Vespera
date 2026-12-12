import { useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Moon, Sun, Trash2, Upload } from "lucide-react";
import { api, type Settings } from "../../../lib/api";
import { useSite } from "../../../lib/hooks";
import { useI18n } from "../../../lib/i18n";
import { Logo } from "../../../components/TopBar";
import { ACCENT_PRESETS, BG_PRESETS, DEFAULT_ACCENT, applyThemeColors, bgFits } from "../../../lib/themeColors";
import { Button, ColorSwatches, Field, Input, Select, Slider, Textarea, errorText, useToast } from "../../../components/ui";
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
          </Section>

          <LivePreview d={d} />
          <Section
            title={t("Colors")}
            sub={t("Each mode has its own background and accent. Panels, borders and fields are mixed from the background, so they follow it. The background applies to the default theme and these admin pages; skins keep their own.")}
          >
            {(["light", "dark"] as const).map((mode) => {
              const bg = d[`bg_color_${mode}`];
              const bad = bg !== "" && !bgFits(mode, bg);
              return (
                <div key={mode} className="space-y-4 rounded-lg border border-line bg-panel-2/40 p-4">
                  <div className="flex items-center gap-1.5 text-sm font-medium">
                    {mode === "light" ? <Sun className="size-4 text-muted" /> : <Moon className="size-4 text-muted" />}
                    {mode === "light" ? t("Light mode") : t("Dark mode")}
                  </div>
                  <div className="space-y-1.5">
                    <div className="text-xs font-medium text-muted">{t("Background color")}</div>
                    <ColorSwatches
                      value={bg}
                      onChange={(v) => set(`bg_color_${mode}`, v)}
                      presets={BG_PRESETS[mode]}
                      fallback={mode === "light" ? "#f5f4f1" : "#100f0f"}
                      defaultLabel={t("Default")}
                      customLabel={t("Custom color")}
                      invalid={bad}
                    />
                    <p className={bad ? "text-xs text-bad" : "text-xs text-faint"}>
                      {bad
                        ? mode === "light"
                          ? t("Too dark for the dark text of light mode. Pick a paler color.")
                          : t("Too light for the light text of dark mode. Pick a deeper color.")
                        : t("Default: a faint tint of the accent.")}
                    </p>
                  </div>
                  <div className="space-y-1.5">
                    <div className="text-xs font-medium text-muted">{t("Accent color")}</div>
                    <ColorSwatches
                      value={d[`accent_${mode}`]}
                      onChange={(v) => set(`accent_${mode}`, v)}
                      presets={ACCENT_PRESETS[mode]}
                      fallback={DEFAULT_ACCENT[mode]}
                      defaultLabel={t("Default")}
                      customLabel={t("Custom color")}
                    />
                  </div>
                </div>
              );
            })}
          </Section>

          <Section title={t("Type and shape")}>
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
              <Slider
                min={0}
                max={40}
                step={1}
                value={d.bg_blur}
                label={t("Blur (px)")}
                onChange={(v) => set("bg_blur", v)}
                right={<span className="num w-11 text-right font-mono text-xs text-muted">{d.bg_blur} px</span>}
              />
            </Field>
            <Field label={t("Dimming (%)")}>
              <Slider
                min={0}
                max={90}
                step={1}
                value={d.bg_overlay}
                label={t("Dimming (%)")}
                onChange={(v) => set("bg_overlay", v)}
                right={<span className="num w-11 text-right font-mono text-xs text-muted">{d.bg_overlay}%</span>}
              />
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

/** Shows the draft colors on the page while editing, and the saved ones again on leaving. */
function LivePreview({ d }: { d: Settings }) {
  const qc = useQueryClient();
  const { accent_light, accent_dark, bg_color_light, bg_color_dark } = d;
  useEffect(() => {
    applyThemeColors({ accent_light, accent_dark, bg_color_light, bg_color_dark });
  }, [accent_light, accent_dark, bg_color_light, bg_color_dark]);
  useEffect(
    () => () => {
      const saved = qc.getQueryData<Settings>(["settings"]);
      if (saved) applyThemeColors(saved);
    },
    [qc],
  );
  return null;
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
