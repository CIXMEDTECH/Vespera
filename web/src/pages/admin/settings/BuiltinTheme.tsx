import { CARD_BARS, CARD_ROWS, HOME_CARDS, type CardMetric, type HomeCard, type Settings } from "../../../lib/api";
import { useI18n } from "../../../lib/i18n";
import { Field, Select, Switch } from "../../../components/ui";
import { HOME_CARD_LABELS } from "../../../components/home/Summary";
import { CARD_METRIC_LABELS } from "../../../components/home/NodeCard";
import { Section, SettingsForm, type Setter } from "./SettingsForm";

/** Settings of the built-in theme (stored in the site settings, served by `/api/public/info`). */
export default function BuiltinThemeSettings() {
  const { t } = useI18n();
  return (
    <SettingsForm
      title={t("Built-in theme settings")}
      sub={t("Layout of the built-in public pages. Visitor visibility and branding are under System → Site.")}
    >
      {(d, set) => {
        const toggleCard = (c: HomeCard, on: boolean) =>
          set(
            "home_cards",
            HOME_CARDS.filter((x) => (x === c ? on : d.home_cards.includes(x))),
          );
        return (
          <>
            <Section title={t("Layout")}>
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
