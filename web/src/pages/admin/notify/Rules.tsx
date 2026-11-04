import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { BellRing, Pencil, Plus, Trash2 } from "lucide-react";
import { api, type PingTask, type Rule } from "../../../lib/api";
import { duration } from "../../../lib/format";
import { useI18n } from "../../../lib/i18n";
import { Badge, Button, Card, Empty, IconButton, Spinner, Switch } from "../../../components/ui";
import { PageHeader } from "../AdminLayout";
import { RULE_LABEL, RuleEditor, RuleTargets, metricLabel, useNotifyData, useRuleActions } from "./shared";

/** Kinds managed on this page; traffic reports have their own. */
const KINDS: Rule["kind"][] = ["offline", "load", "ping", "expiry", "traffic", "ssh_login", "ssh_bruteforce", "admin_login"];

export default function Rules() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const { channels, rules, nodes } = useNotifyData();
  const { toggle, remove } = useRuleActions();
  const [edit, setEdit] = useState<Rule | "new" | null>(null);
  const list = (rules.data ?? []).filter((r) => KINDS.includes(r.kind));

  return (
    <>
      <PageHeader
        title={t("Event rules")}
        sub={t("Offline, high load, latency, expiry, traffic quota and login events. Rules without a channel use all enabled channels.")}
        right={
          <Button variant="primary" onClick={() => setEdit("new")}>
            <Plus className="size-4" />
            {t("Add rule")}
          </Button>
        }
      />
      <Card>
        {rules.isLoading ? (
          <div className="flex justify-center py-14">
            <Spinner />
          </div>
        ) : !list.length ? (
          <Empty icon={<BellRing className="size-6" />} title={t("No rules yet")} />
        ) : (
          <div className="divide-y divide-line">
            {list.map((r) => (
              <div key={r.id} className="flex items-center gap-3 px-5 py-3">
                <Switch checked={r.enabled} onChange={() => toggle(r)} />
                <div className="min-w-0 flex-1">
                  <div className="text-sm font-medium">{r.name}</div>
                  <div className="mt-0.5 flex flex-wrap gap-1.5 text-xs text-faint">
                    <Badge tone="accent">{t(RULE_LABEL[r.kind])}</Badge>
                    {r.kind === "load" && <LoadCondition rule={r} />}
                    {r.kind === "ping" && <PingCondition rule={r} />}
                    <RuleTargets rule={r} channels={channels.data ?? []} />
                  </div>
                </div>
                <IconButton onClick={() => setEdit(r)}>
                  <Pencil className="size-4" />
                </IconButton>
                <IconButton onClick={() => remove(r)} className="hover:text-bad">
                  <Trash2 className="size-4" />
                </IconButton>
              </div>
            ))}
          </div>
        )}
      </Card>
      {edit && (
        <RuleEditor
          rule={edit === "new" ? null : edit}
          kinds={KINDS}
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

/** "CPU % > 90 · 80% of 10m" for a load rule. */
function LoadCondition({ rule }: { rule: Rule }) {
  const { t } = useI18n();
  const num = (k: string, d: number) => (typeof rule.params[k] === "number" ? (rule.params[k] as number) : d);
  return (
    <span className="num">
      {metricLabel(t, (rule.params.metric as string) ?? "cpu")} &gt; {num("threshold", 90)} ·{" "}
      {t("{ratio}% of {duration}", { ratio: Math.round(num("ratio", 0.8) * 100), duration: duration(num("duration_s", 300)) })}
    </span>
  );
}

/** "Google · Latency > 200 ms · 5m" for a latency rule. */
function PingCondition({ rule }: { rule: Rule }) {
  const { t } = useI18n();
  const tasks = useQuery({ queryKey: ["ping-tasks"], queryFn: () => api.get<PingTask[]>("/api/admin/ping-tasks") });
  const task = tasks.data?.find((x) => x.id === rule.params.task_id);
  const loss = rule.params.metric === "loss";
  if (tasks.data && !task) return <span className="text-bad">{t("Deleted task")}</span>;
  return (
    <span className="num">
      {task?.name} · {t(loss ? "Packet loss" : "Latency")} &gt; {String(rule.params.threshold ?? (loss ? 20 : 200))}
      {loss ? "%" : " ms"} · {duration(Number(rule.params.duration_s ?? 300))}
    </span>
  );
}
