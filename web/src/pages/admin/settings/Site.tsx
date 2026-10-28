import { useI18n } from "../../../lib/i18n";
import { Field, Input, Switch } from "../../../components/ui";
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
          </Section>
        </>
      )}
    </SettingsForm>
  );
}
