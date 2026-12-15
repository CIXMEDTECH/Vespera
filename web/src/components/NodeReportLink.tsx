import { FileChartColumn } from "lucide-react";
import { useMe } from "../lib/hooks";
import { useI18n } from "../lib/i18n";

/** Public pages need a full navigation to load the admin shell at its configured path. */
export function NodeReportLink({ uuid }: { uuid: string }) {
  const me = useMe();
  const { t } = useI18n();
  if (!me.data) return null;
  return (
    <a
      href={`${me.data.admin_path}/nodes/${encodeURIComponent(uuid)}/report`}
      className="ui-btn ui-btn-secondary inline-flex min-h-9 items-center gap-2 rounded-full border border-line bg-panel px-3 text-xs font-medium hover:bg-panel-2 focus-visible:outline-2 focus-visible:outline-accent"
    >
      <FileChartColumn className="size-4" />
      {t("Generate report")}
    </a>
  );
}
