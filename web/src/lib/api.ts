export class ApiError extends Error {
  status: number;
  data: Record<string, unknown>;
  constructor(status: number, message: string, data: Record<string, unknown>) {
    super(message);
    this.status = status;
    this.data = data;
  }
}

function parseBody(text: string): unknown {
  try {
    return text ? JSON.parse(text) : null;
  } catch {
    return text;
  }
}

function failure(res: Response, data: unknown): ApiError {
  const obj = (data && typeof data === "object" ? data : {}) as Record<string, unknown>;
  return new ApiError(res.status, String(obj.error ?? res.statusText), obj);
}

async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await fetch(path, {
    method,
    credentials: "same-origin",
    headers: body !== undefined ? { "content-type": "application/json" } : undefined,
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
  const data = parseBody(await res.text());
  if (!res.ok) throw failure(res, data);
  return data as T;
}

/** POST to a server-sent events endpoint; resolves when the stream ends. */
async function stream<T>(path: string, body: unknown, onEvent: (event: T) => void, signal?: AbortSignal): Promise<void> {
  const res = await fetch(path, {
    method: "POST",
    credentials: "same-origin",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
    signal,
  });
  if (!res.ok) throw failure(res, parseBody(await res.text()));
  const reader = res.body!.pipeThrough(new TextDecoderStream()).getReader();
  let buffer = "";
  for (;;) {
    const { done, value } = await reader.read();
    if (done) return;
    buffer += value;
    const events = buffer.split("\n\n");
    buffer = events.pop() ?? "";
    for (const event of events) {
      const data = event
        .split("\n")
        .filter((line) => line.startsWith("data:"))
        .map((line) => line.slice(5).trim())
        .join("");
      if (data) onEvent(JSON.parse(data) as T);
    }
  }
}

export const api = {
  get: <T>(p: string) => request<T>("GET", p),
  post: <T>(p: string, body: unknown = {}) => request<T>("POST", p, body),
  put: <T>(p: string, body: unknown) => request<T>("PUT", p, body),
  del: <T>(p: string) => request<T>("DELETE", p),
  stream,
};

/** Color scheme for visitors without a saved choice. */
export type ColorMode = "auto" | "light" | "dark";

/** `/api/public/visitor`: the caller's own address and what is known about it. */
export interface VisitorInfo {
  ip: string;
  country: string | null;
  country_name: string | null;
  region: string | null;
  city: string | null;
  asn: string | null;
  org: string | null;
}

export interface SiteInfo {
  /** The home page may show visitors their own address. */
  visitor_info?: boolean;
  site_name: string;
  site_description: string;
  version: string;
  private_site: boolean;
  strict_private: boolean;
  show_billing: boolean;
  show_traffic: boolean;
  default_view: "cards" | "table";
  logo_version: number;
  geoip_attribution: boolean;
  /** Data sources the footer must credit. */
  geoip_credits: { name: string; url: string }[];
  /** Summary items shown on the home page by default. */
  home_cards: HomeCard[];
  offline_position: "last" | "first" | "keep";
  card_ping_chart: boolean;
  card_chart: CardChart;
  card_ping_test_public: boolean;
  card_metrics: CardMetric[];
  card_spark: CardSpark;
  theme: string;
  color_mode: ColorMode;
  bg_light: string;
  bg_dark: string;
  bg_blur: number;
  bg_overlay: number;
  /** Days of metric history kept. */
  history_days: number;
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
  /** Billing fields are absent when hidden from guests. */
  price?: number;
  currency?: string;
  billing_cycle?: number;
  expired_at?: number | null;
  /** Traffic quota fields are absent when hidden from guests. */
  traffic_limit?: number;
  traffic_limit_type?: string;
  traffic_reset_day?: number;
  traffic_reset?: TrafficReset;
  has_ipv4: boolean;
  has_ipv6: boolean;
  ipv4?: string;
  ipv6?: string;
  region: string | null;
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
  traffic_reset: TrafficReset;
  traffic_reset_days: number;
  traffic_persist: boolean;
  /** Traffic in the current period. */
  cycle_rx: number;
  cycle_tx: number;
  /** When the current period started (unix seconds; 0 before the first report). */
  period_at: number;
  region: string | null;
  can_upgrade: boolean;
  upgrade_available: boolean;
  upgrade: { version: string; ok: boolean | null; message: string; at: number } | null;
  online: boolean;
  last_seen: number | null;
  created_at: number;
}

export interface AgentReleaseInfo {
  latest: { version: string; tag: string; prerelease: boolean; published_at: string } | null;
  channel: "beta" | "stable";
  auto_update: boolean;
  checked_at: number;
  error: string | null;
  outdated: number;
  repo: string;
}

export type HomeCard = "time" | "online" | "regions" | "traffic" | "speed";
export const HOME_CARDS: HomeCard[] = ["time", "online", "regions", "traffic", "speed"];

/** What a node card can show, in display order: usage bars, the trend line, then detail rows. */
/** What the chart button on node cards can open. */
export const CARD_CHARTS = ["ping", "cpu", "mem", "net", "load", "conns", "disk"] as const;
export type CardChart = (typeof CARD_CHARTS)[number];

export const CARD_BARS = ["cpu", "mem", "disk", "swap"] as const;
export const CARD_ROWS = ["net", "traffic", "load", "uptime", "conns", "procs"] as const;
export type CardMetric = (typeof CARD_BARS)[number] | "spark" | (typeof CARD_ROWS)[number];
export const CARD_METRICS_DEFAULT: CardMetric[] = ["cpu", "mem", "disk", "spark", "net", "traffic", "load", "uptime"];
/** What the trend line on a node card plots. */
export const CARD_SPARKS = ["cpu", "mem", "disk", "net", "load"] as const;
export type CardSpark = (typeof CARD_SPARKS)[number];

export type TrafficReset = "none" | "monthly" | "days";

export type GeoProvider = "dbip" | "maxmind" | "ipapi" | "geojs" | "ipinfo";

export interface GeoStatus {
  enabled: boolean;
  provider: GeoProvider;
  loaded: boolean;
  /** Offline database in use. */
  source: string;
  database_type: string;
  build_epoch: number;
  cached: number;
  error: string | null;
}

export interface GeoInfo {
  country: string | null;
  country_name: string | null;
  region: string | null;
  city: string | null;
  asn: string | null;
  org: string | null;
  source: string;
}

export interface GeoTestResult {
  ok: boolean;
  info: GeoInfo | null;
  raw: unknown;
  ms: number;
  error: string | null;
  not_public: boolean;
}

/** A plain string or one per language (`{ zh, en }`). */
export type LocalText = string | Record<string, string>;

/** Pick the text for `lang`, falling back to English, then to any language. */
export function localText(text: LocalText | null | undefined, lang: string): string {
  if (!text) return "";
  if (typeof text === "string") return text;
  return text[lang] ?? text[lang === "zh" ? "zh-CN" : lang] ?? text.en ?? Object.values(text)[0] ?? "";
}

export interface ThemeConfigItem {
  key: string;
  /** `title` starts a group of the items after it. */
  type: "string" | "number" | "switch" | "select" | "textarea" | "color" | "title" | "channels" | "nodes" | "list";
  name: LocalText;
  help?: LocalText | null;
  default: unknown;
  options: (string | { value: string; label?: string })[];
  /** For `list` (plugins): the fields of one entry. */
  fields?: ThemeConfigItem[];
}

export interface PluginManifest {
  id: string;
  name: LocalText;
  description: LocalText;
  author: string;
  version: string;
  url: string;
  icon: string;
  permissions: string[];
  http: string[];
  public_routes: string[];
  limits: { memory_mb: number; timeout_ms: number };
  configuration: ThemeConfigItem[];
  pages: { file: string; title: LocalText; icon: string }[];
}

export interface PluginInfo {
  id: string;
  version: string;
  /** `null` when the files are missing or broken; see `last_error`. */
  manifest: PluginManifest | null;
  enabled: boolean;
  running: boolean;
  /** Its files are gone (e.g. it used to come with the panel): install it again from the market. */
  missing: boolean;
  last_error: string;
  /** What enabling the plugin approves; sent back with the request. */
  approval_hash: string;
  needs_approval: boolean;
  stats: { memory: number; dropped_events: number } | null;
}

/** One plugin of the market's catalog, with what is installed of it. */
export interface MarketPlugin {
  id: string;
  name: LocalText;
  description: LocalText;
  author: LocalText;
  category: string;
  icon: string;
  version: string;
  vespera: string;
  url: string;
  download: string;
  sha256: string;
  size: number | null;
  permissions: string[];
  /** Installed version, if any. */
  installed: string | null;
  update: boolean;
  /** Why this panel cannot run it, when it cannot. */
  incompatible: string | null;
}

export interface MarketListing {
  url: string;
  default_url: string;
  updated_at: string | null;
  fetched_at: number;
  error: string | null;
  skipped: number;
  plugins: MarketPlugin[];
}

export interface ThemeManifest {
  name: string;
  short: string;
  version: string;
  author: string;
  description: string;
  preview: string | null;
  /** Sidebar label of the theme's settings page. */
  menu_name?: LocalText | null;
  configuration: ThemeConfigItem[];
  active: boolean;
  /** A skin of the built-in UI; cannot be deleted. */
  builtin: boolean;
}

export interface ThemeList {
  active: string;
  themes: ThemeManifest[];
}

export interface MetricSeries {
  res: number;
  ts: number[];
  cpu: (number | null)[];
  cpu_max: (number | null)[];
  mem: (number | null)[];
  swap: (number | null)[];
  disk: (number | null)[];
  net_rx: (number | null)[];
  net_tx: (number | null)[];
  load1: (number | null)[];
  tcp: (number | null)[];
  udp: (number | null)[];
  procs: (number | null)[];
}

export interface PingResponse {
  bucket: number;
  tasks: { id: number; name: string; kind: string; interval_s: number }[];
  ts: number[];
  series: Record<string, { avg: (number | null)[]; loss: (number | null)[] }>;
  /** The last probe of each task; `rtt_ms` is null when it got no answer. */
  latest: Record<string, { ts: number; rtt_ms: number | null }>;
}

/** One line of a latency test: a node, or a task of a node. */
export interface PingTestRow {
  id: number;
  name: string;
  status: "pending" | "ok" | "failed" | "offline" | "unsupported" | "timeout";
  rtt_ms?: number;
}

export type PingTestEvent =
  | { type: "plan"; rows: { id: number; name: string }[] }
  | { type: "result"; id: number; status: PingTestRow["status"]; rtt_ms?: number };

export interface PingOverview {
  tasks: { id: number; name: string; kind: string; interval_s: number }[];
  nodes: {
    uuid: string;
    name: string;
    region: string | null;
    online: boolean;
    cells: Record<string, { latest?: { ts: number; rtt_ms: number | null }; avg_ms: number | null; loss: number | null }>;
  }[];
}

export interface StatusPageConfig {
  id: number;
  slug: string;
  title: string;
  description: string;
  node_ids: number[];
  task_ids: number[];
  show_latency: boolean;
  enabled: boolean;
}

export interface StatusNode {
  name: string;
  region: string | null;
  status: "up" | "down" | "maintenance";
  uptime_24h: number | null;
  uptime_30d: number | null;
  uptime_90d: number | null;
  days: { ts: number; uptime: number | null; down_s: number; planned: boolean }[];
  pings: { task: string; rtt_ms: number | null; loss: number | null }[];
}

export interface StatusPageData {
  site_name: string;
  title: string;
  description: string;
  updated_at: number;
  overall: "ok" | "partial" | "down" | "maintenance";
  nodes: StatusNode[];
  incidents: { node: string; started_at: number; ended_at: number | null; maintenance: boolean }[];
  maintenance: { name: string; starts_at: number; ends_at: number }[];
}

/** A node whose notifications are recorded but not sent. */
export interface Mute {
  node_id: number;
  node_name: string | null;
  /** Unix seconds; `null` until it is lifted by hand. */
  until: number | null;
}

export interface MaintenanceWindow {
  id: number;
  name: string;
  all_nodes: boolean;
  node_ids: number[];
  starts_at: number;
  ends_at: number;
}

export interface Passkey {
  id: string;
  name: string;
  rp_id: string;
  created_at: number;
  last_used: number | null;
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
  kind: "telegram" | "webhook" | "smtp" | "bark";
  config: Record<string, unknown>;
  enabled: boolean;
}

export interface Rule {
  id: number;
  name: string;
  kind: "offline" | "load" | "ping" | "expiry" | "traffic" | "ssh_login" | "ssh_bruteforce" | "admin_login";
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
  country: string | null;
}

export interface SshFails {
  bucket: number;
  total: number;
  series: { ts: number; count: number }[];
  top_ips: { ip: string; count: number; country: string | null }[];
  by_node: { node_id: number; node_name: string | null; count: number }[];
}

/** `/api/admin/system`: this build and whether a newer release is out. */
export interface SystemInfo {
  version: string;
  git_sha: string;
  build_time: string;
  db_kind: string;
  db_size: number;
  meta_size: number;
  nodes: number;
  online: number;
  uptime_s: number;
  admin_path: string;
  /** `VESPERA_ADMIN_PATH` is set, so the setting cannot change it. */
  admin_path_locked: boolean;
  update: { latest: string | null; url: string; has_update: boolean; checked_at: number; error: string | null };
}

export interface Settings {
  site_name: string;
  site_description: string;
  panel_url: string;
  install_mirror: string;
  plugin_market_url: string;
  custom_head: string;
  custom_body: string;
  /** `#rrggbb`, or empty for the theme's own. */
  accent_light: string;
  accent_dark: string;
  bg_color_light: string;
  bg_color_dark: string;
  color_mode: ColorMode;
  bg_light: string;
  bg_dark: string;
  bg_blur: number;
  bg_overlay: number;
  font_family: string;
  radius: "none" | "small" | "default" | "large";
  private_site: boolean;
  strict_private: boolean;
  public_show_ip: boolean;
  show_billing: boolean;
  show_traffic: boolean;
  visitor_info: boolean;
  default_view: "cards" | "table";
  geoip_enabled: boolean;
  geoip_provider: GeoProvider;
  geoip_fallback: boolean;
  geoip_maxmind_account: string;
  /** Stored secrets come back masked; sending the mask keeps them. */
  geoip_maxmind_key: string;
  geoip_ipapi_key: string;
  geoip_ipinfo_token: string;
  home_cards: HomeCard[];
  offline_position: "last" | "first" | "keep";
  card_ping_chart: boolean;
  card_chart: CardChart;
  card_ping_test_public: boolean;
  session_ttl_hours: number;
  session_max: number;
  card_metrics: CardMetric[];
  card_spark: CardSpark;
  agent_auto_update: boolean;
  agent_channel: "beta" | "stable";
  update_check: boolean;
  /** First path segment of the admin UI, without slashes. */
  admin_path: string;
  active_theme: string;
  retention: Retention;
}

/** Days each kind of data is kept. */
/** How long monitoring data is kept. */
export interface Retention {
  /** Minutes 1-minute buckets (and raw latency probes) are kept. */
  bucket_1m_minutes: number;
  bucket_5m_minutes: number;
  bucket_1h_hours: number;
  /** Days the daily buckets of each metric are kept; 0 stops keeping it. */
  metric_days: Record<string, number>;
  ssh: number;
  traffic: number;
  audit: number;
}

export type StorageCfg = { kind: "sqlite"; path: string } | { kind: "postgres"; url: string };

export interface StorageJob {
  state: "idle" | "running" | "done" | "failed";
  table: string;
  copied: number;
  total: number;
  error: string | null;
  started_at: number;
  finished_at: number;
  mode: "migrate" | "fresh" | "";
  from: string;
  to: string;
}

export interface StorageHistoryEntry {
  started_at: number;
  finished_at: number;
  mode: "migrate" | "fresh";
  from: string;
  to: string;
  ok: boolean;
  rows: number;
  error: string | null;
}

export interface StorageStats {
  meta_path: string;
  meta_size: number;
  mon_kind: "sqlite" | "postgres";
  mon_size: number;
  /** Monitoring tables live in the metadata file (pre-beta.3 installs). */
  mon_is_meta: boolean;
  tables: { name: string; rows: number }[];
}

export type StorageTestCode = "invalid" | "unreachable" | "tls" | "auth" | "db_missing" | "permission" | "other";

export type StorageTestResult = { ok: true; kind: string } | { ok: false; code: StorageTestCode; error: string };

export interface StorageInfo {
  /** Current monitoring store (PostgreSQL password hidden). */
  storage: StorageCfg;
  /** Set by VESPERA_DATABASE_URL; read-only in the UI. */
  locked: boolean;
  kind: "sqlite" | "postgres";
  job: StorageJob;
  /** Most recent changes, newest first (absent from the setup endpoint). */
  history?: StorageHistoryEntry[];
}

export interface SetupInfo extends StorageInfo {
  done: boolean;
  retention: Retention;
  site_name: string;
  panel_url: string;
  private_site: boolean;
  strict_private: boolean;
}

export interface Me {
  id: number;
  username: string;
  totp_enabled: boolean;
  /** Where the admin UI is, e.g. `/admin`. */
  admin_path: string;
}
