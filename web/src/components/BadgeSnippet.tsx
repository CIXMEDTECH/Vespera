import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, type Settings } from "../lib/api";
import { useI18n } from "../lib/i18n";
import { CopyButton, Input, Select } from "./ui";

/** Where the panel is reached from outside: its configured URL, or the one in the address bar. */
export function usePanelBase(): string {
  const settings = useQuery({ queryKey: ["settings"], queryFn: () => api.get<Settings>("/api/admin/settings") });
  return (settings.data?.panel_url || window.location.origin).replace(/\/+$/, "");
}

/**
 * A status badge to put on another site: a preview, and the code to paste.
 * `path` is `/badge/<uuid>.svg` or `/badge/status/<slug>.svg`; `link` is the page it leads to.
 */
export function BadgeSnippet({ path, link, name, unavailable }: { path: string; link: string; name: string; unavailable?: string }) {
  const { t, lang } = useI18n();
  const base = usePanelBase();
  const [metric, setMetric] = useState<"status" | "uptime">("status");
  const [format, setFormat] = useState<"markdown" | "html" | "url">("markdown");
  if (unavailable) return <p className="text-sm text-faint">{unavailable}</p>;
  const query = new URLSearchParams();
  if (metric === "uptime") query.set("metric", "uptime");
  if (lang === "zh") query.set("lang", "zh");
  const q = query.toString();
  const src = `${base}${path}${q ? `?${q}` : ""}`;
  const href = `${base}${link}`;
  const code = format === "markdown" ? `[![${name}](${src})](${href})` : format === "html" ? `<a href="${href}"><img src="${src}" alt="${name}"></a>` : src;
  return (
    <div className="space-y-3">
      <p className="text-xs text-faint">{t("A small image that always shows the current state. Paste it into a README, a forum signature or your site.")}</p>
      <div className="flex flex-wrap items-center gap-3">
        <Select value={metric} onChange={(e) => setMetric(e.target.value as typeof metric)} className="w-auto!">
          <option value="status">{t("Online or offline")}</option>
          <option value="uptime">{t("Availability (30 days)")}</option>
        </Select>
        {/* The preview comes from this panel as it is reached now, whatever its public URL. */}
        <img src={`${path}${q ? `?${q}` : ""}`} alt={name} height={20} className="h-5" />
      </div>
      <div className="flex gap-2">
        <Select value={format} onChange={(e) => setFormat(e.target.value as typeof format)} className="w-auto! shrink-0">
          <option value="markdown">Markdown</option>
          <option value="html">HTML</option>
          <option value="url">{t("Image address")}</option>
        </Select>
        <Input readOnly value={code} className="min-w-0 font-mono text-xs" onFocus={(e) => e.target.select()} />
        <CopyButton text={code} />
      </div>
    </div>
  );
}
