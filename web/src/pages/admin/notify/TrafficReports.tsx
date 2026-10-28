import { useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { BarChart3, Pencil, Plus, Send, Trash2 } from "lucide-react";
import { api, type Rule } from "../../../lib/api";
import { useI18n } from "../../../lib/i18n";
import { Badge, Button, Card, Empty, IconButton, Modal, Spinner, Switch, Tabs, errorText, useToast } from "../../../components/ui";
import { PageHeader } from "../AdminLayout";
import { RuleEditor, RuleTargets, useNotifyData, useRuleActions, weekdayName } from "./shared";

type ReportKind = "daily" | "weekly" | "monthly";

/** Scheduled traffic reports, which can also be previewed and sent by hand. */
export default function TrafficReports() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const { channels, rules, nodes } = useNotifyData();
  const { toggle, remove } = useRuleActions();
  const [edit, setEdit] = useState<Rule | "new" | null>(null);
  const [sending, setSending] = useState<Rule | null>(null);
  const list = (rules.data ?? []).filter((r) => r.kind === "traffic_report");

  const schedule = (r: Rule) => {
    const on = (k: string, d: boolean) => (typeof r.params[k] === "boolean" ? (r.params[k] as boolean) : d);
    const hour = String((r.params.hour as number) ?? 9).padStart(2, "0");
    const parts: string[] = [];
    if (on("daily", true)) parts.push(t("Daily"));
    if (on("weekly", false)) parts.push(`${t("Weekly")} (${weekdayName(t, (r.params.weekday as number) ?? 1)})`);
    if (on("monthly", true)) parts.push(t("Monthly report"));
    return parts.length ? `${parts.join(" / ")} · ${hour}:00` : t("Not scheduled");
  };

  return (
    <>
      <PageHeader
        title={t("Traffic reports")}
        sub={t("Daily, weekly and monthly traffic summaries. Send one now to check how it looks.")}
        right={
          <Button variant="primary" onClick={() => setEdit("new")}>
            <Plus className="size-4" />
            {t("Add report")}
          </Button>
        }
      />
      <Card>
        {rules.isLoading ? (
          <div className="flex justify-center py-14">
            <Spinner />
          </div>
        ) : !list.length ? (
          <Empty icon={<BarChart3 className="size-6" />} title={t("No traffic reports yet")} />
        ) : (
          <div className="divide-y divide-line">
            {list.map((r) => (
              <div key={r.id} className="flex flex-wrap items-center gap-3 px-5 py-3">
                <Switch checked={r.enabled} onChange={() => toggle(r)} />
                <div className="min-w-0 flex-1">
                  <div className="text-sm font-medium">{r.name}</div>
                  <div className="mt-0.5 flex flex-wrap gap-1.5 text-xs text-faint">
                    <Badge tone="accent">{schedule(r)}</Badge>
                    <RuleTargets rule={r} channels={channels.data ?? []} />
                  </div>
                </div>
                <Button size="sm" variant="ghost" onClick={() => setSending(r)}>
                  <Send className="size-3.5" />
                  {t("Send now")}
                </Button>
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
          kinds={["traffic_report"]}
          nodes={nodes.data ?? []}
          channels={channels.data ?? []}
          onClose={() => setEdit(null)}
          onSaved={() => {
            setEdit(null);
            qc.invalidateQueries({ queryKey: ["rules"] });
          }}
        />
      )}
      {sending && <SendReport rule={sending} onClose={() => setSending(null)} />}
    </>
  );
}

function SendReport({ rule, onClose }: { rule: Rule; onClose: () => void }) {
  const { t } = useI18n();
  const toast = useToast();
  const [kind, setKind] = useState<ReportKind>("daily");
  const [preview, setPreview] = useState<{ title: string; body: string } | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let stale = false;
    setPreview(null);
    setError("");
    api
      .post<{ title: string; body: string }>(`/api/admin/rules/${rule.id}/report`, { kind, preview: true })
      .then((p) => !stale && setPreview(p))
      .catch((e) => !stale && setError(errorText(e)));
    return () => {
      stale = true;
    };
  }, [rule.id, kind]);

  const send = async () => {
    setBusy(true);
    try {
      await api.post(`/api/admin/rules/${rule.id}/report`, { kind });
      toast(t("Report sent"));
      onClose();
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      open
      onClose={onClose}
      title={`${t("Send now")} · ${rule.name}`}
      footer={
        <>
          <Button onClick={onClose}>{t("Cancel")}</Button>
          <Button variant="primary" loading={busy} disabled={!preview} onClick={send}>
            <Send className="size-3.5" />
            {t("Send")}
          </Button>
        </>
      }
    >
      <Tabs
        value={kind}
        onChange={setKind}
        items={[
          { value: "daily", label: t("Yesterday") },
          { value: "weekly", label: t("Last 7 days") },
          { value: "monthly", label: t("Last month") },
        ]}
      />
      <div className="mt-3 min-h-40 rounded-lg border border-line bg-panel-2 p-3.5">
        {error ? (
          <p className="text-sm text-bad">{error}</p>
        ) : !preview ? (
          <div className="flex justify-center py-10">
            <Spinner />
          </div>
        ) : (
          <>
            <p className="text-sm font-medium">{preview.title}</p>
            <pre className="mt-2 font-sans text-xs leading-relaxed whitespace-pre-wrap text-muted">{preview.body}</pre>
          </>
        )}
      </div>
    </Modal>
  );
}
