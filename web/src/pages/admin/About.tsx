import { ArrowUpCircle, BookOpen, CheckCircle2, Github, Package } from "lucide-react";
import { bytes, dateTime, duration } from "../../lib/format";
import { buildLabel, useSystem } from "../../lib/hooks";
import { useI18n } from "../../lib/i18n";
import { Card, CardHeader, Spinner } from "../../components/ui";
import { Logo } from "../../components/TopBar";
import { PageHeader } from "./AdminLayout";
import { Row } from "./settings/SettingsForm";

const LINKS = [
  { href: "https://github.com/CIXMEDTECH/Vespera", label: "Vespera", icon: Github },
  { href: "https://github.com/CIXMEDTECH/Vespera-Agent", label: "Vespera Agent", icon: Package },
  { href: "https://github.com/CIXMEDTECH/Vespera/blob/main/docs/DATABASE.md", label: "Database guide", icon: BookOpen },
  { href: "https://github.com/CIXMEDTECH/Vespera/blob/main/docs/THEME.md", label: "Theme development", icon: BookOpen },
  { href: "https://github.com/CIXMEDTECH/Vespera/blob/main/docs/PLUGIN.md", label: "Plugin development", icon: BookOpen },
];

export default function AboutPage() {
  const { t } = useI18n();
  const system = useSystem();
  const s = system.data;
  return (
    <>
      <PageHeader title={t("About")} />
      <div className="grid gap-4 lg:grid-cols-5">
        <Card className="lg:col-span-3">
          <div className="flex items-center gap-4 border-b border-line px-5 py-5">
            <Logo className="size-12" />
            <div>
              <div className="text-lg font-semibold tracking-tight">Vespera</div>
              <div className="num font-mono text-xs text-muted">{s ? buildLabel(s) : "…"}</div>
            </div>
          </div>
          {s?.update.has_update && (
            <a
              href={s.update.url}
              target="_blank"
              rel="noopener"
              className="flex items-center gap-2.5 border-b border-line bg-accent/10 px-5 py-3 text-sm transition-colors hover:bg-accent/15"
            >
              <ArrowUpCircle className="size-4 shrink-0 text-accent" />
              <span className="min-w-0 flex-1">
                <span className="font-medium">{t("Version {version} is available", { version: s.update.latest ?? "" })}</span>
                <span className="block text-xs text-muted">{t("Pull the new image and restart the container to update. Back up first.")}</span>
              </span>
              <span className="shrink-0 text-xs text-accent">{t("Release notes")}</span>
            </a>
          )}
          {s ? (
            <dl className="num space-y-2.5 p-5 text-sm">
              <Row k={t("Monitoring database")} v={s.db_kind === "postgres" ? "PostgreSQL" : "SQLite"} />
              <Row k={t("Database size")} v={bytes(s.db_size)} />
              <Row k={t("Nodes")} v={`${s.online} / ${s.nodes}`} />
              <Row k={t("Panel uptime")} v={duration(s.uptime_s)} />
              {s.build_time && <Row k={t("Build time")} v={s.build_time} />}
              <Row
                k={t("Updates")}
                v={
                  s.update.has_update ? (
                    t("Update available")
                  ) : s.update.checked_at > 0 && !s.update.error ? (
                    <span className="inline-flex items-center gap-1.5">
                      <CheckCircle2 className="size-3.5 text-ok" />
                      {t("Up to date")}
                      <span className="text-faint">· {dateTime(s.update.checked_at)}</span>
                    </span>
                  ) : s.update.error ? (
                    <span className="text-faint" title={s.update.error}>{t("Check failed")}</span>
                  ) : (
                    <span className="text-faint">{t("Not checked")}</span>
                  )
                }
              />
            </dl>
          ) : (
            <div className="flex justify-center py-10">
              <Spinner />
            </div>
          )}
        </Card>
        <Card className="lg:col-span-2">
          <CardHeader title={t("Links")} />
          <div className="divide-y divide-line">
            {LINKS.map((l) => (
              <a
                key={l.href}
                href={l.href}
                target="_blank"
                rel="noopener"
                className="flex items-center gap-2.5 px-5 py-3 text-sm text-muted transition-colors hover:bg-panel-2 hover:text-fg"
              >
                <l.icon className="size-4" />
                {t(l.label)}
              </a>
            ))}
          </div>
        </Card>
      </div>
    </>
  );
}
