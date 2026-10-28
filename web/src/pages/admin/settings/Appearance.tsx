import { useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { RotateCcw, Trash2, Upload } from "lucide-react";
import { api, CARD_BARS, CARD_ROWS, HOME_CARDS, type CardMetric, type HomeCard, type Settings } from "../../../lib/api";
import { useSite } from "../../../lib/hooks";
import { useI18n } from "../../../lib/i18n";
import { Logo } from "../../../components/TopBar";
import { Button, Field, IconButton, Input, Select, Switch, Textarea, errorText, useToast } from "../../../components/ui";
import { HOME_CARD_LABELS } from "../../../components/home/Summary";
import { CARD_METRIC_LABELS } from "../../../components/home/NodeCard";
import { Section, SettingsForm, type Setter } from "./SettingsForm";

export default function AppearanceSettings() {
  const { t } = useI18n();
  return (
    <SettingsForm title={t("Home page")} sub={t("Applies to the built-in theme; field visibility applies to every theme.")}>
      {(d, set) => {
        const toggleCard = (c: HomeCard, on: boolean) =>
          set(
            "home_cards",
            HOME_CARDS.filter((x) => (x === c ? on : d.home_cards.includes(x))),
          );
        return (
          <>
            <Section title={t("Layout")}>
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
              <Field label={t("Default layout")}>
                <Select value={d.default_view} onChange={(e) => set("default_view", e.target.value as Settings["default_view"])}>
                  <option value="cards">{t("Cards")}</option>
                  <option value="table">{t("Table")}</option>
                </Select>
              </Field>
              <Field label={t("Offline nodes")}>
                <Select
                  value={d.offline_position}
                  onChange={(e) => set("offline_position", e.target.value as Settings["offline_position"])}
                >
                  <option value="last">{t("Move to the end")}</option>
                  <option value="first">{t("Move to the front")}</option>
                  <option value="keep">{t("Keep their place")}</option>
                </Select>
              </Field>
              <div className="flex items-end pb-2">
                <Switch checked={d.card_ping_chart} onChange={(v) => set("card_ping_chart", v)} label={t("Latency chart button on cards")} />
              </div>
            </Section>

            <Section
              title={t("Summary")}
              sub={t("Items shown above the node list. Visitors can still hide items for themselves.")}
            >
              <div className="flex flex-col items-start gap-2.5 sm:col-span-2">
                {HOME_CARDS.map((c) => (
                  <Switch key={c} checked={d.home_cards.includes(c)} onChange={(v) => toggleCard(c, v)} label={t(HOME_CARD_LABELS[c])} />
                ))}
              </div>
            </Section>

            <Section title={t("Node cards")} sub={t("What each card on the home page shows. A traffic quota bar is added for nodes with a limit.")}>
              <MetricGroup title={t("Usage bars")} items={CARD_BARS} d={d} set={set} />
              <MetricGroup title={t("Details")} items={["spark", ...CARD_ROWS]} d={d} set={set} />
            </Section>

            <Section title={t("Visitors")}>
              <div className="flex flex-col items-start gap-2.5 sm:col-span-2">
                <Switch checked={d.show_billing} onChange={(v) => set("show_billing", v)} label={t("Show price and expiry to visitors")} />
                <Switch checked={d.show_traffic} onChange={(v) => set("show_traffic", v)} label={t("Show cycle traffic and limits to visitors")} />
                <Switch checked={d.public_show_ip} onChange={(v) => set("public_show_ip", v)} label={t("Show IP addresses to visitors")} />
              </div>
            </Section>

            <Section title={t("Branding and custom code")}>
              <LogoField />
              <Field label={t("Custom <head> HTML")} className="sm:col-span-2">
                <Textarea rows={3} className="font-mono text-xs" value={d.custom_head} onChange={(e) => set("custom_head", e.target.value)} />
              </Field>
              <Field label={t("Custom <body> HTML")} hint={t("Inserted before </body>, e.g. analytics or a footer notice.")} className="sm:col-span-2">
                <Textarea rows={3} className="font-mono text-xs" value={d.custom_body} onChange={(e) => set("custom_body", e.target.value)} />
              </Field>
            </Section>
          </>
        );
      }}
    </SettingsForm>
  );
}

function MetricGroup({ title, items, d, set }: { title: string; items: readonly CardMetric[]; d: Settings; set: Setter }) {
  const { t } = useI18n();
  const toggle = (m: CardMetric, on: boolean) => set("card_metrics", on ? [...d.card_metrics.filter((x) => x !== m), m] : d.card_metrics.filter((x) => x !== m));
  return (
    <div className="space-y-2.5">
      <div className="text-xs font-medium text-muted">{title}</div>
      <div className="flex flex-col items-start gap-2.5">
        {items.map((m) => (
          <Switch key={m} checked={d.card_metrics.includes(m)} onChange={(v) => toggle(m, v)} label={t(CARD_METRIC_LABELS[m])} />
        ))}
      </div>
    </div>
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
