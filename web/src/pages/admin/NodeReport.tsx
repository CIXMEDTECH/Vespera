import { useEffect, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useParams, useSearchParams } from "react-router";
import { ArrowLeft, CheckCircle2, Download, FileChartColumn, Printer, RefreshCw } from "lucide-react";
import { api } from "../../lib/api";
import { adminPath } from "../../lib/adminBase";
import { bytes, date, dateTime, duration, speed } from "../../lib/format";
import { useI18n } from "../../lib/i18n";
import { RegionFlag } from "../../components/RegionFlag";
import { Badge, Bar, Button, Card, CardHeader, Tabs, errorText } from "../../components/ui";
import { findings, loss, percent, type Finding, type Metric, type MetricKey, type Report } from "./report";
import "./report.css";

const ranges = ["24h", "7d", "30d"];
const dash = "–";
const time = (ts: number | null) => ts ? dateTime(ts) : dash;
const dayKey = (day: number) => String(day).replace(/^(\d{4})(\d{2})(\d{2})$/, "$1-$2-$3");

function download(d: Report, checks: Finding[]) {
  const file = new Blob([JSON.stringify({ ...d, findings: checks }, null, 2)], { type: "application/json" });
  const a = document.createElement("a");
  a.href = URL.createObjectURL(file);
  const name = d.node.name.replace(/[^\p{L}\p{N}-]+/gu, "-").slice(0, 64);
  a.download = `vespera-${name}-${d.to}.json`;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}

export default function NodeReport() {
  const { uuid = "" } = useParams();
  const [params, setParams] = useSearchParams();
  const range = ranges.find((r) => r === params.get("range")) ?? "7d";
  const { t } = useI18n();
  // A report stays fixed until the operator regenerates it. Don't cache it after leaving.
  const q = useQuery({
    queryKey: ["node-report", uuid, range],
    queryFn: () => api.get<Report>(`/api/admin/nodes/${encodeURIComponent(uuid)}/report?range=${range}`),
    gcTime: 0, staleTime: Infinity, retry: false, refetchOnReconnect: false,
  });
  useEffect(() => { window.scrollTo(0, 0); }, [uuid]);
  const d = q.isSuccess ? q.data : undefined;
  const checks = d ? findings(d, t) : [];
  return (
    <div className="node-report">
      <div className="mb-4 flex flex-wrap items-center gap-3 print:hidden">
        <Link to={adminPath("nodes")} className="inline-flex min-h-10 items-center gap-1.5 text-sm text-muted hover:text-fg">
          <ArrowLeft className="size-4" />{t("Nodes")}
        </Link>
        <Tabs className="mr-auto" value={range} onChange={(r) => setParams({ range: r }, { replace: true })}
          items={ranges.map((r) => ({ value: r, label: r }))} />
        <div className="flex flex-wrap gap-2">
          <Button size="sm" loading={q.isFetching} onClick={() => void q.refetch()}>
            {!q.isFetching && <RefreshCw className="size-3.5" />}{q.isFetching ? t("Generating…") : t("Generate again")}
          </Button>
          <Button size="sm" disabled={!d || q.isFetching} onClick={() => d && download(d, checks)}>
            <Download className="size-3.5" />JSON
          </Button>
          <Button size="sm" variant="primary" disabled={!d || q.isFetching} onClick={() => window.print()}>
            <Printer className="size-3.5" />{t("Print / save PDF")}
          </Button>
        </div>
      </div>
      {q.isError ? (
        <Card className="p-6"><p role="alert">{t("Could not generate the report")} · {errorText(q.error)}</p></Card>
      ) : !d ? (
        <Card className="p-10 text-center text-sm text-muted"><p role="status">{t("Generating…")}</p></Card>
      ) : (
        <article className="space-y-4" aria-busy={q.isFetching}>
          <Overview d={d} checks={checks} />
          <Resources d={d} />
          <div className="grid gap-4 md:grid-cols-2">
            <Availability d={d} />
            <Traffic d={d} />
          </div>
          <Latency d={d} />
          <Events d={d} />
          <System d={d} />
        </article>
      )}
    </div>
  );
}

function Overview({ d, checks }: { d: Report; checks: Finding[] }) {
  const { t } = useI18n();
  const { node: n, uptime: u } = d;
  const tones = { urgent: "bad", review: "warn", info: "info" } as const;
  const labels = { urgent: t("Urgent"), review: t("Review"), info: t("Note") };
  const status = d.maintenance ? t("Under maintenance") : n.online ? t("Online") : n.last_seen ? t("Offline") : t("Never connected");
  const disk = n.current && n.disk_total > 0 ? n.current.disk / n.disk_total * 100 : null;
  return (
    <Card>
      <div className="p-5">
        <div className="flex items-center gap-2 text-sm text-muted">
          <FileChartColumn className="size-4 text-accent" />Vespera · {t("Server audit report")}
        </div>
        <div className="mt-2 flex flex-wrap items-center gap-2">
          <RegionFlag code={n.region} size="md" />
          <h1 className="text-2xl font-semibold tracking-tight">{n.name}</h1>
          <Badge tone={d.maintenance ? "info" : n.online ? "ok" : "neutral"}>{status}</Badge>
          {n.group && <span className="text-sm text-muted">{n.group}</span>}
        </div>
        <p className="num mt-2 text-xs leading-relaxed text-muted">
          {time(d.from)} → {time(d.to)} · {Intl.DateTimeFormat().resolvedOptions().timeZone}
        </p>
        <dl className="num mt-5 grid grid-cols-2 gap-4 sm:grid-cols-4 print:grid-cols-4">
          {[[t("Availability"), percent(u.percent, 3)], ["CPU P95", percent(d.metrics.cpu?.p95 ?? null)],
            [t("Disk usage now"), percent(disk)], [t("SSH failed attempts"), String(d.ssh.failures)]].map(([label, value]) => (
            <div key={label}><dt className="text-xs text-muted">{label}</dt><dd className="mt-1 text-xl font-semibold tracking-tight sm:text-2xl">{value}</dd></div>
          ))}
        </dl>
      </div>
      <div className="border-t border-line px-5 py-4">
        <h2 className="text-sm font-semibold">{t("Findings and next steps")} · {checks.length}</h2>
        {checks.length ? (
          <ul className="mt-2 divide-y divide-line">
            {checks.map((f) => (
              <li key={f.evidence} className="flex items-start gap-3 py-2.5 last:pb-0">
                <Badge tone={tones[f.severity]} className="mt-0.5 shrink-0">{labels[f.severity]}</Badge>
                <div className="grid min-w-0 flex-1 gap-1 text-sm leading-relaxed md:grid-cols-[2fr_3fr] md:gap-4">
                  <span className="font-medium">{f.evidence}</span><span className="text-muted">{f.action}</span>
                </div>
              </li>
            ))}
          </ul>
        ) : (
          <p className="mt-3 flex items-center gap-2 text-sm"><CheckCircle2 className="size-4 text-ok" />{t("No review thresholds were crossed in the available data.")}</p>
        )}
      </div>
    </Card>
  );
}

const metrics: [MetricKey, string, (v: number) => string][] = [
  ["cpu", "CPU", percent], ["mem", "Memory", bytes], ["disk", "Disk", bytes], ["swap", "Swap", bytes],
  ["load1", "1-minute load average", (v) => v.toFixed(2)], ["net_rx", "Inbound rate", speed], ["net_tx", "Outbound rate", speed],
  ["tcp", "TCP connections", count], ["udp", "UDP connections", count], ["procs", "Processes", count],
];
function count(v: number) { return Math.round(v).toLocaleString(); }

function Trend({ m, d, format }: { m: Metric; d: Report; format: (v: number) => string }) {
  const max = Math.max(...m.trend.map((v) => v ?? 0), 1);
  const step = (d.to - d.from) / m.trend.length;
  return (
    <div className="flex h-7 items-end gap-px" aria-hidden="true">
      {m.trend.map((v, i) => (
        <span key={i} className="flex-1 rounded-t-sm bg-accent/70 hover:bg-accent"
          style={{ height: v == null ? 0 : `${Math.max(6, v / max * 100)}%` }}
          title={`${dateTime(d.from + step * i)} · ${v == null ? dash : format(v)}`} />
      ))}
    </div>
  );
}

function Resources({ d }: { d: Report }) {
  const { t } = useI18n();
  const headers = [t("Metric"), t("At generation"), t("Average"), "P95", t("Peak"), t("Coverage")];
  return (
    <Card>
      <CardHeader title={t("Resource history")} sub={t("Averages and P95 are weighted by bucket duration. CPU uses recorded peaks; other peaks are the highest retained averages.")} />
      <div className="px-4 sm:px-5">
        <div className="report-metric report-columns text-xs text-muted">
          {headers.map((label) => <span key={label}>{label}</span>)}<span>{t("Trend")}</span>
        </div>
        {metrics.map(([key, label, fmt]) => {
          const m = d.metrics[key];
          const v = d.node.current?.[key];
          const values = [v == null ? dash : fmt(v), m ? fmt(m.avg) : dash, m ? fmt(m.p95) : dash,
            m ? fmt(m.peak) : dash, m ? percent(100 * m.covered_s / (d.to - d.from)) : dash];
          return (
            <div key={key} className="report-metric num border-t border-line text-sm">
              <span className="font-medium">{t(label)}</span>
              {values.map((value, i) => <span key={i}><small>{headers[i + 1]}</small>{value}</span>)}
              <div>{m && <Trend m={m} d={d} format={fmt} />}</div>
            </div>
          );
        })}
      </div>
      <p className="border-t border-line px-5 py-3 text-xs leading-relaxed text-muted">
        {t("Coverage counts time buckets with data, not uptime. Gaps are excluded. P95 is the value at or below which 95% of the covered time falls.")}
      </p>
    </Card>
  );
}

function Facts({ items }: { items: [string, ReactNode][] }) {
  return (
    <dl className="num space-y-2.5 px-5 py-4 text-sm">
      {items.map(([key, value]) => (
        <div key={key} className="flex justify-between gap-3"><dt className="text-muted">{key}</dt><dd className="min-w-0 text-right font-medium">{value}</dd></div>
      ))}
    </dl>
  );
}

function Availability({ d }: { d: Report }) {
  const { t } = useI18n();
  const u = d.uptime;
  return (
    <Card>
      <CardHeader title={t("Availability and outages")} sub={t("Outages are recorded after 60 seconds. Planned downtime is excluded.")} />
      {u.percent == null ? <p className="p-5 text-sm text-muted">{t("No availability history yet")}</p> : (
        <>
          <Facts items={[
            [t("Tracked since"), time(u.from)], [t("Unplanned outages"), u.outages],
            [t("Unplanned downtime"), duration(u.down_s)], [t("Planned outages"), u.planned],
          ]} />
          {u.recent.length > 0 && <div className="border-t border-line px-5 py-3 text-xs">
            <h3 className="mb-2 font-medium">{t("Recent incidents")}</h3>
            {u.recent.map((o) => (
              <div className="num flex flex-wrap items-center gap-2 py-1" key={o.from}>
                <Badge tone={o.planned ? "info" : "warn"}>{o.planned ? t("Maintenance") : t("Down")}</Badge>
                <span>{time(o.from)}</span><span className="ml-auto">{duration((o.to ?? d.to) - o.from)}{!o.to && ` · ${t("Ongoing")}`}</span>
              </div>
            ))}
          </div>}
        </>
      )}
    </Card>
  );
}

function Traffic({ d }: { d: Report }) {
  const { t } = useI18n();
  const { traffic, node: n } = d;
  const c = n.cycle;
  const used = c.limit > 0 ? 100 * c.used / c.limit : null;
  const types: Record<string, string> = { up: "Upload only", down: "Download only", max: "Max of up/down", min: "Min of up/down", sum: "Upload + download" };
  return (
    <Card>
      <CardHeader title={t("Traffic and billing")} sub={t("Recorded traffic by panel calendar day: {from} – {to}", { from: dayKey(traffic.from), to: dayKey(traffic.to) })} />
      <Facts items={[
        [t("Download") + " / " + t("Upload"), traffic.days ? `↓ ${bytes(traffic.rx)} · ↑ ${bytes(traffic.tx)}` : t("No data")],
        [t("Traffic accounting"), t(types[c.type] ?? types.sum)],
        [t("Period started"), n.last_seen ? time(c.since) : dash],
        [t("Traffic this cycle"), `${n.last_seen ? bytes(c.used) : dash} / ${c.limit ? bytes(c.limit) : t("Unlimited")}`],
      ]} />
      {used != null && n.last_seen != null && <div className="flex items-center gap-2 px-5 pb-4 text-xs"><Bar value={used} color={used >= 100 ? "var(--bad)" : used >= 80 ? "var(--warn)" : undefined} />{percent(used)}</div>}
      <div className="border-t border-line">
        <Facts items={[
          [t("Price"), n.price ? `${n.currency}${n.price} / ${n.billing_cycle > 0 ? t("{n} d", { n: n.billing_cycle }) : t("One-time")}` : dash],
          [t("Expires"), n.expired_at ? date(n.expired_at) : t("No expiry")], [t("Auto renew"), t(n.auto_renew ? "Yes" : "No")],
        ]} />
      </div>
    </Card>
  );
}

function Latency({ d }: { d: Report }) {
  const { t } = useI18n();
  return (
    <Card>
      <CardHeader title={t("Latency / packet loss")} sub={t("Current tasks. Average latency counts replies only.")} />
      {d.probes.length ? <table className="num w-full table-fixed text-right text-xs sm:text-sm">
        <thead><tr className="text-xs text-muted">
          {[t("Ping task"), t("Replies / probes"), t("Average"), t("Packet loss")].map((h) => <th key={h} className="px-2 py-3 font-medium first:pl-5 first:text-left last:pr-5">{h}</th>)}
        </tr></thead>
        <tbody>{d.probes.map((p) => (
          <tr className="border-t border-line" key={p.id}>
            <td className="py-3 pr-2 pl-5 text-left">{p.name} <span className="text-xs text-muted">{p.kind.toUpperCase()}</span></td>
            <td className="px-2">{p.total ? `${p.ok} / ${p.total}` : t("No data")}</td>
            <td className="px-2">{p.avg_ms == null ? p.total ? t("No answer") : dash : `${p.avg_ms.toFixed(2)} ms`}</td>
            <td className="pr-5 pl-2">{percent(loss(p), 2)}</td>
          </tr>
        ))}</tbody>
      </table> : <p className="p-5 text-sm text-muted">{t("No ping tasks for this node")}</p>}
    </Card>
  );
}

function Events({ d }: { d: Report }) {
  const { t } = useI18n();
  const { ssh, alerts } = d;
  const retention = (days: number) => days * 86400 < d.to - d.from ? t("Retention covers only the last {n} days.", { n: days }) : undefined;
  return (
    <div className="grid gap-4 md:grid-cols-2">
      <Card>
        <CardHeader title={t("SSH logins")} sub={retention(d.retention.ssh) ?? t("Counts reflect events reported by the agent.")} />
        <Facts items={[
          [t("Successful logins"), ssh.logins], [t("Password logins"), ssh.passwords],
          [t("Failed attempts"), ssh.failures], [t("Last login"), time(ssh.last_login)],
        ]} />
      </Card>
      <Card>
        <CardHeader title={t("Alerts")} sub={retention(d.retention.alerts) ?? t("Notification records include recoveries and muted events.")} />
        <Facts items={[
          [t("Notification records"), alerts.total], [t("Muted"), alerts.muted],
          [t("Delivery errors"), alerts.failed], [t("Last notification record"), time(alerts.last)],
        ]} />
      </Card>
    </div>
  );
}

function System({ d }: { d: Report }) {
  const { t } = useI18n();
  const n = d.node;
  return (
    <Card>
      <CardHeader title={t("Host configuration")} sub={t("Generated {time}", { time: time(d.to) })} />
      <div className="grid gap-0 md:grid-cols-2 md:divide-x md:divide-line">
        <Facts items={[
          [t("System"), [n.os, n.arch].filter(Boolean).join(" · ") || dash], [t("Kernel"), n.kernel || dash],
          [t("Virtualization"), n.virtualization || dash], ["CPU", n.cpu_cores ? `${n.cpu_name} · ${t("{n} cores", { n: n.cpu_cores })}` : dash],
        ]} />
        <Facts items={[
          [[t("Memory"), t("Swap"), t("Disk")].join(" / "), n.last_seen ? [n.mem_total, n.swap_total, n.disk_total].map((b) => bytes(b)).join(" / ") : dash],
          [t("Agent version"), n.agent_version || dash], [t("Uptime"), n.current ? duration(n.current.uptime) : dash],
          [t("Last agent report"), time(n.last_seen)],
        ]} />
      </div>
    </Card>
  );
}
