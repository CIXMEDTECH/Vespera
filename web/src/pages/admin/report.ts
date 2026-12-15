import { date, dateTime, duration } from "../../lib/format";
import type { useI18n } from "../../lib/i18n";

type Translate = ReturnType<typeof useI18n>["t"];
export type MetricKey = "cpu" | "mem" | "swap" | "disk" | "load1" | "net_rx" | "net_tx" | "tcp" | "udp" | "procs";
export interface Metric {
  avg: number;
  p95: number;
  peak: number;
  covered_s: number;
  trend: (number | null)[];
}

export interface Report {
  from: number;
  to: number;
  maintenance: boolean;
  node: {
    name: string;
    group: string;
    region: string | null;
    online: boolean;
    last_seen: number | null;
    created_at: number;
    os: string;
    kernel: string;
    arch: string;
    virtualization: string;
    cpu_name: string;
    cpu_cores: number;
    mem_total: number;
    disk_total: number;
    swap_total: number;
    agent_version: string;
    update: string | null;
    current: (Record<MetricKey, number> & { uptime: number }) | null;
    cycle: { since: number; rx: number; tx: number; used: number; limit: number; type: string };
    expired_at: number | null;
    auto_renew: boolean;
    price: number;
    currency: string;
    billing_cycle: number;
  };
  metrics: Partial<Record<MetricKey, Metric>>;
  uptime: {
    from: number;
    percent: number | null;
    down_s: number;
    outages: number;
    planned: number;
    recent: { from: number; to: number | null; planned: boolean }[];
  };
  probes: { id: number; name: string; kind: string; ok: number; total: number; avg_ms: number | null }[];
  traffic: { from: number; to: number; days: number; rx: number; tx: number };
  ssh: { logins: number; passwords: number; last_login: number | null; failures: number };
  alerts: { total: number; muted: number; failed: number; last: number | null };
  retention: { ssh: number; alerts: number };
}

export interface Finding {
  severity: "urgent" | "review" | "info";
  evidence: string;
  action: string;
}

export function loss(p: Report["probes"][number]) {
  return p.total ? 100 * (p.total - p.ok) / p.total : null;
}

export function percent(value: number | null, decimals = 1) {
  if (value == null) return "–";
  const displayed = value.toFixed(decimals);
  if (value > 0 && Number(displayed) === 0) return `<${(10 ** -decimals).toFixed(decimals)}%`;
  if (value < 100 && Number(displayed) === 100) return `>${(100 - 10 ** -decimals).toFixed(decimals)}%`;
  return `${displayed}%`;
}

/** Fixed review criteria, independent of the user's notification rules. No score for missing data. */
export function findings(d: Report, t: Translate): Finding[] {
  const { node: n, uptime, metrics, ssh, alerts } = d;
  const result: Finding[] = [];
  const add = (severity: Finding["severity"], evidence: string, action: string) => result.push({ severity, evidence, action });
  if (!n.last_seen) {
    add("info", t("No agent report yet"), t("Check the agent connection and generate a new report after the first samples arrive."));
  } else if (!n.online && !d.maintenance) {
    add("urgent", t("Offline · last report {time}", { time: dateTime(n.last_seen) }), t("Check the host, network and agent service."));
  } else if (uptime.down_s > 0) {
    add("review", t("Unplanned downtime: {time}", { time: duration(uptime.down_s) }), t("Compare the incident times with deployments and provider notices."));
  }
  if (n.current && n.disk_total > 0) {
    const disk = 100 * n.current.disk / n.disk_total;
    if (disk >= 85) add(disk >= 95 ? "urgent" : "review", t("Disk usage now: {value}", { value: percent(disk) }), t("Review log retention and free space before the next large write."));
  }
  // One short spike on a newly added node is not evidence of sustained pressure.
  const cpu = metrics.cpu;
  if (cpu && cpu.covered_s >= 3600 && cpu.p95 >= 85) {
    add("review", `CPU P95 · ${percent(cpu.p95)}`, t("Compare CPU peaks with scheduled jobs and spread out overlapping work."));
  }
  const mem = metrics.mem;
  if (mem && mem.covered_s >= 3600 && n.mem_total > 0 && mem.p95 >= n.mem_total * 0.9) {
    add("review", t("Memory P95: {value} of current capacity", { value: percent(100 * mem.p95 / n.mem_total) }), t("Check memory growth and swap usage during busy periods."));
  }
  const worst = d.probes.filter((p) => p.total >= 3).sort((a, b) => (loss(b) ?? 0) - (loss(a) ?? 0))[0];
  if (worst && (loss(worst) ?? 0) >= 5) {
    add(worst.ok === 0 ? "urgent" : "review", t("{task}: {lost} of {total} probes lost", { task: worst.name, lost: worst.total - worst.ok, total: worst.total }), t("Compare this task with other routes and check the destination’s availability."));
  }
  const c = n.cycle;
  if (c.limit > 0 && c.used >= c.limit * 0.8) {
    add(c.used >= c.limit ? "urgent" : "review", t("Traffic quota used: {value}", { value: percent(100 * c.used / c.limit) }), t("Check the provider’s usage figure and next reset date."));
  }
  if (n.expired_at && !n.auto_renew && n.expired_at <= d.to + 7 * 86400) {
    add(n.expired_at <= d.to ? "urgent" : "review", `${t("Expiry date")} · ${date(n.expired_at)}`, t("Confirm renewal with the provider and update the expiry date."));
  }
  if (ssh.passwords > 0 || ssh.failures >= 100) {
    add("review", t("SSH: {n} password logins, {f} failed attempts", { n: ssh.passwords, f: ssh.failures }), t("Review the login records and confirm that the login methods match your policy."));
  }
  if (alerts.failed > 0) {
    add("review", t("Notifications with delivery errors: {n}", { n: alerts.failed }), t("Check the notification channels and send a test message."));
  }
  if (n.update) add("info", `Agent · ${n.agent_version} → ${n.update}`, t("Schedule an agent update from the node list."));
  const coverage = (cpu?.covered_s ?? 0) / (d.to - d.from);
  if (n.last_seen && coverage < 0.8) {
    add("info", t("CPU history covers {value} of the period", { value: percent(coverage * 100) }), t("Check when monitoring started, gaps in reporting and retention settings."));
  }
  const order = { urgent: 0, review: 1, info: 2 };
  return result.sort((a, b) => order[a.severity] - order[b.severity]);
}
