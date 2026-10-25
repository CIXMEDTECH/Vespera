import { useEffect, useRef, useState, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { RefreshCw, RotateCcw, Trash2, Upload } from "lucide-react";
import { api, type AgentReleaseInfo, type GeoStatus, type Settings } from "../../lib/api";
import { ago, bytes, date, dateTime, duration } from "../../lib/format";
import { useSite } from "../../lib/hooks";
import { useI18n } from "../../lib/i18n";
import { Logo } from "../../components/TopBar";
import {
  Badge,
  Button,
  Card,
  CardHeader,
  Field,
  IconButton,
  Input,
  Select,
  Spinner,
  Switch,
  Textarea,
  errorText,
  useToast,
} from "../../components/ui";
import { PageHeader } from "./AdminLayout";
import { RetentionEditor, StorageSection } from "./StorageForms";

interface SystemInfo {
  version: string;
  git_sha: string;
  db_kind: string;
  db_size: number;
  meta_size: number;
  nodes: number;
  online: number;
  uptime_s: number;
}

interface AuditRow {
  id: number;
  ts: number;
  kind: string;
  message: string;
  ip: string;
}

function Section({ title, sub, children, right }: { title: string; sub?: string; children: ReactNode; right?: ReactNode }) {
  return (
    <Card>
      <CardHeader title={title} sub={sub} right={right} />
      <div className="grid gap-4 p-5 sm:grid-cols-2">{children}</div>
    </Card>
  );
}

export default function SettingsPage() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const settings = useQuery({ queryKey: ["settings"], queryFn: () => api.get<Settings>("/api/admin/settings") });
  const system = useQuery({ queryKey: ["system"], queryFn: () => api.get<SystemInfo>("/api/admin/system") });
  const audit = useQuery({ queryKey: ["audit"], queryFn: () => api.get<AuditRow[]>("/api/admin/audit") });
  const [d, setD] = useState<Settings | null>(null);
  const [busy, setBusy] = useState(false);
  const [vacuuming, setVacuuming] = useState(false);
  useEffect(() => {
    if (settings.data) setD(settings.data);
  }, [settings.data]);
  // ⌘S / Ctrl+S saves when there are changes.
  const saveRef = useRef<(() => void) | null>(null);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s") {
        e.preventDefault();
        saveRef.current?.();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  if (!d)
    return (
      <div className="flex justify-center py-20">
        <Spinner />
      </div>
    );

  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => setD({ ...d, [k]: v });
  const dirty = JSON.stringify(d) !== JSON.stringify(settings.data);

  const save = async () => {
    setBusy(true);
    try {
      await api.put("/api/admin/settings", d);
      toast(t("Saved"));
      await qc.invalidateQueries({ queryKey: ["settings"] });
      qc.invalidateQueries({ queryKey: ["site"] });
      qc.invalidateQueries({ queryKey: ["geoip"] });
      setTimeout(() => qc.invalidateQueries({ queryKey: ["agent-release"] }), 3000);
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  saveRef.current = dirty && !busy ? save : null;
  const vacuum = async () => {
    setVacuuming(true);
    try {
      await api.post("/api/admin/system/vacuum");
      await system.refetch();
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setVacuuming(false);
    }
  };

  return (
    <>
      <PageHeader
        title={t("Settings")}
        right={
          <Button variant="primary" loading={busy} onClick={save} disabled={!dirty}>
            {t("Save")}
          </Button>
        }
      />
      <div className="grid gap-4 lg:grid-cols-3">
        <div className="space-y-4 lg:col-span-2">
          <Section title={t("Basic")}>
            <Field label={t("Site name")}>
              <Input value={d.site_name} onChange={(e) => set("site_name", e.target.value)} />
            </Field>
            <Field label={t("Site description")}>
              <Input value={d.site_description} onChange={(e) => set("site_description", e.target.value)} />
            </Field>
            <Field
              label={t("Panel URL")}
              hint={t("Used in agent install commands. Leave empty to use the address in your browser.")}
              className="sm:col-span-2"
            >
              <Input value={d.panel_url} placeholder="https://status.example.com" onChange={(e) => set("panel_url", e.target.value)} />
            </Field>
            <Field
              label={t("Download mirror prefix")}
              hint={t("e.g. https://ghfast.top/ — speeds up GitHub downloads in mainland China.")}
              className="sm:col-span-2"
            >
              <Input value={d.install_mirror} placeholder="https://ghfast.top/" onChange={(e) => set("install_mirror", e.target.value)} />
            </Field>
          </Section>

          <Section title={t("Public page")} sub={t("Applies to the built-in theme; field visibility applies to every theme.")}>
            <Field label={t("Accent color")}>
              <div className="flex gap-2">
                <input
                  type="color"
                  value={d.accent_color || "#c7841a"}
                  onChange={(e) => set("accent_color", e.target.value)}
                  className="h-9 w-12 shrink-0 cursor-pointer rounded-md border border-line bg-panel p-1"
                />
                <Input
                  value={d.accent_color}
                  placeholder={t("Default")}
                  onChange={(e) => set("accent_color", e.target.value)}
                  className="min-w-0 font-mono"
                />
                {d.accent_color && (
                  <IconButton title={t("Reset")} onClick={() => set("accent_color", "")} className="size-9 shrink-0">
                    <RotateCcw className="size-4" />
                  </IconButton>
                )}
              </div>
            </Field>
            <Field label={t("Default layout")}>
              <Select value={d.default_view} onChange={(e) => set("default_view", e.target.value as Settings["default_view"])}>
                <option value="cards">{t("Cards")}</option>
                <option value="table">{t("Table")}</option>
              </Select>
            </Field>
            <div className="flex flex-col items-start gap-2.5 sm:col-span-2">
              <Switch checked={d.show_billing} onChange={(v) => set("show_billing", v)} label={t("Show price and expiry to visitors")} />
              <Switch checked={d.show_traffic} onChange={(v) => set("show_traffic", v)} label={t("Show cycle traffic and limits to visitors")} />
              <Switch checked={d.public_show_ip} onChange={(v) => set("public_show_ip", v)} label={t("Show IP addresses to visitors")} />
            </div>
            <LogoField />
            <Field label={t("Custom <head> HTML")} className="sm:col-span-2">
              <Textarea rows={3} className="font-mono text-xs" value={d.custom_head} onChange={(e) => set("custom_head", e.target.value)} />
            </Field>
            <Field label={t("Custom <body> HTML")} hint={t("Inserted before </body>, e.g. analytics or a footer notice.")} className="sm:col-span-2">
              <Textarea rows={3} className="font-mono text-xs" value={d.custom_body} onChange={(e) => set("custom_body", e.target.value)} />
            </Field>
          </Section>

          <Section title={t("Access")}>
            <div className="space-y-1.5 sm:col-span-2">
              <Switch checked={d.private_site} onChange={(v) => set("private_site", v)} label={t("Private site")} />
              <p className="text-xs text-faint">{t("Visitors must sign in to see any page or public API.")}</p>
            </div>
          </Section>

          <Section title={t("Data storage")} sub={t("Where CPU, memory, traffic, latency and SSH history are stored.")}>
            <StorageSection />
          </Section>

          <Card>
            <CardHeader title={t("Data retention")} sub={t("Older data is removed automatically. Longer retention needs more disk space.")} />
            <div className="p-5">
              <RetentionEditor value={d.retention} onChange={(r) => set("retention", r)} />
            </div>
          </Card>

          <AgentUpdates d={d} set={set} />
          <GeoIpSection d={d} set={set} />
        </div>

        <div className="space-y-4">
          <Card>
            <CardHeader title={t("System")} />
            {system.data && (
              <dl className="num space-y-2.5 p-5 text-sm">
                <Row k={t("Version")} v={`${system.data.version} (${system.data.git_sha})`} />
                <Row k={t("Monitoring database")} v={system.data.db_kind === "postgres" ? "PostgreSQL" : "SQLite"} />
                <Row k={t("Database size")} v={bytes(system.data.db_size)} />
                <Row k={t("Nodes")} v={`${system.data.online} / ${system.data.nodes}`} />
                <Row k={t("Panel uptime")} v={duration(system.data.uptime_s)} />
                <Button size="sm" className="mt-2 w-full" loading={vacuuming} onClick={vacuum}>
                  {t("Compact database")}
                </Button>
              </dl>
            )}
          </Card>
        </div>
      </div>
      <Card className="mt-4 overflow-x-auto">
        <CardHeader title={t("Audit log")} />
        <table className="w-full min-w-[640px] text-sm">
          <tbody>
            {(audit.data ?? []).slice(0, 100).map((a) => (
              <tr key={a.id} className="border-b border-line last:border-0">
                <td className="num px-5 py-2 text-xs whitespace-nowrap text-muted">{dateTime(a.ts)}</td>
                <td className="px-3 text-xs font-medium">{a.kind}</td>
                <td className="max-w-md truncate px-3 text-xs text-muted" title={a.message}>
                  {a.message}
                </td>
                <td className="px-5 font-mono text-xs text-faint">{a.ip}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </Card>
      <AnimatePresence>
        {dirty && (
          <motion.div
            initial={{ y: 80, opacity: 0 }}
            animate={{ y: 0, opacity: 1 }}
            exit={{ y: 80, opacity: 0 }}
            transition={{ type: "spring", stiffness: 420, damping: 34 }}
            className="fixed inset-x-0 bottom-4 z-40 flex justify-center px-4 lg:pl-56"
          >
            <div className="flex items-center gap-3 rounded-xl border border-line bg-panel/95 py-2 pr-2 pl-4 shadow-xl backdrop-blur">
              <span className="text-sm text-muted">{t("You have unsaved changes")}</span>
              <Button size="sm" variant="ghost" onClick={() => settings.data && setD(settings.data)}>
                {t("Discard")}
              </Button>
              <Button size="sm" variant="primary" loading={busy} onClick={save}>
                {t("Save")}
                <kbd className="ml-1 hidden rounded border border-accent-fg/30 px-1 font-sans text-[10px] opacity-80 sm:inline">
                  {navigator.platform.toLowerCase().includes("mac") ? "⌘S" : "Ctrl+S"}
                </kbd>
              </Button>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </>
  );
}

type Setter = <K extends keyof Settings>(k: K, v: Settings[K]) => void;

function LogoField() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const site = useSite();
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const upload = async (file: File) => {
    setBusy(true);
    try {
      const res = await fetch("/api/admin/branding/logo", { method: "POST", headers: { "content-type": file.type }, body: file });
      if (!res.ok) throw new Error((await res.json().catch(() => ({}))).error ?? res.statusText);
      await qc.invalidateQueries({ queryKey: ["site"] });
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  const remove = async () => {
    await api.del("/api/admin/branding/logo");
    qc.invalidateQueries({ queryKey: ["site"] });
  };
  return (
    <Field label={t("Site icon")} hint={t("PNG, SVG, ICO, WebP or JPEG up to 1 MB. Used as logo and favicon.")} className="sm:col-span-2">
      <div className="flex items-center gap-3">
        <Logo className="size-10" />
        <input
          ref={input}
          type="file"
          accept="image/png,image/svg+xml,image/x-icon,image/webp,image/jpeg"
          className="hidden"
          onChange={(e) => {
            const f = e.target.files?.[0];
            if (f) upload(f);
            e.target.value = "";
          }}
        />
        <Button size="sm" loading={busy} onClick={() => input.current?.click()}>
          <Upload className="size-3.5" />
          {t("Upload")}
        </Button>
        {(site.data?.logo_version ?? 0) > 0 && (
          <Button size="sm" variant="ghost" onClick={remove}>
            <Trash2 className="size-3.5" />
            {t("Reset")}
          </Button>
        )}
      </div>
    </Field>
  );
}

function AgentUpdates({ d, set }: { d: Settings; set: Setter }) {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const release = useQuery({ queryKey: ["agent-release"], queryFn: () => api.get<AgentReleaseInfo>("/api/admin/agent-release") });
  const [checking, setChecking] = useState(false);
  const check = async () => {
    setChecking(true);
    try {
      qc.setQueryData(["agent-release"], await api.post<AgentReleaseInfo>("/api/admin/agent-release/check"));
      qc.invalidateQueries({ queryKey: ["admin-nodes"] });
    } catch (e) {
      toast(errorText(e), "bad");
      release.refetch();
    } finally {
      setChecking(false);
    }
  };
  const r = release.data;
  return (
    <Section
      title={t("Agent updates")}
      sub={t("The panel checks GitHub hourly and can push new releases to agents.")}
      right={
        <Button size="sm" loading={checking} onClick={check}>
          <RefreshCw className="size-3.5" />
          {t("Check now")}
        </Button>
      }
    >
      <Field label={t("Release channel")}>
        <Select value={d.agent_channel} onChange={(e) => set("agent_channel", e.target.value as Settings["agent_channel"])}>
          <option value="beta">{t("Beta (includes pre-releases)")}</option>
          <option value="stable">{t("Stable only")}</option>
        </Select>
      </Field>
      <div className="flex items-end pb-2">
        <Switch checked={d.agent_auto_update} onChange={(v) => set("agent_auto_update", v)} label={t("Update agents automatically")} />
      </div>
      <div className="rounded-lg border border-line bg-panel-2 px-3 py-2.5 text-xs sm:col-span-2">
        {r?.latest ? (
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-muted">{t("Latest release")}</span>
            <span className="font-mono font-medium">{r.latest.tag}</span>
            {r.latest.prerelease && <Badge tone="warn">pre-release</Badge>}
            {r.outdated > 0 && <Badge tone="accent">{t("{n} nodes outdated", { n: r.outdated })}</Badge>}
            <span className="ml-auto text-faint">
              {t("Checked")} {ago(r.checked_at)}
            </span>
          </div>
        ) : (
          <span className="text-faint">{r?.checked_at ? t("No release found yet") : t("Not checked yet")}</span>
        )}
        {r?.error && <p className="mt-1.5 break-all text-bad">{r.error}</p>}
      </div>
    </Section>
  );
}

function GeoIpSection({ d, set }: { d: Settings; set: Setter }) {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const geo = useQuery({ queryKey: ["geoip"], queryFn: () => api.get<GeoStatus>("/api/admin/geoip"), refetchInterval: 15_000 });
  const [busy, setBusy] = useState(false);
  const update = async () => {
    setBusy(true);
    try {
      qc.setQueryData(["geoip"], await api.post<GeoStatus>("/api/admin/geoip/update"));
      qc.invalidateQueries({ queryKey: ["site"] });
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  const g = geo.data;
  return (
    <Section
      title="GeoIP"
      sub={t("Country lookups run locally against an offline database; IPs are never sent anywhere.")}
      right={
        d.geoip_enabled && (
          <Button size="sm" loading={busy} onClick={update}>
            <RefreshCw className="size-3.5" />
            {t("Update database")}
          </Button>
        )
      }
    >
      <div className="sm:col-span-2">
        <Switch checked={d.geoip_enabled} onChange={(v) => set("geoip_enabled", v)} label={t("Show countries for nodes and SSH sources")} />
      </div>
      <div className="rounded-lg border border-line bg-panel-2 px-3 py-2.5 text-xs sm:col-span-2">
        {g?.loaded ? (
          <div className="flex flex-wrap items-center gap-2">
            <Badge tone="ok">{g.source === "custom" ? "custom.mmdb" : "DB-IP Lite"}</Badge>
            <span className="text-muted">{g.database_type}</span>
            <span className="ml-auto text-faint">
              {t("Built")} {date(g.build_epoch)}
            </span>
          </div>
        ) : (
          <span className="text-faint">{d.geoip_enabled ? t("Database not loaded yet") : t("Disabled")}</span>
        )}
        {g?.error && <p className="mt-1.5 break-all text-bad">{g.error}</p>}
        <p className="mt-1.5 text-faint">{t("Place a MaxMind GeoLite2-Country file at data/geoip/custom.mmdb to use it instead.")}</p>
      </div>
    </Section>
  );
}

function Row({ k, v }: { k: string; v: string }) {
  return (
    <div className="flex justify-between gap-3">
      <dt className="shrink-0 text-muted">{k}</dt>
      <dd className="truncate text-right">{v}</dd>
    </div>
  );
}
