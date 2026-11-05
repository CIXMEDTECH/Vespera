import { Loader2 } from "lucide-react";
import type { PingTestRow } from "../lib/api";
import { useI18n } from "../lib/i18n";
import type { PingTest } from "../lib/pingTest";
import { cx } from "./ui";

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
