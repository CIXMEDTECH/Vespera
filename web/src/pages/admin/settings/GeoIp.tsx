import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { ChevronDown, Eraser, Globe, HardDrive, Loader2, RefreshCw, Search, TriangleAlert } from "lucide-react";
import { api, type GeoProvider, type GeoStatus, type GeoTestResult, type Settings } from "../../../lib/api";
import { date } from "../../../lib/format";
import { countryName } from "../../../lib/flags";
import { useI18n } from "../../../lib/i18n";
import { RegionFlag } from "../../../components/RegionFlag";
import { Badge, Button, Card, CardHeader, Field, Input, Switch, cx, errorText, useToast } from "../../../components/ui";
import { OptionCard } from "../StorageForms";
import { Section, SettingsForm, type Setter } from "./SettingsForm";

const PROVIDERS: { id: GeoProvider; name: string; online: boolean; hint: string }[] = [
  { id: "dbip", name: "DB-IP Lite", online: false, hint: "Country database, no account needed." },
  { id: "maxmind", name: "MaxMind GeoLite2", online: false, hint: "Country database from a public mirror; a MaxMind license key downloads it from MaxMind instead." },
  { id: "ipinfo", name: "IPinfo Lite", online: false, hint: "Country and ASN database; needs a free ipinfo.io token." },
  { id: "ipapi", name: "ip-api.com", online: true, hint: "Free for non-commercial use, 45 lookups per minute over HTTP. A key enables HTTPS." },
  { id: "geojs", name: "geojs.io", online: true, hint: "Free over HTTPS, no key needed." },
];

export default function GeoIpSettings() {
  const { t } = useI18n();
  return (
    <SettingsForm title="GeoIP" sub={t("Country lookups for node addresses and SSH or admin login sources.")}>
      {(d, set) => (
        <>
          <ProviderSection d={d} set={set} />
          <StatusCard d={d} />
          <TestCard d={d} />
        </>
      )}
    </SettingsForm>
  );
}

function ProviderSection({ d, set }: { d: Settings; set: Setter }) {
  const { t } = useI18n();
  const current = PROVIDERS.find((p) => p.id === d.geoip_provider) ?? PROVIDERS[0];
  return (
    <Section title={t("Data source")}>
      <div className="sm:col-span-2">
        <Switch checked={d.geoip_enabled} onChange={(v) => set("geoip_enabled", v)} label={t("Show countries for nodes and SSH sources")} />
      </div>
      {d.geoip_enabled && (
        <>
          <div className="space-y-2 sm:col-span-2">
            <div className="text-xs font-medium text-muted">{t("Offline databases")}</div>
            <p className="text-xs text-faint">{t("Downloaded to the panel and refreshed monthly. Lookups never leave the server.")}</p>
            <div className="grid gap-2 sm:grid-cols-3">
              {PROVIDERS.filter((p) => !p.online).map((p) => (
                <OptionCard
                  key={p.id}
                  active={d.geoip_provider === p.id}
                  onClick={() => set("geoip_provider", p.id)}
                  title={p.name}
                  icon={<HardDrive className="size-4 text-muted" />}
                >
                  {t(p.hint)}
                </OptionCard>
              ))}
            </div>
            <div className="pt-2 text-xs font-medium text-muted">{t("Online services")}</div>
            <p className="text-xs text-faint">{t("These services publish no database, so each address is sent to them.")}</p>
            <div className="grid gap-2 sm:grid-cols-2">
              {PROVIDERS.filter((p) => p.online).map((p) => (
                <OptionCard
                  key={p.id}
                  active={d.geoip_provider === p.id}
                  onClick={() => set("geoip_provider", p.id)}
                  title={p.name}
                  icon={<Globe className="size-4 text-muted" />}
                >
                  {t(p.hint)}
                </OptionCard>
              ))}
            </div>
          </div>
          {current.online && (
            <p className="flex items-start gap-2 rounded-lg border border-warn/30 bg-warn/5 px-3 py-2.5 text-xs text-fg sm:col-span-2">
              <TriangleAlert className="mt-px size-3.5 shrink-0 text-warn" />
              {t("Online services receive every IP address looked up: node addresses and the sources of SSH and admin logins. Results are cached for 7 days.")}
            </p>
          )}
          {d.geoip_provider === "maxmind" && (
            <>
              <Field label={t("MaxMind account ID (optional)")}>
                <Input value={d.geoip_maxmind_account} onChange={(e) => set("geoip_maxmind_account", e.target.value)} autoComplete="off" />
              </Field>
              <Field label={t("License key (optional)")}>
                <Input
                  type="password"
                  value={d.geoip_maxmind_key}
                  onChange={(e) => set("geoip_maxmind_key", e.target.value)}
                  autoComplete="new-password"
                />
              </Field>
              <p className="text-xs text-faint sm:col-span-2">
                {t("Without a key the database comes from the Loyalsoldier/geoip mirror on GitHub, falling back to the download mirror prefix from the Agent settings. To download from MaxMind, create a free account at maxmind.com and generate a license key under Manage License Keys.")}
              </p>
            </>
          )}
          {d.geoip_provider === "ipapi" && (
            <Field label={t("API key (optional)")} hint={t("Only needed for the paid pro.ip-api.com service.")}>
              <Input type="password" value={d.geoip_ipapi_key} onChange={(e) => set("geoip_ipapi_key", e.target.value)} autoComplete="new-password" />
            </Field>
          )}
          {d.geoip_provider === "ipinfo" && (
            <>
              <Field label={t("IPinfo token")}>
                <Input type="password" value={d.geoip_ipinfo_token} onChange={(e) => set("geoip_ipinfo_token", e.target.value)} autoComplete="new-password" />
              </Field>
              <p className="self-end pb-2 text-xs text-faint">
                {t("Sign up for free at ipinfo.io and copy the token from the dashboard. DB-IP is used until the download succeeds.")}
              </p>
            </>
          )}
          {current.online && (
            <div className="space-y-1.5 sm:col-span-2">
              <Switch checked={d.geoip_fallback} onChange={(v) => set("geoip_fallback", v)} label={t("Fall back to the offline DB-IP database")} />
              <p className="text-xs text-faint">{t("Used until the online service answers and whenever it fails.")}</p>
            </div>
          )}
        </>
      )}
    </Section>
  );
}

function StatusCard({ d }: { d: Settings }) {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const geo = useQuery({ queryKey: ["geoip"], queryFn: () => api.get<GeoStatus>("/api/admin/geoip"), refetchInterval: 15_000 });
  const [busy, setBusy] = useState<"update" | "clear" | null>(null);
  const run = async (what: "update" | "clear") => {
    setBusy(what);
    try {
      const s = what === "update" ? await api.post<GeoStatus>("/api/admin/geoip/update") : await api.del<GeoStatus>("/api/admin/geoip/cache");
      qc.setQueryData(["geoip"], s);
      qc.invalidateQueries({ queryKey: ["site"] });
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(null);
    }
  };
  const g = geo.data;
  const online = PROVIDERS.find((p) => p.id === g?.provider)?.online;
  const sourceName = (s: string) => (s === "custom" ? "custom.mmdb" : (PROVIDERS.find((p) => p.id === s)?.name ?? s));
  return (
    <Card>
      <CardHeader
        title={t("Status")}
        right={
          d.geoip_enabled && (
            <>
              {online && (
                <Button size="sm" variant="ghost" loading={busy === "clear"} onClick={() => run("clear")}>
                  <Eraser className="size-3.5" />
                  {t("Clear cache")}
                </Button>
              )}
              {(!online || d.geoip_fallback) && (
                <Button size="sm" loading={busy === "update"} onClick={() => run("update")}>
                  <RefreshCw className="size-3.5" />
                  {t("Update database")}
                </Button>
              )}
            </>
          )
        }
      />
      <dl className="num grid gap-x-6 gap-y-2.5 p-5 text-sm sm:grid-cols-2">
        <StatusRow k={t("Source")} v={g ? (PROVIDERS.find((p) => p.id === g.provider)?.name ?? g.provider) : "…"} />
        <StatusRow
          k={t("Offline database")}
          v={
            g?.loaded ? (
              <span className="inline-flex items-center gap-2">
                <Badge tone="ok">{sourceName(g.source)}</Badge>
                <span className="text-xs text-faint">
                  {t("Built")} {date(g.build_epoch)}
                </span>
              </span>
            ) : (
              <span className="text-faint">{!d.geoip_enabled ? t("Disabled") : online && !d.geoip_fallback ? t("Not used") : t("Database not loaded yet")}</span>
            )
          }
        />
        {online && <StatusRow k={t("Cached results")} v={String(g?.cached ?? 0)} />}
      </dl>
      {g?.error && <p className="mx-5 mb-4 rounded-lg border border-bad/25 bg-bad/5 px-3 py-2 text-xs break-all text-bad">{g.error}</p>}
      <p className="px-5 pb-4 text-xs text-faint">{t("Place any country mmdb file (MaxMind or IPinfo format) at data/geoip/custom.mmdb to use it instead.")}</p>
    </Card>
  );
}

function StatusRow({ k, v }: { k: string; v: React.ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-3">
      <dt className="text-muted">{k}</dt>
      <dd className="text-right">{v}</dd>
    </div>
  );
}

function TestCard({ d }: { d: Settings }) {
  const { t, lang } = useI18n();
  const [ip, setIp] = useState("");
  const [busy, setBusy] = useState(false);
  const [res, setRes] = useState<GeoTestResult | null>(null);
  const [showRaw, setShowRaw] = useState(false);
  const run = async () => {
    if (!ip.trim()) return;
    setBusy(true);
    try {
      setRes(
        await api.post<GeoTestResult>("/api/admin/geoip/test", {
          ip: ip.trim(),
          provider: d.geoip_provider,
          ipapi_key: d.geoip_ipapi_key,
        }),
      );
    } catch (e) {
      setRes({ ok: false, info: null, raw: null, ms: 0, error: errorText(e), not_public: false });
    } finally {
      setBusy(false);
    }
  };
  const info = res?.info;
  const current = PROVIDERS.find((p) => p.id === d.geoip_provider);
  return (
    <Card>
      <CardHeader
        title={t("Test a lookup")}
        sub={
          current?.online
            ? t("Queries {source} directly, without the cache. Unsaved changes are used.", { source: current.name })
            : t("Looks the address up in the loaded {source} database.", { source: current?.name ?? "" })
        }
      />
      <div className="space-y-3 p-5">
        <form
          className="flex gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            run();
          }}
        >
          <Input value={ip} onChange={(e) => setIp(e.target.value)} placeholder={t("1.1.1.1 or 2606:4700:4700::1111")} className="min-w-0 font-mono text-xs" spellCheck={false} />
          <Button type="submit" variant="primary" disabled={!ip.trim() || !d.geoip_enabled} className="shrink-0">
            {busy ? <Loader2 className="size-3.5 animate-spin" /> : <Search className="size-3.5" />}
            {t("Test")}
          </Button>
        </form>
        <AnimatePresence mode="wait">
          {res && (
            <motion.div
              key={`${res.ok}-${res.ms}`}
              initial={{ opacity: 0, y: 4 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.15 }}
              className={cx("rounded-lg border p-4", res.ok ? "border-line bg-panel-2" : "border-bad/25 bg-bad/5")}
            >
              {res.ok && info ? (
                <>
                  <div className="flex items-center gap-3">
                    <RegionFlag code={info.country} size="lg" fallback />
                    <div className="min-w-0">
                      <div className="text-base font-semibold">
                        {info.country ? countryName(info.country, lang) : t("Unknown region")}
                        <span className="ml-2 font-mono text-xs font-normal text-faint">{info.country}</span>
                      </div>
                      <div className="text-xs text-muted">{[info.city, info.region].filter(Boolean).join(", ") || info.country_name}</div>
                    </div>
                    <span className="num ml-auto shrink-0 text-xs text-faint">{res.ms} ms</span>
                  </div>
                  {(info.asn || info.org) && (
                    <div className="mt-3 text-xs text-muted">
                      <span className="font-mono">{info.asn}</span> {info.org}
                    </div>
                  )}
                  {res.raw != null && (
                    <>
                      <button
                        type="button"
                        onClick={() => setShowRaw(!showRaw)}
                        className="mt-3 inline-flex items-center gap-1 text-xs font-medium text-muted hover:text-fg"
                      >
                        <motion.span animate={{ rotate: showRaw ? 180 : 0 }} className="inline-flex">
                          <ChevronDown className="size-3.5" />
                        </motion.span>
                        {current?.online ? t("Raw response") : t("Database record")}
                      </button>
                      {showRaw && (
                        <pre className="mt-2 max-h-64 overflow-auto rounded-md border border-line bg-panel p-3 font-mono text-[11px] leading-relaxed">
                          {JSON.stringify(res.raw, null, 2)}
                        </pre>
                      )}
                    </>
                  )}
                </>
              ) : (
                <p className="text-xs break-all text-bad">{res.not_public ? t("This is a private or reserved address; no database knows its location.") : res.error}</p>
              )}
            </motion.div>
          )}
        </AnimatePresence>
      </div>
    </Card>
  );
}
