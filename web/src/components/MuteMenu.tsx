import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { BellOff } from "lucide-react";
import { api } from "../lib/api";
import { useI18n } from "../lib/i18n";
import { cx, errorText, useToast } from "./ui";

/** How long a node can be muted for: label and seconds (`null` until lifted). */
const DURATIONS: [string, number | null][] = [
  ["1 hour", 3600],
  ["8 hours", 8 * 3600],
  ["24 hours", 86400],
  ["7 days", 7 * 86400],
  ["Until I unmute", null],
];

/** A small bell button that mutes one node's notifications for a chosen time. */
export function MuteButton({ nodeId, name, className }: { nodeId: number; name: string; className?: string }) {
  const { t } = useI18n();
  const toast = useToast();
  const qc = useQueryClient();
  const [busy, setBusy] = useState(false);
  const mute = async (i: number) => {
    setBusy(true);
    try {
      await api.put(`/api/admin/mutes/${nodeId}`, { duration_s: DURATIONS[i][1] });
      toast(t("Muted {name}", { name }));
      qc.invalidateQueries({ queryKey: ["dashboard"] });
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  const title = t("Mute notifications about {name} (SSH logins still come through)", { name });
  return (
    <span
      title={title}
      className={cx(
        "relative inline-flex size-6 shrink-0 items-center justify-center rounded-md text-faint transition-colors hover:bg-panel-2 hover:text-fg",
        busy && "opacity-50",
        className,
      )}
    >
      <BellOff className="size-3.5" />
      {/* The native menu: works with touch, keyboard and screen readers as is. */}
      <select aria-label={title} disabled={busy} value="" onChange={(e) => e.target.value !== "" && mute(Number(e.target.value))} className="absolute inset-0 cursor-pointer opacity-0">
        <option value="" disabled>
          {t("Mute for…")}
        </option>
        {DURATIONS.map(([label], i) => (
          <option key={label} value={i}>
            {t(label)}
          </option>
        ))}
      </select>
    </span>
  );
}
