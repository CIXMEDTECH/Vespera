import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import { CheckCircle2, CircleAlert, Wrench, XCircle } from "lucide-react";
import { api, ApiError, type StatusNode, type StatusPageData } from "../lib/api";
import { date, dateTime, duration } from "../lib/format";
import { useI18n } from "../lib/i18n";
import { RegionFlag } from "../components/RegionFlag";
import { SkinLayer } from "../components/SiteBackground";
import { Logo, ThemeLangButtons } from "../components/TopBar";
import { Badge, Card, CardHeader, Spinner, cx } from "../components/ui";

const REFRESH_MS = 30_000;

function uptimeText(v: number | null): string {
  if (v == null) return "–";
  return `${v >= 99.995 ? "100" : v.toFixed(2)}%`;
}

function DayBar({ d }: { d: StatusNode["days"][number] }) {
  const { t } = useI18n();
  const tone =
    d.uptime == null ? "bg-line" : d.uptime >= 99.9 ? (d.planned ? "bg-info" : "bg-ok") : d.uptime >= 95 ? "bg-warn" : "bg-bad";
  const detail = d.uptime == null ? t("No data") : `${uptimeText(d.uptime)}${d.down_s > 0 ? ` · ${t("Down")} ${duration(d.down_s)}` : ""}`;
  return <span title={`${date(d.ts)} · ${detail}${d.planned ? ` · ${t("Maintenance")}` : ""}`} className={cx("h-7 min-w-0 flex-1 rounded-[2px]", tone)} />;
}

function NodeRow({ node }: { node: StatusNode }) {
  const { t } = useI18n();
  return (
    <div className="px-5 py-4">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <RegionFlag code={node.region} size="sm" fallback />
        <span className="min-w-0 truncate text-sm font-medium">{node.name}</span>
        {node.status === "up" ? <Badge tone="ok">{t("Online")}</Badge> : node.status === "maintenance" ? <Badge tone="info">{t("Maintenance")}</Badge> : <Badge tone="bad">{t("Down")}</Badge>}
        <span className="num ml-auto text-xs text-muted">
          24h {uptimeText(node.uptime_24h)} · 30d {uptimeText(node.uptime_30d)} · 90d <span className="font-medium text-fg">{uptimeText(node.uptime_90d)}</span>
        </span>
      </div>
      <div className="mt-2.5 flex gap-px sm:gap-[2px]">
        {node.days.map((d) => (
          <DayBar key={d.ts} d={d} />
        ))}
      </div>
      <div className="mt-1 flex justify-between text-[11px] text-faint">
        <span>{t("{n} days ago", { n: node.days.length })}</span>
        <span>{t("Today")}</span>
      </div>
      {node.pings.length > 0 && (
        <div className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted">
          {node.pings.map((p) => (
            <span key={p.task}>
              {p.task}{" "}
              <span className="num font-medium text-fg">{p.rtt_ms == null ? "–" : `${p.rtt_ms.toFixed(1)} ms`}</span>
              {p.loss != null && p.loss > 0 && <span className="num text-faint"> · {t("Packet loss")} {p.loss.toFixed(1)}%</span>}
            </span>
          ))}
        </div>
      )}
    </div>
  );
}

function Banner({ overall }: { overall: StatusPageData["overall"] }) {
  const { t } = useI18n();
  const look = {
    ok: { Icon: CheckCircle2, cls: "border-ok/30 bg-ok/10 text-ok", text: t("All systems operational") },
    partial: { Icon: CircleAlert, cls: "border-warn/30 bg-warn/10 text-warn", text: t("Some systems are down") },
    down: { Icon: XCircle, cls: "border-bad/30 bg-bad/10 text-bad", text: t("All systems are down") },
    maintenance: { Icon: Wrench, cls: "border-info/30 bg-info/10 text-info", text: t("Under maintenance") },
  }[overall];
  return (
    <div className={cx("flex items-center gap-2.5 rounded-xl border px-5 py-4 text-base font-medium", look.cls)}>
      <look.Icon className="size-5 shrink-0" />
      {look.text}
    </div>
  );
}

/** A status page published at a custom path; open to anyone. */
export default function StatusPage() {
  const { t } = useI18n();
  const { slug } = useParams();
  const q = useQuery({
    queryKey: ["status", slug],
    queryFn: () => api.get<StatusPageData>(`/api/status/${slug}`),
    refetchInterval: REFRESH_MS,
    retry: (n, e) => !(e instanceof ApiError && e.status === 404) && n < 2,
  });
  const d = q.data;
  return (
    <div className="flex min-h-screen flex-col">
      <SkinLayer />
      <div className="flex justify-end gap-2 p-3">
        <ThemeLangButtons />
      </div>
      {!d ? (
        <div className="flex flex-1 items-center justify-center pb-24">{q.isError ? <p className="text-sm text-muted">{t("This page does not exist.")}</p> : <Spinner />}</div>
      ) : (
        <main className="mx-auto w-full max-w-3xl flex-1 space-y-4 px-4 pb-10">
          <header className="flex items-center gap-3">
            <Logo className="size-9" />
            <div className="min-w-0">
              <h1 className="truncate text-xl font-semibold tracking-tight">{d.title}</h1>
              {d.description && <p className="mt-0.5 text-sm whitespace-pre-line text-muted">{d.description}</p>}
            </div>
          </header>
          <Banner overall={d.overall} />
          {d.maintenance.map((m) => (
            <div key={`${m.name}-${m.starts_at}`} className="flex flex-wrap items-center gap-2 rounded-xl border border-info/30 bg-info/10 px-5 py-3 text-sm">
              <Wrench className="size-4 text-info" />
              <span className="font-medium">{m.name}</span>
              <span className="num text-xs text-muted">
                {dateTime(m.starts_at)} – {dateTime(m.ends_at)}
              </span>
            </div>
          ))}
          <Card className="divide-y divide-line">
            {d.nodes.map((n) => (
              <NodeRow key={n.name} node={n} />
            ))}
          </Card>
          {d.incidents.length > 0 && (
            <Card>
              <CardHeader title={t("Recent incidents")} />
              <div className="divide-y divide-line">
                {d.incidents.map((i) => (
                  <div key={`${i.node}-${i.started_at}`} className="flex flex-wrap items-center justify-between gap-x-3 gap-y-0.5 px-5 py-2.5 text-sm">
                    <span className="flex items-center gap-2">
                      {i.node}
                      {i.maintenance && <Badge tone="info">{t("Maintenance")}</Badge>}
                    </span>
                    <span className="num text-xs text-muted">
                      {dateTime(i.started_at)} · {i.ended_at == null ? t("Ongoing") : duration(i.ended_at - i.started_at)}
                    </span>
                  </div>
                ))}
              </div>
            </Card>
          )}
          <p className="num text-center text-[11px] text-faint">
            {d.site_name} · {t("Updated {time}", { time: dateTime(d.updated_at) })}
          </p>
        </main>
      )}
    </div>
  );
}
