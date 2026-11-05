import { useQuery } from "@tanstack/react-query";
import { BookOpen, Github, Package } from "lucide-react";
import { api } from "../../lib/api";
import { bytes, duration } from "../../lib/format";
import { useI18n } from "../../lib/i18n";
import { Card, CardHeader, Spinner } from "../../components/ui";
import { Logo } from "../../components/TopBar";
import { PageHeader } from "./AdminLayout";
import { Row } from "./settings/SettingsForm";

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

const LINKS = [
  { href: "https://github.com/CIXMEDTECH/Vespera", label: "Vespera", icon: Github },
  { href: "https://github.com/CIXMEDTECH/Vespera-Agent", label: "Vespera Agent", icon: Package },
  { href: "https://github.com/CIXMEDTECH/Vespera/blob/main/docs/DATABASE.md", label: "Database guide", icon: BookOpen },
  { href: "https://github.com/CIXMEDTECH/Vespera/blob/main/docs/THEME.md", label: "Theme development", icon: BookOpen },
];

export default function AboutPage() {
  const { t } = useI18n();
  const system = useQuery({ queryKey: ["system"], queryFn: () => api.get<SystemInfo>("/api/admin/system") });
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
              <div className="num font-mono text-xs text-muted">{s ? `${s.version} (${s.git_sha})` : "…"}</div>
            </div>
          </div>
          {s ? (
            <dl className="num space-y-2.5 p-5 text-sm">
              <Row k={t("Monitoring database")} v={s.db_kind === "postgres" ? "PostgreSQL" : "SQLite"} />
              <Row k={t("Database size")} v={bytes(s.db_size)} />
              <Row k={t("Nodes")} v={`${s.online} / ${s.nodes}`} />
              <Row k={t("Panel uptime")} v={duration(s.uptime_s)} />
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
