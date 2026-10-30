import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Archive } from "lucide-react";
import { api } from "../../../lib/api";
import { useI18n } from "../../../lib/i18n";
import { Button, Card, CardHeader, errorText, useToast } from "../../../components/ui";
import { StorageOverview } from "../StorageForms";
import { BucketRetentionCard, MetricRetentionCard, OtherRetentionCard } from "../Retention";
import { SettingsForm } from "./SettingsForm";

export default function DatabaseSettings() {
  const { t } = useI18n();
  return (
    <SettingsForm title={t("Database")} sub={t("Where CPU, memory, traffic, latency and SSH history are stored.")}>
      {(d, set) => (
        <>
          <Maintenance />
          <StorageOverview />
          <h2 className="pt-2 text-xs font-medium tracking-wide text-muted uppercase">{t("Advanced")}</h2>
          <BucketRetentionCard value={d.retention} onChange={(r) => set("retention", r)} />
          <MetricRetentionCard value={d.retention} onChange={(r) => set("retention", r)} />
          <OtherRetentionCard value={d.retention} onChange={(r) => set("retention", r)} />
        </>
      )}
    </SettingsForm>
  );
}

function Maintenance() {
  const { t } = useI18n();
  const toast = useToast();
  const qc = useQueryClient();
  const [busy, setBusy] = useState(false);
  const vacuum = async () => {
    setBusy(true);
    try {
      await api.post("/api/admin/system/vacuum");
      toast(t("Done"));
      qc.invalidateQueries({ queryKey: ["storage-stats"] });
      qc.invalidateQueries({ queryKey: ["system"] });
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card>
      <CardHeader
        title={t("Maintenance")}
        sub={t("Reclaims the space left by deleted rows. Writes pause for a moment while it runs.")}
        right={
          <Button size="sm" loading={busy} onClick={vacuum}>
            <Archive className="size-3.5" />
            {t("Compact database")}
          </Button>
        }
      />
    </Card>
  );
}
