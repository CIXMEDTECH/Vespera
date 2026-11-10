import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Plus, Trash2 } from "lucide-react";
import { api, localText, type AdminNode, type Channel, type ThemeConfigItem } from "../lib/api";
import { useI18n } from "../lib/i18n";
import { NodeSelector, type NodeSelection } from "./NodeSelector";
import { Button, Card, Field, IconButton, Input, Select, Switch, Tabs, Textarea } from "./ui";

type Values = Record<string, unknown>;

interface Group {
  title: string;
  items: ThemeConfigItem[];
}

/** Split the items at `title` entries; items before the first title form an untitled group. */
function groups(items: ThemeConfigItem[], lang: string): Group[] {
  const out: Group[] = [];
  for (const item of items) {
    if (item.type === "title") out.push({ title: localText(item.name, lang), items: [] });
    else if (item.key) {
      if (!out.length) out.push({ title: "", items: [] });
      out[out.length - 1].items.push(item);
    }
  }
  return out.filter((g) => g.items.length);
}

/** Whether a manifest declares anything to set. */
export function hasSettings(items: ThemeConfigItem[]): boolean {
  return items.some((i) => i.type !== "title" && i.key);
}

/** The options a theme or plugin declares, as a form: one card, with tabs when the manifest groups them. */
export function ConfigForm({ items, values, onChange }: { items: ThemeConfigItem[]; values: Values; onChange: (v: Values) => void }) {
  const { t, lang } = useI18n();
  const [tab, setTab] = useState("0");
  const gs = groups(items, lang);
  const current = gs[Number(tab)] ?? gs[0];
  if (!current) return null;
  return (
    <>
      {gs.length > 1 && (
        <Tabs
          className="mb-4"
          value={String(gs.indexOf(current))}
          onChange={setTab}
          items={gs.map((g, i) => ({ value: String(i), label: g.title || t("General") }))}
        />
      )}
      <Card>
        <div className="grid gap-4 p-5 sm:grid-cols-2">
          {current.items.map((item) => (
            <ConfigField key={item.key} item={item} value={values[item.key]} onChange={(v) => onChange({ ...values, [item.key]: v })} />
          ))}
        </div>
      </Card>
    </>
  );
}

function ConfigField({ item, value, onChange }: { item: ThemeConfigItem; value: unknown; onChange: (v: unknown) => void }) {
  const { lang } = useI18n();
  const label = localText(item.name, lang) || item.key;
  const hint = localText(item.help, lang) || undefined;
  switch (item.type) {
    case "switch":
      return (
        <div className="sm:col-span-2">
          <Switch checked={Boolean(value)} onChange={onChange} label={label} />
          {hint && <p className="mt-1 text-xs text-faint">{hint}</p>}
        </div>
      );
    case "number":
      return (
        <Field label={label} hint={hint}>
          <Input type="number" value={Number(value ?? 0)} onChange={(e) => onChange(Number(e.target.value))} />
        </Field>
      );
    case "textarea":
      return (
        <Field label={label} hint={hint} className="sm:col-span-2">
          <Textarea rows={4} value={String(value ?? "")} onChange={(e) => onChange(e.target.value)} />
        </Field>
      );
    case "color":
      return (
        <Field label={label} hint={hint}>
          <div className="flex gap-2">
            <input
              type="color"
              value={String(value || "#000000")}
              onChange={(e) => onChange(e.target.value)}
              className="h-9 w-12 shrink-0 cursor-pointer rounded-md border border-line bg-panel p-1"
            />
            <Input value={String(value ?? "")} onChange={(e) => onChange(e.target.value)} className="font-mono" />
          </div>
        </Field>
      );
    case "select":
      return (
        <Field label={label} hint={hint}>
          <Select value={String(value ?? "")} onChange={(e) => onChange(e.target.value)}>
            {item.options.map((o) => {
              const opt = typeof o === "string" ? { value: o, label: o } : o;
              return (
                <option key={opt.value} value={opt.value}>
                  {opt.label ?? opt.value}
                </option>
              );
            })}
          </Select>
        </Field>
      );
    case "channels":
      return <ChannelsField label={label} hint={hint} value={Array.isArray(value) ? (value as number[]) : []} onChange={onChange} />;
    case "nodes":
      return <NodesField label={label} hint={hint} value={value as NodeSelection | undefined} onChange={onChange} />;
    case "list":
      return <ListField item={item} label={label} hint={hint} value={Array.isArray(value) ? (value as Values[]) : []} onChange={onChange} />;
    default:
      return (
        <Field label={label} hint={hint}>
          <Input value={String(value ?? "")} onChange={(e) => onChange(e.target.value)} />
        </Field>
      );
  }
}

function Block({ label, hint, children }: { label: string; hint?: string; children: React.ReactNode }) {
  return (
    <div className="space-y-1.5 sm:col-span-2">
      <div className="text-xs font-medium text-muted">{label}</div>
      {children}
      {hint && <p className="text-xs text-faint">{hint}</p>}
    </div>
  );
}

/** Notification channels by id; none picked means all of them. */
function ChannelsField({ label, hint, value, onChange }: { label: string; hint?: string; value: number[]; onChange: (v: number[]) => void }) {
  const { t } = useI18n();
  const channels = useQuery({ queryKey: ["channels"], queryFn: () => api.get<Channel[]>("/api/admin/channels") });
  const toggle = (id: number) => onChange(value.includes(id) ? value.filter((x) => x !== id) : [...value, id]);
  return (
    <Block label={label} hint={hint}>
      {!channels.data?.length ? (
        <p className="text-sm text-faint">{t("No notification channels yet. Add one under Notifications.")}</p>
      ) : (
        <div className="flex flex-wrap gap-x-5 gap-y-2">
          {channels.data.map((c) => (
            <label key={c.id} className="flex cursor-pointer items-center gap-2 text-sm">
              <input type="checkbox" checked={value.includes(c.id)} onChange={() => toggle(c.id)} className="accent-(--accent)" />
              {c.name}
              {!c.enabled && <span className="text-xs text-faint">({t("Off")})</span>}
            </label>
          ))}
        </div>
      )}
      {value.length === 0 && !!channels.data?.length && <p className="text-xs text-faint">{t("None picked: every enabled channel.")}</p>}
    </Block>
  );
}

function NodesField({ label, hint, value, onChange }: { label: string; hint?: string; value: NodeSelection | undefined; onChange: (v: NodeSelection) => void }) {
  const nodes = useQuery({ queryKey: ["admin-nodes"], queryFn: () => api.get<AdminNode[]>("/api/admin/nodes") });
  const v: NodeSelection = { all_nodes: value?.all_nodes ?? true, node_ids: value?.node_ids ?? [] };
  return (
    <Block label={label} hint={hint}>
      <NodeSelector nodes={nodes.data ?? []} value={v} onChange={onChange} />
    </Block>
  );
}

/** What a new entry of a list starts with. */
function blank(fields: ThemeConfigItem[]): Values {
  const v: Values = { id: Math.random().toString(36).slice(2, 10) };
  for (const f of fields) {
    if (f.type === "title" || !f.key) continue;
    v[f.key] = f.default ?? (f.type === "channels" ? [] : f.type === "nodes" ? { all_nodes: true, node_ids: [] } : f.type === "switch" ? false : f.type === "number" ? 0 : "");
  }
  return v;
}

/** A list of entries, each with the same fields; every entry keeps an `id` of its own. */
function ListField({ item, label, hint, value, onChange }: { item: ThemeConfigItem; label: string; hint?: string; value: Values[]; onChange: (v: Values[]) => void }) {
  const { t } = useI18n();
  const fields = (item.fields ?? []).filter((f) => f.type !== "title" && f.type !== "list" && f.key);
  // The first text field names the entry.
  const naming = fields.find((f) => f.type === "string");
  return (
    <Block label={label} hint={hint}>
      <div className="space-y-3">
        {value.map((entry, i) => (
          <div key={String(entry.id ?? i)} className="rounded-lg border border-line bg-panel-2/40">
            <div className="flex items-center gap-2 border-b border-line px-4 py-2">
              <span className="min-w-0 flex-1 truncate text-sm font-medium">{(naming && String(entry[naming.key] ?? "")) || `#${i + 1}`}</span>
              <IconButton title={t("Delete")} onClick={() => onChange(value.filter((_, j) => j !== i))} className="hover:text-bad">
                <Trash2 className="size-4" />
              </IconButton>
            </div>
            <div className="grid gap-4 p-4 sm:grid-cols-2">
              {fields.map((f) => (
                <ConfigField key={f.key} item={f} value={entry[f.key]} onChange={(v) => onChange(value.map((e, j) => (j === i ? { ...e, [f.key]: v } : e)))} />
              ))}
            </div>
          </div>
        ))}
        <Button size="sm" onClick={() => onChange([...value, blank(fields)])}>
          <Plus className="size-3.5" />
          {t("Add")}
        </Button>
      </div>
    </Block>
  );
}
