export class ApiError extends Error {
  status: number;
  data: Record<string, unknown>;
  constructor(status: number, message: string, data: Record<string, unknown>) {
    super(message);
    this.status = status;
    this.data = data;
  }
}

async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await fetch(path, {
    method,
    credentials: "same-origin",
    headers: body !== undefined ? { "content-type": "application/json" } : undefined,
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
  const text = await res.text();
  let data: unknown = null;
  try {
    data = text ? JSON.parse(text) : null;
  } catch {
    data = text;
  }
  if (!res.ok) {
    const obj = (data && typeof data === "object" ? data : {}) as Record<string, unknown>;
    throw new ApiError(res.status, String(obj.error ?? res.statusText), obj);
  }
  return data as T;
}

export const api = {
  get: <T>(p: string) => request<T>("GET", p),
  post: <T>(p: string, body: unknown = {}) => request<T>("POST", p, body),
  put: <T>(p: string, body: unknown) => request<T>("PUT", p, body),
  del: <T>(p: string) => request<T>("DELETE", p),
};

export interface SiteInfo {
  site_name: string;
  site_description: string;
  version: string;
}

export interface PublicNode {
  uuid: string;
  name: string;
  group: string;
  tags: string[];
  weight: number;
  hidden: boolean;
  public_remark: string;
  cpu_name: string;
  cpu_cores: number;
  arch: string;
  os: string;
  kernel: string;
  virtualization: string;
  mem_total: number;
  swap_total: number;
  disk_total: number;
  agent_version: string;
  boot_time: number;
  price: number;
  currency: string;
  billing_cycle: number;
  expired_at: number | null;
  traffic_limit: number;
  traffic_limit_type: string;
  traffic_reset_day: number;
  has_ipv4: boolean;
  has_ipv6: boolean;
  online: boolean;
}

export interface AdminNode {
  id: number;
  uuid: string;
  token: string;
  name: string;
  group_name: string;
  tags: string[];
  weight: number;
  hidden: boolean;
  remark: string;
  public_remark: string;
  cpu_name: string;
  cpu_cores: number;
  arch: string;
  os: string;
  kernel: string;
  virtualization: string;
  mem_total: number;
  swap_total: number;
  disk_total: number;
  ipv4: string | null;
  ipv6: string | null;
  agent_version: string;
  price: number;
  currency: string;
  billing_cycle: number;
  expired_at: number | null;
  auto_renew: boolean;
  traffic_limit: number;
  traffic_limit_type: string;
  traffic_reset_day: number;
  cycle_rx: number;
  cycle_tx: number;
  online: boolean;
  last_seen: number | null;
  created_at: number;
}

export interface MetricSeries {
  res: number;
  ts: number[];
  cpu: number[];
  cpu_max: number[];
  mem: number[];
  swap: number[];
  disk: number[];
  net_rx: number[];
  net_tx: number[];
  load1: number[];
  tcp: number[];
  udp: number[];
  procs: number[];
}

export interface PingResponse {
  bucket: number;
  tasks: { id: number; name: string; kind: string; interval_s: number }[];
  ts: number[];
  series: Record<string, { avg: (number | null)[]; loss: (number | null)[] }>;
}

export interface PingTask {
  id: number;
  name: string;
  kind: "icmp" | "tcp" | "http";
  target: string;
  interval_s: number;
  all_nodes: boolean;
  node_ids: number[];
  weight: number;
}

export interface Channel {
  id: number;
  name: string;
  kind: "telegram" | "webhook" | "smtp";
  config: Record<string, unknown>;
  enabled: boolean;
}

export interface Rule {
  id: number;
  name: string;
  kind: "offline" | "load" | "expiry" | "traffic" | "ssh_login" | "ssh_bruteforce";
  params: Record<string, unknown>;
  all_nodes: boolean;
  node_ids: number[];
  channel_ids: number[];
  cooldown_s: number;
  enabled: boolean;
}

export interface SshEventRow {
  id: number;
  node_id: number;
  node_name: string;
  seq: number;
  ts: number;
  username: string;
  ip: string;
  port: number;
  method: string;
  key_fp: string | null;
}

export interface SshFails {
  bucket: number;
  total: number;
  series: { ts: number; count: number }[];
  top_ips: { ip: string; count: number }[];
  by_node: { node_id: number; node_name: string | null; count: number }[];
}

export interface Settings {
  site_name: string;
  site_description: string;
  panel_url: string;
  install_mirror: string;
  custom_head: string;
}

export interface Me {
  id: number;
  username: string;
  totp_enabled: boolean;
}
