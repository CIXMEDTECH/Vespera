import { useQuery } from "@tanstack/react-query";
import { api } from "../../lib/api";
import { dateTime } from "../../lib/format";
import { useI18n } from "../../lib/i18n";
import { Card, Empty, Spinner } from "../../components/ui";
import { PageHeader } from "./AdminLayout";

interface AuditRow {
  id: number;
  ts: number;
  kind: string;
  message: string;
  ip: string;
}

export default function AuditPage() {
  const { t } = useI18n();
  const audit = useQuery({ queryKey: ["audit"], queryFn: () => api.get<AuditRow[]>("/api/admin/audit") });
  const rows = audit.data ?? [];
  return (
    <>
      <PageHeader title={t("Audit log")} sub={t("Sign-ins, setting changes and other administrative actions.")} />
      <Card className="overflow-x-auto">
        {audit.isLoading ? (
          <div className="flex justify-center py-12">
            <Spinner />
          </div>
        ) : rows.length === 0 ? (
          <Empty title={t("Nothing recorded yet")} />
        ) : (
          <table className="w-full min-w-[640px] text-sm">
            <tbody>
              {rows.map((a) => (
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
        )}
      </Card>
    </>
  );
}
