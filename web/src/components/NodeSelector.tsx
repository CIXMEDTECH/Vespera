import { useMemo, useState } from "react";
import { Check, Search } from "lucide-react";
import type { AdminNode } from "../lib/api";
import { useI18n } from "../lib/i18n";
import { nodeStatus, useLive } from "../lib/live";
import { RegionFlag } from "./RegionFlag";
import { StatusDot, Switch, cx } from "./ui";

export interface NodeSelection {
  /** Every node, new ones included, except `node_ids`. */
  all_nodes: boolean;
  /** Excluded nodes with `all_nodes`, otherwise the selected ones. */
  node_ids: number[];
}

/** "All nodes", "All but 2 nodes" or "3 nodes". */
export function selectionSummary(t: (k: string, v?: Record<string, string | number>) => string, s: NodeSelection): string {
  if (!s.all_nodes) return t("{n} nodes", { n: s.node_ids.length });
  return s.node_ids.length ? t("All but {n} nodes", { n: s.node_ids.length }) : t("All nodes");
}

/**
 * Pick the nodes a rule or ping task applies to: search, group filter, select all /
 * none / invert, and whether nodes added later are included automatically.
 */
export function NodeSelector({
  nodes,
  value,
  onChange,
  fixedList,
}: {
  nodes: AdminNode[];
  value: NodeSelection;
  onChange: (v: NodeSelection) => void;
  /** Exactly the picked nodes: no option to include new ones. */
  fixedList?: boolean;
}) {
  const { t } = useI18n();
  const lv = useLive();
  const [q, setQ] = useState("");
  const [group, setGroup] = useState<string | null>(null);

  const groups = useMemo(() => [...new Set(nodes.map((n) => n.group_name).filter(Boolean))].sort(), [nodes]);
  const listed = new Set(value.node_ids);
  const checked = new Set(nodes.filter((n) => listed.has(n.id) !== value.all_nodes).map((n) => n.id));
  const needle = q.trim().toLowerCase();
  const shown = nodes.filter(
    (n) =>
      (group === null || n.group_name === group) &&
      (!needle || n.name.toLowerCase().includes(needle) || n.tags.some((tag) => tag.toLowerCase().includes(needle))),
  );

  const emit = (next: Set<number>, all = value.all_nodes) =>
    onChange({
      all_nodes: all,
      node_ids: all ? nodes.filter((n) => !next.has(n.id)).map((n) => n.id) : nodes.filter((n) => next.has(n.id)).map((n) => n.id),
    });
  const toggle = (id: number) => {
    const next = new Set(checked);
    if (!next.delete(id)) next.add(id);
    emit(next);
  };
  const apply = (f: (on: boolean) => boolean) => {
    const next = new Set(checked);
    for (const n of shown) {
      if (f(next.has(n.id))) next.add(n.id);
      else next.delete(n.id);
    }
    emit(next);
  };

  const action = "h-7 rounded-md px-2 text-xs text-muted transition-colors hover:bg-panel-2 hover:text-fg";
  return (
    <div className="rounded-lg border border-line bg-panel-2/40">
      <div className="flex flex-wrap items-center gap-2 border-b border-line px-3 py-2">
        {!fixedList && (
          <Switch
            checked={value.all_nodes}
            onChange={(v) => emit(checked, v)}
            label={<span className="text-xs">{t("Include new nodes automatically")}</span>}
          />
        )}
        <span className="ml-auto text-xs text-faint">{t("{n} / {total} selected", { n: checked.size, total: nodes.length })}</span>
      </div>
      <div className="flex flex-wrap items-center gap-1.5 px-3 pt-2.5">
        <label className="relative min-w-40 flex-1">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
          <input
            value={q}
            onChange={(e) => setQ(e.target.value)}
            placeholder={t("Search nodes")}
            className="h-7 w-full rounded-md border border-line bg-panel pr-2 pl-8 text-xs outline-none focus:border-accent"
          />
        </label>
        <button type="button" className={action} onClick={() => apply(() => true)}>
          {t("Select all")}
        </button>
        <button type="button" className={action} onClick={() => apply(() => false)}>
          {t("Select none")}
        </button>
        <button type="button" className={action} onClick={() => apply((on) => !on)}>
          {t("Invert")}
        </button>
      </div>
      {groups.length > 0 && (
        <div className="flex flex-wrap gap-1 px-3 pt-2">
          {[null, ...groups].map((g) => (
            <button
              type="button"
              key={g ?? ""}
              onClick={() => setGroup(g)}
              className={cx(
                "h-6 rounded-full border px-2.5 text-[11px] transition-colors",
                group === g ? "border-accent bg-accent/10 text-accent" : "border-line text-muted hover:text-fg",
              )}
            >
              {g ?? t("All groups")}
            </button>
          ))}
        </div>
      )}
      <div className="grid max-h-56 gap-1 overflow-y-auto p-2 sm:grid-cols-2">
        {shown.map((n) => {
          const on = checked.has(n.id);
          return (
            <button
              type="button"
              key={n.id}
              onClick={() => toggle(n.id)}
              className={cx(
                "flex h-8 min-w-0 items-center gap-2 rounded-md px-2 text-left text-xs transition-colors",
                on ? "bg-accent/10 text-fg" : "text-muted hover:bg-panel-2 hover:text-fg",
              )}
            >
              <span
                className={cx(
                  "flex size-3.5 shrink-0 items-center justify-center rounded border",
                  on ? "border-accent bg-accent text-accent-fg" : "border-line bg-panel",
                )}
              >
                {on && <Check className="size-2.5" strokeWidth={3} />}
              </span>
              <StatusDot state={nodeStatus(lv, n.uuid)} />
              <RegionFlag code={n.region} />
              <span className="truncate">{n.name}</span>
              {n.group_name && <span className="ml-auto shrink-0 text-[10px] text-faint">{n.group_name}</span>}
            </button>
          );
        })}
        {!shown.length && <p className="col-span-full py-4 text-center text-xs text-faint">{t("No matching nodes")}</p>}
      </div>
    </div>
  );
}
