import { CARD_BARS, CARD_CHARTS, CARD_ROWS, CARD_SPARKS, HOME_CARDS, type CardChart, type CardMetric, type CardSpark, type HomeCard, type Settings } from "../../../lib/api";
import { useI18n } from "../../../lib/i18n";
import { Field, Select, Switch } from "../../../components/ui";
import { HOME_CARD_LABELS } from "../../../components/home/Summary";
import { CARD_CHART_LABELS, CARD_METRIC_LABELS, CARD_SPARK_LABELS } from "../../../components/home/NodeCard";
import { Section, SettingsForm, type Setter } from "./SettingsForm";

/** Settings of the built-in theme (stored in the site settings, served by `/api/public/info`). */
export default function BuiltinThemeSettings() {
  const { t } = useI18n();
  return (
    <SettingsForm
      title={t("Built-in theme settings")}
      sub={t("Layout of the built-in public pages, shared by the default, iOS 6 and Aurora themes.")}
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
              <Field label={t("Chart button on cards")} hint={t("Which chart the button opens first. The others are one tab away.")}>
                <Select
                  value={d.card_ping_chart ? d.card_chart : "off"}
                  onChange={(e) => {
                    const v = e.target.value;
                    set("card_ping_chart", v !== "off");
                    if (v !== "off") set("card_chart", v as CardChart);
                  }}
                >
                  <option value="off">{t("Off")}</option>
                  {CARD_CHARTS.map((c) => (
                    <option key={c} value={c}>
                      {t(CARD_CHART_LABELS[c])}
                    </option>
                  ))}
                </Select>
              </Field>
              <div className="space-y-1 sm:col-span-2">
                <Switch checked={d.visitor_info} onChange={(v) => set("visitor_info", v)} label={t("Show visitors their IP address on the home page")} />
                <p className="text-xs text-faint">
                  {t("A small bar in the bottom left corner with the visitor's own IP address, region and network. A click on the address masks it, and the bar can be folded away. Nothing is stored.")}
                </p>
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
              <div className="space-y-2.5">
                <MetricGroup title={t("Details")} items={CARD_ROWS} d={d} set={set} />
                <Field label={t("Trend line")} hint={t("Recent live values, drawn under the usage bars. All cards share one scale, so heights can be compared between servers.")}>
                  <Select
                    value={d.card_metrics.includes("spark") ? d.card_spark : "off"}
                    onChange={(e) => {
                      const v = e.target.value;
                      const rest = d.card_metrics.filter((x) => x !== "spark");
                      set("card_metrics", v === "off" ? rest : [...rest, "spark"]);
                      if (v !== "off") set("card_spark", v as CardSpark);
                    }}
                  >
                    <option value="off">{t("Off")}</option>
                    {CARD_SPARKS.map((s) => (
                      <option key={s} value={s}>
                        {t(CARD_SPARK_LABELS[s])}
                      </option>
                    ))}
                  </Select>
                </Field>
              </div>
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
