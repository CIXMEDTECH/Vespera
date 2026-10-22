import { useState } from "react";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { KeyRound, ShieldAlert } from "lucide-react";
import { api, type AdminNode, type SshEventRow, type SshFails } from "../../lib/api";
import { dateTime } from "../../lib/format";
import { useI18n } from "../../lib/i18n";
import { Badge, Button, Card, CardHeader, Empty, Select, Spinner, Tabs } from "../../components/ui";
import { RegionFlag } from "../../components/RegionFlag";
import { PageHeader } from "./AdminLayout";

export default function Ssh() {
  const { t } = useI18n();
  const nodes = useQuery({ queryKey: ["admin-nodes"], queryFn: () => api.get<AdminNode[]>("/api/admin/nodes") });
  const [node, setNode] = useState<string>("");
  const [hours, setHours] = useState<"24" | "168" | "720">("24");

  const fails = useQuery({
    queryKey: ["ssh-fails", node, hours],
    queryFn: () => api.get<SshFails>(`/api/admin/ssh/fails?hours=${hours}${node ? `&node_id=${node}` : ""}`),
    refetchInterval: 60_000,
  });
  const events = useInfiniteQuery({
    queryKey: ["ssh-events", node],
    initialPageParam: 0,
    queryFn: ({ pageParam }) =>
      api.get<{ items: SshEventRow[]; has_more: boolean }>(
        `/api/admin/ssh/events?limit=50${node ? `&node_id=${node}` : ""}${pageParam ? `&before=${pageParam}` : ""}`,
      ),
    getNextPageParam: (last) => (last.has_more ? last.items[last.items.length - 1]?.id : undefined),
    refetchInterval: 15_000,
  });
  const rows = events.data?.pages.flatMap((p) => p.items) ?? [];
  const max = Math.max(1, ...(fails.data?.series.map((s) => s.count) ?? [1]));

  return (
    <>
      <PageHeader
        title={t("SSH logins")}
        right={
          <Select value={node} onChange={(e) => setNode(e.target.value)} className="h-8 w-48 text-xs">
            <option value="">{t("All nodes")}</option>
            {nodes.data?.map((n) => (
              <option key={n.id} value={n.id}>
                {n.name}
              </option>
            ))}
          </Select>
        }
      />

      <div className="grid gap-4 lg:grid-cols-3">
        <Card className="lg:col-span-2">
          <CardHeader
            title={
              <span className="inline-flex items-center gap-1.5">
                <ShieldAlert className="size-4 text-bad" />
                {t("Failed attempts")}
                <span className="num font-normal text-muted">· {fails.data?.total ?? 0}</span>
              </span>
            }
            sub={t("Failed attempts are aggregated per minute by the agent.")}
            right={
              <Tabs
                value={hours}
                onChange={setHours}
                items={[
                  { value: "24", label: "24h" },
                  { value: "168", label: "7d" },
                  { value: "720", label: "30d" },
                ]}
              />
            }
          />
          <div className="flex h-36 items-end gap-[2px] px-5 pt-4 pb-3">
            {(fails.data?.series ?? []).map((s) => (
              <div key={s.ts} className="group relative flex-1">
                <div
                  className="w-full rounded-t-sm bg-bad/70 transition-colors group-hover:bg-bad"
                  style={{ height: `${Math.max(s.count ? 3 : 1, (s.count / max) * 112)}px`, opacity: s.count ? 1 : 0.25 }}
                />
                <div className="pointer-events-none absolute bottom-full left-1/2 z-10 mb-1 hidden -translate-x-1/2 rounded border border-line bg-panel px-1.5 py-0.5 text-[10px] whitespace-nowrap shadow group-hover:block">
                  {dateTime(s.ts).slice(5, 16)} · {s.count}
                </div>
              </div>
            ))}
          </div>
        </Card>
        <Card>
          <CardHeader title={t("Top sources")} />
          <div className="max-h-48 divide-y divide-line overflow-y-auto">
            {(fails.data?.top_ips ?? []).length === 0 ? (
              <p className="px-5 py-6 text-center text-xs text-faint">–</p>
            ) : (
              fails.data!.top_ips.map((ip) => (
                <div key={ip.ip} className="flex items-center justify-between px-5 py-2 text-xs">
                  <span className="flex items-center gap-1.5 font-mono">
                    <RegionFlag code={ip.country} />
                    {ip.ip}
                  </span>
                  <span className="num text-muted">{ip.count}</span>
                </div>
              ))
            )}
          </div>
        </Card>
      </div>

      <Card className="mt-4 overflow-x-auto">
        <CardHeader
          title={
            <span className="inline-flex items-center gap-1.5">
              <KeyRound className="size-4 text-accent" />
              {t("Login records")}
            </span>
          }
        />
        {events.isLoading ? (
          <div className="flex justify-center py-12">
            <Spinner />
          </div>
        ) : rows.length === 0 ? (
          <Empty title={t("No SSH logins recorded yet")} />
        ) : (
          <>
            <table className="w-full min-w-[760px] text-sm">
              <thead>
                <tr className="border-b border-line text-left text-xs text-muted">
                  <th className="px-5 py-2.5 font-medium">{t("Time")}</th>
                  <th className="px-3 py-2.5 font-medium">{t("Node")}</th>
                  <th className="px-3 py-2.5 font-medium">{t("User")}</th>
                  <th className="px-3 py-2.5 font-medium">{t("Source")}</th>
                  <th className="px-3 py-2.5 font-medium">{t("Method")}</th>
                  <th className="px-5 py-2.5 font-medium">{t("Key fingerprint")}</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((e) => (
                  <tr key={e.id} className="border-b border-line last:border-0">
                    <td className="num px-5 py-2.5 text-xs whitespace-nowrap">{dateTime(e.ts)}</td>
                    <td className="px-3 text-xs">{e.node_name}</td>
                    <td className="px-3">
                      <Badge tone={e.username === "root" ? "warn" : "neutral"}>{e.username}</Badge>
                    </td>
                    <td className="px-3 font-mono text-xs">
                      <span className="mr-1.5">
                        <RegionFlag code={e.country} />
                      </span>
                      {e.ip}
                      <span className="text-faint">:{e.port}</span>
                    </td>
                    <td className="px-3 text-xs">{e.method}</td>
                    <td className="max-w-[240px] truncate px-5 font-mono text-[11px] text-muted" title={e.key_fp ?? ""}>
                      {e.key_fp ?? "–"}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            {events.hasNextPage && (
              <div className="flex justify-center border-t border-line p-3">
                <Button size="sm" loading={events.isFetchingNextPage} onClick={() => events.fetchNextPage()}>
                  {t("Load more")}
                </Button>
              </div>
            )}
          </>
        )}
      </Card>
    </>
  );
}
