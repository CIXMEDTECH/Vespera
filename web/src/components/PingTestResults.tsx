import { Loader2, Radar, X } from "lucide-react";
import type { PingTestRow } from "../lib/api";
import { useCanPingTest } from "../lib/hooks";
import { useI18n } from "../lib/i18n";
import type { PingTest } from "../lib/pingTest";
import { Button, cx } from "./ui";

/** Measures a node's latency tasks right now, for those allowed to. */
export function PingTestButton({ uuid, test }: { uuid: string; test: PingTest }) {
  const { t } = useI18n();
  if (!useCanPingTest()) return null;
  return (
    <Button size="sm" loading={test.testing} onClick={() => test.run(`/api/public/nodes/${uuid}/ping-test`)}>
      <Radar className="size-3.5" />
      {t("Test now")}
    </Button>
  );
}

/** Results of a test started with {@link PingTestButton}, until closed. */
export function PingTestPanel({ test, className }: { test: PingTest; className?: string }) {
  const { t } = useI18n();
  if (!test.shown) return null;
  return (
    <div className={cx("rounded-lg border border-line bg-panel-2/40 px-3 py-2", className)}>
      <div className="mb-1.5 flex items-center justify-between gap-2 text-xs">
        <span className="text-muted">{t("Latency now")}</span>
        <button type="button" onClick={test.clear} aria-label={t("Close")} className="-m-1 rounded p-1 text-faint transition-colors hover:text-fg">
          <X className="size-3.5" />
        </button>
      </div>
      <PingTestResults test={test} empty={t("No latency tasks on this node")} className="sm:grid-cols-2" />
    </div>
  );
}

/** Lines of a latency test, filling in as results arrive. */
export function PingTestResults({ test, empty, className }: { test: PingTest; empty: string; className?: string }) {
  const { t } = useI18n();
  const label: Record<Exclude<PingTestRow["status"], "ok" | "pending">, string> = {
    failed: t("Failed"),
    offline: t("Offline"),
    timeout: t("No answer"),
    unsupported: t("Upgrade the agent to test"),
  };
  if (test.error) return <p className={cx("text-xs text-bad", className)}>{t(test.error)}</p>;
  if (!test.rows) return null;
  if (!test.rows.length) return <p className={cx("text-xs text-faint", className)}>{empty}</p>;
  return (
    <div className={cx("grid gap-x-6 gap-y-1 overflow-y-auto", className)}>
      {test.rows.map((r) => (
        <div key={r.id} className="flex min-w-0 items-center justify-between gap-3 text-xs">
          <span className="truncate text-muted">{r.name}</span>
          {r.status === "pending" ? (
            <Loader2 className="size-3.5 shrink-0 animate-spin text-faint" aria-label={t("Testing…")} />
          ) : r.status === "ok" ? (
            <span className="num shrink-0 font-medium text-ok">{r.rtt_ms!.toFixed(1)} ms</span>
          ) : (
            <span className={r.status === "failed" || r.status === "timeout" ? "shrink-0 text-bad" : "shrink-0 text-faint"}>{label[r.status]}</span>
          )}
        </div>
      ))}
    </div>
  );
}
