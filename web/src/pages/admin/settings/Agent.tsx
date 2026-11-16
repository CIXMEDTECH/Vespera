import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { RefreshCw } from "lucide-react";
import { api, type AgentReleaseInfo, type Settings } from "../../../lib/api";
import { ago } from "../../../lib/format";
import { useI18n } from "../../../lib/i18n";
import { Badge, Button, Field, Input, Select, Switch, errorText, useToast } from "../../../components/ui";
import { Section, SettingsForm, type Setter } from "./SettingsForm";

export default function AgentSettings() {
  const { t } = useI18n();
  return (
    <SettingsForm title={t("Agent")} sub={t("Install commands, downloads and automatic updates.")}>
      {(d, set) => (
        <>
          <Section title={t("Installation")}>
            <Field
              label={t("Download mirror prefix")}
              hint={t("e.g. https://ghfast.top/ — speeds up GitHub downloads in mainland China.")}
              className="sm:col-span-2"
            >
              <Input value={d.install_mirror} placeholder="https://ghfast.top/" onChange={(e) => set("install_mirror", e.target.value)} />
            </Field>
            <Field
              label={t("Plugin market address")}
              hint={t("The catalog the plugin market reads. Leave empty for the official one; the download mirror above also applies to it.")}
              className="sm:col-span-2"
            >
              <Input
                value={d.plugin_market_url}
                placeholder="https://raw.githubusercontent.com/CIXMEDTECH/Vespera-Plugin-Market/main/v1.json"
                onChange={(e) => set("plugin_market_url", e.target.value)}
              />
            </Field>
          </Section>
          <AgentUpdates d={d} set={set} />
        </>
      )}
    </SettingsForm>
  );
}

function AgentUpdates({ d, set }: { d: Settings; set: Setter }) {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const release = useQuery({ queryKey: ["agent-release"], queryFn: () => api.get<AgentReleaseInfo>("/api/admin/agent-release") });
  const [checking, setChecking] = useState(false);
  const check = async () => {
    setChecking(true);
    try {
      qc.setQueryData(["agent-release"], await api.post<AgentReleaseInfo>("/api/admin/agent-release/check"));
      qc.invalidateQueries({ queryKey: ["admin-nodes"] });
    } catch (e) {
      toast(errorText(e), "bad");
      release.refetch();
    } finally {
      setChecking(false);
    }
  };
  const r = release.data;
  return (
    <Section
      title={t("Agent updates")}
      sub={t("The panel checks GitHub hourly and can push new releases to agents.")}
      right={
        <Button size="sm" loading={checking} onClick={check}>
          <RefreshCw className="size-3.5" />
          {t("Check now")}
        </Button>
      }
    >
      <Field label={t("Release channel")}>
        <Select value={d.agent_channel} onChange={(e) => set("agent_channel", e.target.value as Settings["agent_channel"])}>
          <option value="beta">{t("Beta (includes pre-releases)")}</option>
          <option value="stable">{t("Stable only")}</option>
        </Select>
      </Field>
      <div className="flex items-end pb-2">
        <Switch checked={d.agent_auto_update} onChange={(v) => set("agent_auto_update", v)} label={t("Update agents automatically")} />
      </div>
      <div className="rounded-lg border border-line bg-panel-2 px-3 py-2.5 text-xs sm:col-span-2">
        {r?.latest ? (
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-muted">{t("Latest release")}</span>
            <span className="font-mono font-medium">{r.latest.tag}</span>
            {r.latest.prerelease && <Badge tone="warn">pre-release</Badge>}
            {r.outdated > 0 && <Badge tone="accent">{t("{n} nodes outdated", { n: r.outdated })}</Badge>}
            <span className="ml-auto text-faint">
              {t("Checked")} {ago(r.checked_at)}
            </span>
          </div>
        ) : (
          <span className="text-faint">{r?.checked_at ? t("No release found yet") : t("Not checked yet")}</span>
        )}
        {r?.error && <p className="mt-1.5 break-all text-bad">{r.error}</p>}
      </div>
    </Section>
  );
}
