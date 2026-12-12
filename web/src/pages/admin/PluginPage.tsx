import { useEffect, useRef, useState } from "react";
import { Navigate, useParams } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { adminPath } from "../../lib/adminBase";
import { api, localText } from "../../lib/api";
import { useI18n } from "../../lib/i18n";
import { usePlugins } from "../../lib/plugins";
import { copyText } from "../../lib/hooks";
import { Card, Spinner, useToast } from "../../components/ui";
import { PageHeader } from "./AdminLayout";

/** `plugins/:id/page/:index`: one of a plugin's own pages. */
export default function PluginPage() {
  const { id = "", index = "0" } = useParams();
  return <Page key={`${id}/${index}`} id={id} index={Number(index)} />;
}

/**
 * The page runs in a sandboxed frame with an origin of its own: it cannot read the
 * panel's cookies or call its API. What it may do is ask this component, by message,
 * to call the routes of its own plugin.
 */
function Page({ id, index }: { id: string; index: number }) {
  const { lang, t } = useI18n();
  const toast = useToast();
  const list = usePlugins();
  const frame = useRef<HTMLIFrameElement>(null);
  const [height, setHeight] = useState(480);
  const token = useQuery({
    queryKey: ["plugin-ui-token", id],
    queryFn: () => api.post<{ token: string }>(`/api/admin/plugins/${id}/ui-token`),
    staleTime: 6 * 3600 * 1000,
    retry: false,
  });
  const plugin = list.data?.find((p) => p.id === id);
  const page = plugin?.manifest?.pages[index];

  useEffect(() => {
    const send = (m: object) => frame.current?.contentWindow?.postMessage({ vespera: 1, ...m }, "*");
    const context = () =>
      send({
        type: "context",
        context: {
          lang,
          dark: document.documentElement.classList.contains("dark"),
          accent: getComputedStyle(document.documentElement).getPropertyValue("--accent").trim(),
          plugin: id,
          origin: window.location.origin,
        },
      });
    const onMessage = async (e: MessageEvent) => {
      // Only this frame, and only the shapes below.
      if (!frame.current || e.source !== frame.current.contentWindow) return;
      const m = e.data;
      if (!m || m.vespera !== 1) return;
      if (m.type === "ready") context();
      else if (m.type === "resize" && typeof m.height === "number") setHeight(Math.min(Math.max(120, Math.ceil(m.height)), 20000));
      else if (m.type === "copy" && typeof m.text === "string") {
        const ok = await copyText(m.text.slice(0, 20000));
        toast(ok ? t("Copied") : t("Copy failed"), ok ? undefined : "bad");
      }
      else if (m.type === "request" && typeof m.path === "string") {
        // Its own routes, nothing else: no way up or out of /api/plugin/<id>/.
        if (!m.path.startsWith("/") || m.path.includes("..") || m.path.includes("\\") || m.path.startsWith("//")) {
          send({ type: "response", id: m.id, error: "bad path" });
          return;
        }
        try {
          const method = typeof m.method === "string" ? m.method.toUpperCase() : "GET";
          const res = await fetch(`/api/plugin/${id}${m.path}`, {
            method,
            credentials: "same-origin",
            headers: typeof m.body === "string" ? { "content-type": "application/json" } : undefined,
            body: typeof m.body === "string" && method !== "GET" && method !== "HEAD" ? m.body : undefined,
          });
          send({ type: "response", id: m.id, status: res.status, body: await res.text() });
        } catch (err) {
          send({ type: "response", id: m.id, error: err instanceof Error ? err.message : String(err) });
        }
      }
    };
    window.addEventListener("message", onMessage);
    window.addEventListener("vespera-theme", context);
    context();
    return () => {
      window.removeEventListener("message", onMessage);
      window.removeEventListener("vespera-theme", context);
    };
  }, [id, lang, t, toast]);

  if (list.data && (!plugin?.running || !page)) return <Navigate to={adminPath("plugins")} replace />;
  if (!page || !token.data)
    return (
      <div className="flex justify-center py-20">
        <Spinner />
      </div>
    );
  return (
    <>
      <PageHeader title={localText(page.title, lang)} sub={localText(plugin?.manifest?.name, lang)} />
      <Card className="overflow-hidden p-4">
        <iframe
          ref={frame}
          title={localText(page.title, lang)}
          src={`/api/plugin/${id}/ui/~${token.data.token}/${page.file.replace(/^ui\//, "")}`}
          sandbox="allow-scripts allow-forms allow-popups"
          className="block w-full border-0 bg-transparent"
          style={{ height, colorScheme: "normal" }}
        />
      </Card>
    </>
  );
}
