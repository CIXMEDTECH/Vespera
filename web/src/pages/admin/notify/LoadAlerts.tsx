import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Gauge, Pencil, Plus, Trash2 } from "lucide-react";
import type { Rule } from "../../../lib/api";
import { duration } from "../../../lib/format";
import { useI18n } from "../../../lib/i18n";
import { Badge, Button, Card, Empty, IconButton, Spinner, Switch } from "../../../components/ui";
import { selectionSummary } from "../../../components/NodeSelector";
import { PageHeader } from "../AdminLayout";
import { RuleEditor, metricLabel, useNotifyData, useRuleActions } from "./shared";

/** Load alerts: a metric above a threshold for most of a time window. */
export default function LoadAlerts() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const { channels, rules, nodes } = useNotifyData();
  const { toggle, remove } = useRuleActions();
  const [edit, setEdit] = useState<Rule | "new" | null>(null);
  const list = (rules.data ?? []).filter((r) => r.kind === "load");
  const num = (r: Rule, k: string, d: number) => (typeof r.params[k] === "number" ? (r.params[k] as number) : d);

  return (
    <>
      <PageHeader
        title={t("Load alerts")}
        sub={t("Notify when CPU, memory, disk or bandwidth stays above a threshold for a while.")}
        right={
          <Button variant="primary" onClick={() => setEdit("new")}>
            <Plus className="size-4" />
            {t("Add load alert")}
          </Button>
        }
      />
      <Card className="overflow-x-auto">
        {rules.isLoading ? (
          <div className="flex justify-center py-14">
            <Spinner />
          </div>
        ) : !list.length ? (
          <Empty icon={<Gauge className="size-6" />} title={t("No load alerts yet")}>
            {t("For example: CPU above 90% for 80% of the last 10 minutes.")}
          </Empty>
        ) : (
          <table className="w-full min-w-[720px] text-sm">
            <thead>
              <tr className="border-b border-line text-left text-xs text-muted">
                <th className="w-12 px-4 py-2.5 font-medium" />
                <th className="px-3 py-2.5 font-medium">{t("Name")}</th>
                <th className="px-3 py-2.5 font-medium">{t("Condition")}</th>
                <th className="px-3 py-2.5 font-medium">{t("Nodes")}</th>
                <th className="px-3 py-2.5 font-medium">{t("Channels")}</th>
                <th className="px-4 py-2.5 text-right font-medium">{t("Actions")}</th>
              </tr>
            </thead>
            <tbody>
              {list.map((r) => {
                const metric = (r.params.metric as string) ?? "cpu";
                const names = (channels.data ?? []).filter((c) => r.channel_ids.includes(c.id)).map((c) => c.name);
                return (
                  <tr key={r.id} className="border-b border-line last:border-0">
                    <td className="px-4 py-2.5">
                      <Switch checked={r.enabled} onChange={() => toggle(r)} />
                    </td>
                    <td className="px-3 font-medium">{r.name}</td>
                    <td className="px-3 text-xs">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <Badge tone="accent">{metricLabel(t, metric)}</Badge>
                        <span className="num">&gt; {num(r, "threshold", 90)}</span>
                        <span className="text-muted">
                          {t("{ratio}% of {duration}", {
                            ratio: Math.round(num(r, "ratio", 0.8) * 100),
                            duration: duration(num(r, "duration_s", 300)),
                          })}
                        </span>
                      </div>
                    </td>
                    <td className="px-3 text-xs text-muted">{selectionSummary(t, r)}</td>
                    <td className="px-3 text-xs text-muted">{names.length ? names.join(", ") : t("All enabled channels")}</td>
                    <td className="px-4">
                      <div className="flex justify-end gap-0.5">
                        <IconButton onClick={() => setEdit(r)}>
                          <Pencil className="size-4" />
                        </IconButton>
                        <IconButton onClick={() => remove(r)} className="hover:text-bad">
                          <Trash2 className="size-4" />
                        </IconButton>
                      </div>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
      </Card>
      {edit && (
        <RuleEditor
          rule={edit === "new" ? null : edit}
          kinds={["load"]}
          nodes={nodes.data ?? []}
          channels={channels.data ?? []}
          onClose={() => setEdit(null)}
          onSaved={() => {
            setEdit(null);
            qc.invalidateQueries({ queryKey: ["rules"] });
          }}
        />
      )}
    </>
  );
}
