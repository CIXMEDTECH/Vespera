import { useMemo, useState } from "react";
import { Link } from "react-router";
import { useQueryClient } from "@tanstack/react-query";
import { ArrowUpCircle, Check, Download, ExternalLink, RefreshCw, Search, ShieldAlert, Store } from "lucide-react";
import { adminPath } from "../../lib/adminBase";
import { api, localText, type MarketListing, type MarketPlugin } from "../../lib/api";
import { ago } from "../../lib/format";
import { useI18n } from "../../lib/i18n";
import { CATEGORY_TEXT, PERMISSION_TEXT, SENSITIVE, pluginIcon, useMarket } from "../../lib/plugins";
import { Badge, Button, Card, Empty, Input, Modal, Spinner, Tabs, errorText, useToast } from "../../components/ui";
import { PageHeader } from "./AdminLayout";

const size = (n: number | null) => (n == null ? "" : n < 1 << 20 ? `${(n / 1024).toFixed(0)} KB` : `${(n / (1 << 20)).toFixed(1)} MB`);

/**
 * The plugin market: the catalog of a repository of its own. Installing downloads the
 * package, checks it against the catalog's SHA-256 and installs it like an upload; it
 * still has to be approved under Installed plugins before it runs.
 */
export default function PluginMarket() {
  const { t, lang } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const market = useMarket();
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState("all");
  const [refreshing, setRefreshing] = useState(false);
  const [confirm, setConfirm] = useState<MarketPlugin | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [done, setDone] = useState<string | null>(null);

  const refresh = async () => {
    setRefreshing(true);
    try {
      qc.setQueryData(["plugin-market"], await api.get<MarketListing>("/api/admin/plugins/market?refresh=true"));
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setRefreshing(false);
    }
  };
  const install = async (p: MarketPlugin) => {
    setBusy(p.id);
    try {
      const r = await api.post<{ id: string; version: string }>(`/api/admin/plugins/market/${p.id}/install`);
      toast(t("Installed {name}", { name: `${localText(p.name, lang) || p.id} ${r.version}` }));
      setConfirm(null);
      setDone(p.id);
      await Promise.all([qc.invalidateQueries({ queryKey: ["plugins"] }), qc.invalidateQueries({ queryKey: ["plugin-market"] })]);
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(null);
    }
  };

  const data = market.data;
  const categories = useMemo(() => {
    const present = new Set((data?.plugins ?? []).map((p) => p.category ?? ""));
    return Object.keys(CATEGORY_TEXT).filter((c) => present.has(c));
  }, [data]);
  const updates = (data?.plugins ?? []).filter((p) => p.update);
  const shown = (data?.plugins ?? []).filter((p) => {
    if (category === "updates" ? !p.update : category !== "all" && (p.category ?? "") !== category) return false;
    const q = query.trim().toLowerCase();
    if (!q) return true;
    return [p.id, localText(p.name, lang), localText(p.description, lang), localText(p.author, lang)].some((s) => s.toLowerCase().includes(q));
  });

  return (
    <>
      <PageHeader
        title={t("Plugin market")}
        sub={t("Plugins listed by the Vespera plugin market. Each package is checked against the catalog's SHA-256 before it is installed, and only runs once you approve what it asks for.")}
        right={
          <Button loading={refreshing} onClick={refresh}>
            <RefreshCw className="size-4" />
            {t("Refresh")}
          </Button>
        }
      />
      {market.isLoading ? (
        <div className="flex justify-center py-14">
          <Spinner />
        </div>
      ) : market.isError ? (
        <Card>
          <Empty icon={<Store className="size-6" />} title={t("The plugin market is unavailable")}>
            <p className="max-w-md text-sm break-words text-muted">{errorText(market.error)}</p>
          </Empty>
        </Card>
      ) : (
        <div className="space-y-4">
          {data?.error && (
            <p className="rounded-md border border-warn/25 bg-warn/10 px-3 py-2 text-xs break-words text-warn">
              {data.plugins.length ? t("Showing the catalog fetched earlier. The latest fetch failed: {error}", { error: data.error }) : t("Cannot fetch the catalog: {error}", { error: data.error })}
            </p>
          )}
          <div className="flex flex-wrap items-center gap-2">
            <div className="relative min-w-48 flex-1 sm:max-w-xs">
              <Search className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-faint" />
              <Input className="pl-8" value={query} placeholder={t("Search plugins")} onChange={(e) => setQuery(e.target.value)} />
            </div>
            <Tabs
              value={category}
              onChange={setCategory}
              items={[
                { value: "all", label: t("All") },
                ...(updates.length ? [{ value: "updates", label: `${t("Updates")} · ${updates.length}` }] : []),
                ...categories.map((c) => ({ value: c, label: t(CATEGORY_TEXT[c]) })),
              ]}
            />
          </div>
          {!shown.length ? (
            <Card>
              <Empty icon={<Store className="size-6" />} title={data?.plugins.length ? t("No plugin matches") : t("The market lists no plugins yet")} />
            </Card>
          ) : (
            <div className="grid gap-4 lg:grid-cols-2">
              {shown.map((p) => (
                <MarketCard key={p.id} p={p} busy={busy === p.id} justInstalled={done === p.id} onInstall={() => setConfirm(p)} />
              ))}
            </div>
          )}
          {data && (
            <p className="text-xs break-all text-faint">
              {t("Catalog")}: <span className="font-mono">{data.url}</span>
              {data.fetched_at > 0 && <> · {t("Fetched")} {ago(data.fetched_at)}</>}
              {data.skipped > 0 && <> · {t("{n} malformed entries left out", { n: data.skipped })}</>}
            </p>
          )}
        </div>
      )}
      {confirm && <InstallDialog p={confirm} busy={busy === confirm.id} onClose={() => setConfirm(null)} onInstall={() => install(confirm)} />}
    </>
  );
}

function MarketCard({ p, busy, justInstalled, onInstall }: { p: MarketPlugin; busy: boolean; justInstalled: boolean; onInstall: () => void }) {
  const { t, lang } = useI18n();
  const Icon = pluginIcon(p.icon);
  const sensitive = p.permissions.filter((x) => SENSITIVE.includes(x));
  return (
    <Card className="flex flex-col">
      <div className="flex items-start gap-3 p-5">
        <span className="flex size-10 shrink-0 items-center justify-center rounded-lg border border-line bg-panel-2 text-muted">
          <Icon className="size-5" />
        </span>
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
            <span className="truncate text-sm font-semibold">{localText(p.name, lang) || p.id}</span>
            <span className="num text-xs text-faint">v{p.version}</span>
            {p.update ? (
              <Badge tone="accent">{t("Update from {v}", { v: p.installed ?? "" })}</Badge>
            ) : p.installed ? (
              <Badge tone="ok">{t("Installed")}</Badge>
            ) : null}
            {p.incompatible && <Badge tone="warn">{t("Needs a newer panel")}</Badge>}
          </div>
          <p className="mt-1 line-clamp-3 text-xs text-muted">{localText(p.description, lang)}</p>
          <p className="mt-1.5 flex flex-wrap gap-x-3 text-[11px] text-faint">
            {localText(p.author, lang) && <span>{localText(p.author, lang)}</span>}
            <span>{t(CATEGORY_TEXT[p.category ?? ""] ?? CATEGORY_TEXT[""])}</span>
            {p.size != null && <span className="num">{size(p.size)}</span>}
            {p.vespera && <span className="num">Vespera {p.vespera}</span>}
          </p>
          {sensitive.length > 0 && (
            <p className="mt-1.5 flex items-center gap-1 text-[11px] text-warn">
              <ShieldAlert className="size-3.5" />
              {sensitive.join(", ")}
            </p>
          )}
        </div>
      </div>
      <div className="mt-auto flex flex-wrap items-center gap-1 border-t border-line px-3 py-2">
        {p.installed && !p.update ? (
          <Link
            to={adminPath("plugins")}
            className="inline-flex h-8 items-center gap-1.5 rounded-md px-2 text-xs font-medium text-muted transition-colors hover:bg-panel-2 hover:text-fg"
          >
            <Check className="size-3.5" />
            {justInstalled ? t("Installed: approve and enable it") : t("Manage")}
          </Link>
        ) : (
          <Button size="sm" variant={p.update ? "primary" : undefined} loading={busy} disabled={!!p.incompatible} onClick={onInstall}>
            {p.update ? <ArrowUpCircle className="size-3.5" /> : <Download className="size-3.5" />}
            {p.update ? t("Upgrade") : t("Install")}
          </Button>
        )}
        {p.incompatible && <span className="truncate px-1 text-[11px] text-faint">{p.incompatible}</span>}
        {p.url && (
          <a
            href={p.url}
            target="_blank"
            rel="noopener"
            title={t("Website")}
            className="ml-auto inline-flex size-8 items-center justify-center rounded-md text-muted transition-colors hover:bg-panel-2 hover:text-fg"
          >
            <ExternalLink className="size-4" />
          </a>
        )}
      </div>
    </Card>
  );
}

/** What gets downloaded and what it will ask for, before installing. */
function InstallDialog({ p, busy, onClose, onInstall }: { p: MarketPlugin; busy: boolean; onClose: () => void; onInstall: () => void }) {
  const { t, lang } = useI18n();
  const name = localText(p.name, lang) || p.id;
  return (
    <Modal
      open
      onClose={onClose}
      title={p.update ? t("Update {name} to {v}?", { name, v: p.version }) : t("Install {name}?", { name })}
      footer={
        <>
          <Button onClick={onClose}>{t("Cancel")}</Button>
          <Button variant="primary" loading={busy} onClick={onInstall}>
            {p.update ? t("Upgrade") : t("Install")}
          </Button>
        </>
      }
    >
      <div className="space-y-3 text-sm">
        <p className="text-muted">
          {p.update
            ? t("The new version replaces the code; settings and stored data stay. If it asks for more than you approved, it is turned off until you approve it again.")
            : t("It is installed turned off. Under Installed plugins you review what it asks for and enable it.")}
        </p>
        {p.permissions.length > 0 && (
          <ul className="divide-y divide-line rounded-lg border border-line">
            {p.permissions.map((perm) => (
              <li key={perm} className="flex items-start gap-2 px-3 py-2">
                {SENSITIVE.includes(perm) && <ShieldAlert className="mt-0.5 size-4 shrink-0 text-warn" />}
                <span>{t(PERMISSION_TEXT[perm] ?? perm)}</span>
              </li>
            ))}
          </ul>
        )}
        <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs">
          <dt className="text-faint">{t("Package")}</dt>
          <dd className="font-mono break-all">{p.download}</dd>
          <dt className="text-faint">SHA-256</dt>
          <dd className="font-mono break-all">{p.sha256}</dd>
        </dl>
      </div>
    </Modal>
  );
}
