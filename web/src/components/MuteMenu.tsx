import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { BellOff } from "lucide-react";
import { api } from "../lib/api";
import { useI18n } from "../lib/i18n";
import { errorText, useToast } from "./ui";

/** How long a node can be muted for: label and seconds (`null` until lifted). */
export const MUTE_DURATIONS: [string, number | null][] = [
  ["1 hour", 3600],
  ["8 hours", 8 * 3600],
  ["24 hours", 86400],
  ["7 days", 7 * 86400],
  ["Until I unmute", null],
];

/** Everything that shows mutes or what they change. */
export function useMuteRefresh() {
  const qc = useQueryClient();
  return () => {
    for (const key of ["dashboard", "mutes", "alert-events"]) qc.invalidateQueries({ queryKey: [key] });
  };
}

/**
 * "Mute" with a choice of how long, for one node. `kinds` are the rule kinds to mute;
 * none means everything but the SSH alerts.
 */
export function MuteMenu({ nodeId, kinds = [], className }: { nodeId: number; kinds?: string[]; className?: string }) {
  const { t } = useI18n();
  const toast = useToast();
  const refresh = useMuteRefresh();
  const [busy, setBusy] = useState(false);
  const mute = async (i: number) => {
    setBusy(true);
    try {
      await api.put(`/api/admin/mutes/${nodeId}`, { duration_s: MUTE_DURATIONS[i][1], kinds });
      toast(t("Muted"));
      refresh();
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  return (
    <span
      className={
        "relative inline-flex h-7 shrink-0 items-center gap-1.5 rounded-md border border-line bg-panel px-2 text-xs font-medium transition-colors hover:bg-panel-2 " +
        (className ?? "")
      }
    >
      <BellOff className="size-3.5 text-muted" />
      {t("Mute")}
      {/* The native menu: works with touch, keyboard and screen readers as is. */}
      <select
        aria-label={t("Mute")}
        disabled={busy}
        value=""
        onChange={(e) => e.target.value !== "" && mute(Number(e.target.value))}
        className="absolute inset-0 cursor-pointer opacity-0"
      >
        <option value="" disabled>
          {t("Mute for…")}
        </option>
        {MUTE_DURATIONS.map(([label], i) => (
          <option key={label} value={i}>
            {t(label)}
          </option>
        ))}
      </select>
    </span>
  );
}
