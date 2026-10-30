import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { ArrowRightLeft, Check, ChevronDown, Database, DatabaseZap, Dices, HardDrive, Loader2, Lock, PlugZap, RefreshCw, X } from "lucide-react";
import {
  api,
  ApiError,
  type Retention,
  type StorageCfg,
  type StorageInfo,
  type StorageJob,
  type StorageStats,
  type StorageTestCode,
  type StorageTestResult,
} from "../../lib/api";
import { bytes, dateTime, duration } from "../../lib/format";
import { useI18n } from "../../lib/i18n";
import {
  Badge,
  Bar,
  Button,
  Card,
  CardHeader,
  Code,
  CopyButton,
  Field,
  IconButton,
  Input,
  Modal,
  Select,
  Switch,
  Tabs,
  Textarea,
  cx,
  errorText,
  useConfirm,
  useToast,
} from "../../components/ui";

// ---------------------------------------------------------------------------
// retention
// ---------------------------------------------------------------------------

export const RETENTION_PRESETS: { id: string; label: string; hint: string; value: Retention }[] = [
  {
    id: "light",
    label: "Light",
    hint: "Smallest database: 1 day of minute data, 90 days of hourly data, 2 years of daily data.",
    value: {
      metrics_1m: 1,
      metrics_5m: 3,
      metrics_15m: 7,
      metrics_1h: 90,
      metrics_1d: 730,
      ping_raw: 3,
      ping_15m: 7,
      ping_hourly: 90,
      ssh: 30,
      traffic: 400,
      audit: 90,
    },
  },
  {
    id: "standard",
    label: "Standard",
    hint: "2 days of minute data, a week of 5-minute data, a month of 15-minute data, 400 days of hourly data, 5 years of daily data.",
    value: {
      metrics_1m: 2,
      metrics_5m: 7,
      metrics_15m: 31,
      metrics_1h: 400,
      metrics_1d: 1825,
      ping_raw: 7,
      ping_15m: 31,
      ping_hourly: 400,
      ssh: 180,
      traffic: 800,
      audit: 180,
    },
  },
  {
    id: "long",
    label: "Long-term",
    hint: "A week of minute data, a month of 5-minute data, 3 months of 15-minute data, 2 years of hourly data, 10 years of daily data.",
    value: {
      metrics_1m: 7,
      metrics_5m: 30,
      metrics_15m: 90,
      metrics_1h: 730,
      metrics_1d: 3650,
      ping_raw: 14,
      ping_15m: 90,
      ping_hourly: 730,
      ssh: 365,
      traffic: 1100,
      audit: 365,
    },
  },
];

interface RetentionField {
  key: keyof Retention;
  label: string;
  max: number;
  min?: number;
  /** A rollup tier that can be turned off (kept 0 days). */
  optional?: boolean;
}

const RETENTION_GROUPS: { title: string; fields: RetentionField[] }[] = [
  {
    title: "CPU / memory / network",
    fields: [
      { key: "metrics_1m", label: "Per minute", max: 30 },
      { key: "metrics_5m", label: "Per 5 minutes", max: 90, optional: true },
      { key: "metrics_15m", label: "Per 15 minutes", max: 365, optional: true },
      { key: "metrics_1h", label: "Per hour", max: 3650, optional: true },
      { key: "metrics_1d", label: "Per day", max: 3650, optional: true },
    ],
  },
  {
    title: "Latency",
    fields: [
      { key: "ping_raw", label: "Every probe", max: 90 },
      { key: "ping_15m", label: "15-minute averages", max: 365, optional: true },
      { key: "ping_hourly", label: "Hourly averages", max: 3650, optional: true },
    ],
  },
  {
    title: "Other",
    fields: [
      { key: "ssh", label: "SSH logins and failed attempts", max: 3650 },
      { key: "traffic", label: "Daily traffic totals", max: 3650, min: 62 },
      { key: "audit", label: "Audit log", max: 3650 },
    ],
  },
];

const RETENTION_FIELDS = RETENTION_GROUPS.flatMap((g) => g.fields);

const same = (a: Retention, b: Retention) => RETENTION_FIELDS.every((f) => a[f.key] === b[f.key]);

/** The preset matching `r`, if any. */
export function presetOf(r: Retention) {
  return RETENTION_PRESETS.find((p) => same(p.value, r));
}

export function RetentionEditor({ value, onChange }: { value: Retention; onChange: (r: Retention) => void }) {
  const { t } = useI18n();
  const preset = presetOf(value);
  const [custom, setCustom] = useState(!preset);
  const fallback = RETENTION_PRESETS[1].value;
  return (
    <div className="space-y-3">
      <div className="grid gap-2 sm:grid-cols-3">
        {RETENTION_PRESETS.map((p) => (
          <OptionCard key={p.id} active={preset?.id === p.id} onClick={() => onChange(p.value)} title={t(p.label)}>
            {t(p.hint)}
          </OptionCard>
        ))}
      </div>
      <button
        type="button"
        onClick={() => setCustom(!custom)}
        className="inline-flex items-center gap-1 text-xs font-medium text-muted hover:text-fg"
      >
        <motion.span animate={{ rotate: custom ? 180 : 0 }} className="inline-flex">
          <ChevronDown className="size-3.5" />
        </motion.span>
        {preset ? t("Customize each item") : t("Custom")}
      </button>
      <AnimatePresence initial={false}>
        {custom && (
          <motion.div
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={{ duration: 0.2 }}
            className="overflow-hidden"
          >
            <div className="space-y-4 pt-1">
              {RETENTION_GROUPS.map((g) => (
                <div key={g.title}>
                  <div className="mb-2 text-xs font-medium text-fg">{t(g.title)}</div>
                  <div className="grid gap-x-4 gap-y-2.5 sm:grid-cols-2">
                    {g.fields.map((f) => {
                      const off = f.optional && value[f.key] === 0;
                      return (
                        <div key={f.key} className="flex items-center justify-between gap-3 text-xs">
                          <span className={cx("text-muted", off && "line-through opacity-60")}>{t(f.label)}</span>
                          <span className="flex shrink-0 items-center gap-2">
                            {f.optional && (
                              <Switch
                                checked={!off}
                                onChange={(on) => onChange({ ...value, [f.key]: on ? fallback[f.key] : 0 })}
                              />
                            )}
                            <Input
                              type="number"
                              min={f.min ?? 1}
                              max={f.max}
                              disabled={off}
                              value={off ? "" : value[f.key]}
                              placeholder={t("Off")}
                              onChange={(e) => onChange({ ...value, [f.key]: Math.max(f.optional ? 0 : 1, Math.floor(Number(e.target.value) || 0)) })}
                              className="h-8 w-20 text-right font-mono text-xs"
                            />
                            <span className="w-4 text-faint">{t("d")}</span>
                          </span>
                        </div>
                      );
                    })}
                  </div>
                </div>
              ))}
              <p className="text-xs text-faint">
                {t("Charts read the coarsest kept resolution that still covers their time range. Daily data is built from the coarsest resolution kept for at least 2 days.")}
              </p>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

// ---------------------------------------------------------------------------
// storage picker
// ---------------------------------------------------------------------------

export function OptionCard({
  active,
  onClick,
  title,
  icon,
  children,
  disabled,
}: {
  active: boolean;
  onClick: () => void;
  title: React.ReactNode;
  icon?: React.ReactNode;
  children?: React.ReactNode;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      className={cx(
        "relative rounded-lg border p-3 text-left transition-[border-color,background-color,box-shadow] duration-150 disabled:cursor-not-allowed disabled:opacity-60",
        active ? "border-accent bg-accent/5 shadow-[0_0_0_3px] shadow-accent/15" : "border-line bg-panel hover:border-faint/70",
      )}
    >
      <div className="flex items-center gap-2 text-sm font-medium">
        {icon}
        {title}
        <AnimatePresence>
          {active && (
            <motion.span
              initial={{ scale: 0 }}
              animate={{ scale: 1 }}
              exit={{ scale: 0 }}
              className="ml-auto inline-flex size-4 items-center justify-center rounded-full bg-accent text-accent-fg"
            >
              <Check className="size-3" />
            </motion.span>
          )}
        </AnimatePresence>
      </div>
      {children && <div className="mt-1 text-xs leading-relaxed text-muted">{children}</div>}
    </button>
  );
}

type TestState = { state: "idle" } | { state: "testing" } | { state: "ok" } | { state: "bad"; code: StorageTestCode; error: string };

const TEST_HINTS: Record<StorageTestCode, string> = {
  invalid: "Check the address format: postgres://user:password@host:5432/database",
  unreachable: "The server could not be reached. Check the host and port, that PostgreSQL is running and that a firewall allows the connection. Inside Docker, use the service name (e.g. postgres) instead of localhost.",
  tls: "The TLS handshake failed. Try sslmode=disable for a server on a private network, or check the server's certificate.",
  auth: "The user name or password was rejected.",
  db_missing: "The server is reachable, but the database does not exist yet.",
  permission: "The user may not use this database. Grant it access or make it the owner.",
  other: "",
};

export function StoragePicker({ value, onChange }: { value: StorageCfg; onChange: (s: StorageCfg) => void }) {
  const { t } = useI18n();
  const [test, setTest] = useState<TestState>({ state: "idle" });
  const [creating, setCreating] = useState(false);
  const [pgUrl, setPgUrl] = useState(value.kind === "postgres" ? value.url : "");
  const [path, setPath] = useState(value.kind === "sqlite" ? value.path : "metrics.db");
  useEffect(() => setTest({ state: "idle" }), [value]);

  const runTest = async () => {
    setTest({ state: "testing" });
    try {
      const r = await api.post<StorageTestResult>("/api/admin/storage/test", { storage: value });
      setTest(r.ok ? { state: "ok" } : { state: "bad", code: r.code, error: r.error });
    } catch (e) {
      setTest({ state: "bad", code: "other", error: errorText(e) });
    }
  };
  const createDb = async () => {
    if (value.kind !== "postgres") return;
    setCreating(true);
    try {
      await api.post("/api/admin/storage/pg/create-database", { url: value.url });
      await runTest();
    } catch (e) {
      setTest({ state: "bad", code: "other", error: errorText(e) });
    } finally {
      setCreating(false);
    }
  };
  const setPg = (url: string) => {
    setPgUrl(url);
    onChange({ kind: "postgres", url });
  };

  return (
    <div className="space-y-3">
      <div className="grid gap-2 sm:grid-cols-2">
        <OptionCard
          active={value.kind === "sqlite"}
          onClick={() => onChange({ kind: "sqlite", path })}
          title={t("Built-in SQLite")}
          icon={<HardDrive className="size-4 text-muted" />}
        >
          {t("A file in the data directory. Nothing to set up; fine for dozens of nodes.")}
        </OptionCard>
        <OptionCard
          active={value.kind === "postgres"}
          onClick={() => onChange({ kind: "postgres", url: pgUrl })}
          title="PostgreSQL"
          icon={<Database className="size-4 text-muted" />}
        >
          {t("An external server. Better for many nodes or long retention.")}
        </OptionCard>
      </div>
      {/* No exit phase: the old field must not stay mounted (and focused) while animating out. */}
      <motion.div
        key={value.kind}
        initial={{ opacity: 0, y: 4 }}
        animate={{ opacity: 1, y: 0 }}
        transition={{ duration: 0.15 }}
      >
        {value.kind === "postgres" ? (
          <PgWizard url={pgUrl} onChange={setPg} />
        ) : (
          <Field label={t("File name")} hint={t("Relative to the data directory.")}>
            <Input
              value={path}
              onChange={(e) => {
                setPath(e.target.value);
                onChange({ kind: "sqlite", path: e.target.value });
              }}
              className="font-mono text-xs"
            />
          </Field>
        )}
      </motion.div>
      {value.kind === "postgres" && (
        <div className="flex flex-wrap items-center gap-2">
          <Button onClick={runTest} loading={test.state === "testing"} disabled={!pgUrl.trim()}>
            <PlugZap className="size-3.5" />
            {t("Test connection")}
          </Button>
          {test.state === "bad" && test.code === "db_missing" && (
            <Button variant="primary" onClick={createDb} loading={creating}>
              <DatabaseZap className="size-3.5" />
              {t("Create database")}
            </Button>
          )}
        </div>
      )}
      <AnimatePresence>
        {(test.state === "ok" || test.state === "bad") && (
          <motion.div
            initial={{ opacity: 0, height: 0 }}
            animate={{ opacity: 1, height: "auto" }}
            exit={{ opacity: 0, height: 0 }}
            className="overflow-hidden"
          >
            {test.state === "ok" ? (
              <p className="flex items-start gap-1.5 text-xs text-ok">
                <Check className="mt-px size-3.5 shrink-0" />
                {t("Connected")}
              </p>
            ) : (
              <div className="space-y-1 rounded-lg border border-bad/25 bg-bad/5 px-3 py-2 text-xs">
                {TEST_HINTS[test.code] && <p className="font-medium text-fg">{t(TEST_HINTS[test.code])}</p>}
                <p className="flex items-start gap-1.5 break-all text-bad">
                  <X className="mt-px size-3.5 shrink-0" />
                  {test.error}
                </p>
              </div>
            )}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

// ---------------------------------------------------------------------------
// PostgreSQL connection helper
// ---------------------------------------------------------------------------

interface PgParts {
  host: string;
  port: string;
  user: string;
  password: string;
  database: string;
  sslmode: string;
}

const PG_DEFAULTS: PgParts = { host: "", port: "5432", user: "vespera", password: "", database: "vespera", sslmode: "" };

export function randomPassword(len = 24): string {
  const chars = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
  const buf = new Uint32Array(len);
  crypto.getRandomValues(buf);
  return Array.from(buf, (n) => chars[n % chars.length]).join("");
}

export function parsePgUrl(url: string): PgParts | null {
  try {
    const u = new URL(url.trim());
    if (u.protocol !== "postgres:" && u.protocol !== "postgresql:") return null;
    return {
      host: decodeURIComponent(u.hostname),
      port: u.port || "5432",
      user: decodeURIComponent(u.username),
      password: decodeURIComponent(u.password),
      database: decodeURIComponent(u.pathname.replace(/^\//, "")),
      sslmode: u.searchParams.get("sslmode") ?? "",
    };
  } catch {
    return null;
  }
}

export function buildPgUrl(p: PgParts): string {
  const enc = encodeURIComponent;
  const auth = p.user ? `${enc(p.user)}${p.password ? `:${enc(p.password)}` : ""}@` : "";
  const host = p.host.includes(":") && !p.host.startsWith("[") ? `[${p.host}]` : p.host;
  const port = p.port && p.port !== "5432" ? `:${p.port}` : ":5432";
  const ssl = p.sslmode ? `?sslmode=${p.sslmode}` : "";
  return `postgres://${auth}${host}${port}/${enc(p.database)}${ssl}`;
}

const sqlIdent = (s: string) => `"${s.replace(/"/g, '""')}"`;
const sqlString = (s: string) => `'${s.replace(/'/g, "''")}'`;

type PgTab = "form" | "docker" | "url";

/** Build a PostgreSQL URL from fields, a generated Docker setup, or a pasted string. */
export function PgWizard({ url, onChange }: { url: string; onChange: (url: string) => void }) {
  const { t } = useI18n();
  const [tab, setTab] = useState<PgTab>(url ? "url" : "form");
  return (
    <div className="space-y-3 rounded-lg border border-line bg-panel-2/60 p-3.5">
      <Tabs
        value={tab}
        onChange={setTab}
        items={[
          { value: "form", label: t("Existing server") },
          { value: "docker", label: t("Deploy with Docker") },
          { value: "url", label: t("Connection URL") },
        ]}
        className="max-w-full overflow-x-auto"
      />
      {tab === "form" && <PgForm url={url} onChange={onChange} />}
      {tab === "docker" && <PgDocker onChange={onChange} />}
      {tab === "url" && (
        <Field label={t("Connection URL")} hint={t("The database must exist; tables are created automatically.")}>
          <Input
            value={url}
            placeholder="postgres://user:password@host:5432/vespera"
            onChange={(e) => onChange(e.target.value)}
            className="min-w-0 font-mono text-xs"
            autoComplete="off"
            spellCheck={false}
          />
        </Field>
      )}
    </div>
  );
}

function PgForm({ url, onChange }: { url: string; onChange: (url: string) => void }) {
  const { t } = useI18n();
  const [p, setP] = useState<PgParts>(() => parsePgUrl(url) ?? PG_DEFAULTS);
  const update = (patch: Partial<PgParts>) => {
    const next = { ...p, ...patch };
    setP(next);
    onChange(next.host ? buildPgUrl(next) : "");
  };
  const sql = `CREATE USER ${sqlIdent(p.user || "vespera")} WITH PASSWORD ${sqlString(p.password || "change-me")};\nCREATE DATABASE ${sqlIdent(p.database || "vespera")} OWNER ${sqlIdent(p.user || "vespera")};`;
  return (
    <div className="space-y-3">
      <div className="grid gap-3 sm:grid-cols-6">
        <Field label={t("Host")} className="sm:col-span-4">
          <Input value={p.host} placeholder="db.example.com" onChange={(e) => update({ host: e.target.value.trim() })} className="font-mono text-xs" />
        </Field>
        <Field label={t("Port")} className="sm:col-span-2">
          <Input value={p.port} inputMode="numeric" onChange={(e) => update({ port: e.target.value.replace(/\D/g, "") })} className="font-mono text-xs" />
        </Field>
        <Field label={t("User")} className="sm:col-span-3">
          <Input value={p.user} onChange={(e) => update({ user: e.target.value.trim() })} className="font-mono text-xs" autoComplete="off" />
        </Field>
        <Field label={t("Password")} className="sm:col-span-3">
          <div className="flex gap-2">
            <Input
              value={p.password}
              onChange={(e) => update({ password: e.target.value })}
              className="min-w-0 font-mono text-xs"
              autoComplete="new-password"
              spellCheck={false}
            />
            <IconButton title={t("Generate")} onClick={() => update({ password: randomPassword() })} className="size-9 shrink-0 border border-line">
              <Dices className="size-4" />
            </IconButton>
          </div>
        </Field>
        <Field label={t("Database")} className="sm:col-span-3">
          <Input value={p.database} onChange={(e) => update({ database: e.target.value.trim() })} className="font-mono text-xs" />
        </Field>
        <Field label="SSL" className="sm:col-span-3">
          <Select value={p.sslmode} onChange={(e) => update({ sslmode: e.target.value })}>
            <option value="">{t("Default (prefer)")}</option>
            <option value="disable">disable</option>
            <option value="require">require</option>
            <option value="verify-full">verify-full</option>
          </Select>
        </Field>
      </div>
      {p.host && (
        <div className="space-y-1">
          <div className="text-xs font-medium text-muted">{t("Generated URL")}</div>
          <div className="flex items-center gap-2 rounded-md border border-line bg-panel px-2.5 py-1.5">
            <code className="min-w-0 flex-1 truncate font-mono text-xs">{buildPgUrl({ ...p, password: p.password ? "••••" : "" })}</code>
            <CopyButton text={buildPgUrl(p)} />
          </div>
        </div>
      )}
      <details className="group text-xs">
        <summary className="inline-flex cursor-pointer items-center gap-1 font-medium text-muted select-none hover:text-fg">
          <ChevronDown className="size-3.5 transition-transform group-open:rotate-180" />
          {t("No user or database yet? Run this as a PostgreSQL superuser")}
        </summary>
        <div className="relative mt-2">
          <Code>{sql}</Code>
          <div className="absolute top-2 right-2">
            <CopyButton text={sql} />
          </div>
        </div>
      </details>
    </div>
  );
}

/** Image choices for the Docker setup; the first is the default. */
const PG_IMAGES = [
  { value: "postgres:17", label: "postgres:17 (stable, recommended)" },
  { value: "postgres:18", label: "postgres:18" },
  { value: "postgres:17-alpine", label: "postgres:17-alpine (smaller image)" },
  { value: "postgres:16", label: "postgres:16" },
];

/** Where the image keeps its data: PostgreSQL 18+ images expect the parent directory to be mounted. */
function pgDataPath(image: string): string {
  const major = Number(/:(\d+)/.exec(image)?.[1] ?? 0);
  return major >= 18 ? "/var/lib/postgresql" : "/var/lib/postgresql/data";
}

/** Credentials and port as written in an (edited) compose file or docker run command. */
function pgFromConfig(text: string): Partial<PgParts> {
  const env = (k: string) => new RegExp(`POSTGRES_${k}\\s*[:=]\\s*["']?([^"'\\s\\\\]+)`).exec(text)?.[1];
  const out: Partial<PgParts> = {};
  const user = env("USER");
  const password = env("PASSWORD");
  const database = env("DB");
  const port = /-p\s+(?:[\d.]+:)?(\d+):5432/.exec(text)?.[1];
  if (user) out.user = user;
  if (password) out.password = password;
  if (database) out.database = database;
  if (port) out.port = port;
  return out;
}

function PgDocker({ onChange }: { onChange: (url: string) => void }) {
  const { t } = useI18n();
  const [mode, setMode] = useState<"compose" | "run">("compose");
  const [preset, setPreset] = useState(PG_IMAGES[0].value);
  const [customImage, setCustomImage] = useState("");
  const [user, setUser] = useState("vespera");
  const [database, setDatabase] = useState("vespera");
  const [password, setPassword] = useState(() => randomPassword());
  const [dir, setDir] = useState("./postgres");
  const [volume, setVolume] = useState("vespera-pg");
  const [container, setContainer] = useState("vespera-postgres");
  const [host, setHost] = useState("127.0.0.1");
  const [port, setPort] = useState("5432");
  /** The config as edited by hand; null while it follows the fields. */
  const [edited, setEdited] = useState<string | null>(null);
  const image = preset === "custom" ? customImage.trim() || "postgres:17" : preset;
  const data = pgDataPath(image);
  const field = <T,>(set: (v: T) => void) => (v: T) => {
    set(v);
    setEdited(null);
  };

  const compose = `services:
  vespera:
    # ... keep your existing settings, and add:
    depends_on:
      postgres:
        condition: service_healthy

  postgres:
    image: ${image}
    container_name: ${container}
    restart: unless-stopped
    environment:
      POSTGRES_USER: ${user}
      POSTGRES_PASSWORD: ${password}
      POSTGRES_DB: ${database}
    volumes:
      - ${dir}:${data}
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U ${user} -d ${database}"]
      interval: 5s
      timeout: 5s
      retries: 10`;
  const run = `docker run -d --name ${container} --restart unless-stopped \\
  -e POSTGRES_USER=${user} -e POSTGRES_PASSWORD=${password} -e POSTGRES_DB=${database} \\
  -p ${host === "127.0.0.1" ? "127.0.0.1:" : ""}${port}:5432 -v ${volume}:${data} \\
  ${image}`;
  const generated = mode === "compose" ? compose : run;
  const text = edited ?? generated;

  const parts: PgParts = {
    ...PG_DEFAULTS,
    user,
    password,
    database,
    host: mode === "compose" ? "postgres" : host,
    port: mode === "compose" ? "5432" : port,
    sslmode: "disable",
    ...(edited ? pgFromConfig(edited) : {}),
  };
  if (mode === "compose") parts.port = "5432";
  const url = buildPgUrl(parts);
  useEffect(() => onChange(url), [url]); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <div className="space-y-3 text-xs">
      <div className="grid gap-2 sm:grid-cols-2">
        <OptionCard active={mode === "compose"} onClick={() => field(setMode)("compose")} title={t("Same docker-compose.yml")}>
          {t("Add a postgres service next to vespera. They talk over the compose network; nothing is exposed.")}
        </OptionCard>
        <OptionCard active={mode === "run"} onClick={() => field(setMode)("run")} title={t("Separate container")}>
          {t("Start PostgreSQL with docker run, for a panel that is not in the same compose file.")}
        </OptionCard>
      </div>

      <div className="grid gap-3 sm:grid-cols-2">
        <Field label={t("Image")} hint={t("PostgreSQL 17 is the mature stable release. Data from one major version cannot be opened by another without an upgrade.")}>
          <Select value={preset} onChange={(e) => field(setPreset)(e.target.value)} className="font-mono text-xs">
            {PG_IMAGES.map((i) => (
              <option key={i.value} value={i.value}>
                {t(i.label)}
              </option>
            ))}
            <option value="custom">{t("Custom image…")}</option>
          </Select>
        </Field>
        {preset === "custom" ? (
          <Field label={t("Custom image")}>
            <Input value={customImage} placeholder="postgres:17.6" onChange={(e) => field(setCustomImage)(e.target.value)} className="font-mono text-xs" />
          </Field>
        ) : (
          <Field label={t("Container name")}>
            <Input value={container} onChange={(e) => field(setContainer)(e.target.value.trim() || "vespera-postgres")} className="font-mono text-xs" />
          </Field>
        )}
        <Field label={t("User")}>
          <Input value={user} onChange={(e) => field(setUser)(e.target.value.trim() || "vespera")} className="font-mono text-xs" />
        </Field>
        <Field label={t("Database")}>
          <Input value={database} onChange={(e) => field(setDatabase)(e.target.value.trim() || "vespera")} className="font-mono text-xs" />
        </Field>
        <Field label={t("Password")}>
          <div className="flex gap-2">
            <Input value={password} onChange={(e) => field(setPassword)(e.target.value.trim())} className="min-w-0 font-mono text-xs" />
            <Button size="sm" variant="ghost" className="h-9 shrink-0" onClick={() => field(setPassword)(randomPassword())} title={t("Regenerate")}>
              <Dices className="size-3.5" />
            </Button>
          </div>
        </Field>
        <Field label={mode === "compose" ? t("Data directory") : t("Data volume")} hint={mode === "compose" ? t("Relative to docker-compose.yml.") : undefined}>
          {mode === "compose" ? (
            <Input value={dir} onChange={(e) => field(setDir)(e.target.value.trim() || "./postgres")} className="font-mono text-xs" />
          ) : (
            <Input value={volume} onChange={(e) => field(setVolume)(e.target.value.trim() || "vespera-pg")} className="font-mono text-xs" />
          )}
        </Field>
        {mode === "run" && (
          <>
            <Field label={t("Address the panel uses to reach it")} hint={t("127.0.0.1 when the panel runs directly on this host; otherwise this server's address.")}>
              <Input value={host} onChange={(e) => field(setHost)(e.target.value.trim() || "127.0.0.1")} className="font-mono text-xs" />
            </Field>
            <Field label={t("Host port")}>
              <Input value={port} inputMode="numeric" onChange={(e) => field(setPort)(e.target.value.replace(/\D/g, "") || "5432")} className="font-mono text-xs" />
            </Field>
          </>
        )}
      </div>

      <ol className="list-decimal space-y-2 pl-4 text-muted">
        <li>
          <div className="flex items-center justify-between gap-2">
            <span>{mode === "compose" ? t("Merge this into docker-compose.yml (you can edit it here):") : t("Run this on the server (you can edit it here):")}</span>
            {edited !== null && (
              <Button size="sm" variant="ghost" onClick={() => setEdited(null)}>
                <RefreshCw className="size-3.5" />
                {t("Reset to generated")}
              </Button>
            )}
          </div>
          <div className="relative mt-1.5">
            <Textarea
              value={text}
              spellCheck={false}
              rows={mode === "compose" ? 20 : 5}
              onChange={(e) => setEdited(e.target.value === generated ? null : e.target.value)}
              className="font-mono text-xs leading-relaxed"
            />
            <div className="absolute top-2 right-2">
              <CopyButton text={text} />
            </div>
          </div>
          {edited !== null && <p className="mt-1 text-faint">{t("Edited by hand. User, password, database and port for the connection URL are read from it.")}</p>}
        </li>
        <li>
          {mode === "compose" ? (
            <>
              {t("Apply it:")} <code className="font-mono text-fg">docker compose up -d</code>
            </>
          ) : (
            t("Wait a few seconds for PostgreSQL to start.")
          )}
        </li>
        <li>{t("The connection URL below is already filled in. Test the connection, then continue.")}</li>
      </ol>
      <div className="flex items-center gap-2 rounded-md border border-line bg-panel px-2.5 py-1.5">
        <code className="min-w-0 flex-1 truncate font-mono">{parts.password ? url.replace(encodeURIComponent(parts.password), "••••") : url}</code>
        <CopyButton text={url} />
      </div>
    </div>
  );
}

export function describeStorage(s: StorageCfg): string {
  return s.kind === "sqlite" ? `SQLite · ${s.path}` : `PostgreSQL · ${s.url.replace(/^postgres(ql)?:\/\//, "")}`;
}

export function LockedNote() {
  const { t } = useI18n();
  return (
    <p className="flex items-start gap-1.5 rounded-lg border border-line bg-panel-2 px-3 py-2 text-xs text-muted">
      <Lock className="mt-px size-3.5 shrink-0" />
      {t("Set by the VESPERA_DATABASE_URL environment variable. Remove it to choose here.")}
    </p>
  );
}

// ---------------------------------------------------------------------------
// settings: change / migrate the monitoring store
// ---------------------------------------------------------------------------

const TABLE_LABELS: Record<string, string> = {
  metrics: "CPU / memory / network",
  traffic_daily: "Daily traffic totals",
  ping_records: "Latency, every probe",
  ping_15m: "Latency, 15-minute averages",
  ping_hourly: "Latency, hourly averages",
  ssh_events: "SSH logins",
  ssh_fail_stats: "SSH failed attempts",
};

/** Settings → Database: both stores, changing / migrating the monitoring store, history. */
export function StorageOverview() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const confirm = useConfirm();
  const info = useQuery({ queryKey: ["storage"], queryFn: () => api.get<StorageInfo>("/api/admin/storage") });
  const stats = useQuery({ queryKey: ["storage-stats"], queryFn: () => api.get<StorageStats>("/api/admin/storage/stats") });
  const running = info.data?.job.state === "running";
  const job = useQuery({
    queryKey: ["storage-job"],
    queryFn: () => api.get<StorageJob>("/api/admin/storage/status"),
    refetchInterval: (q) => (q.state.data?.state === "running" || running ? 700 : false),
  });
  const [open, setOpen] = useState(false);
  const [target, setTarget] = useState<StorageCfg>({ kind: "postgres", url: "" });
  const [mode, setMode] = useState<"migrate" | "fresh">("migrate");
  const [busy, setBusy] = useState(false);

  // Refresh everything once a running job finishes.
  const state = job.data?.state;
  useEffect(() => {
    if (state === "done" || state === "failed") {
      qc.invalidateQueries({ queryKey: ["storage"] });
      qc.invalidateQueries({ queryKey: ["storage-stats"] });
      qc.invalidateQueries({ queryKey: ["system"] });
    }
  }, [state, qc]);

  const openWith = (cfg: StorageCfg, m: "migrate" | "fresh") => {
    setTarget(cfg);
    setMode(m);
    setOpen(true);
  };

  const submit = async (wipe = false) => {
    setBusy(true);
    try {
      await api.post("/api/admin/storage/switch", { storage: target, mode, wipe });
      setOpen(false);
      await qc.invalidateQueries({ queryKey: ["storage-job"] });
      await qc.invalidateQueries({ queryKey: ["storage"] });
    } catch (e) {
      if (e instanceof ApiError && e.status === 409) {
        const ok = await confirm({
          title: t("The target database is not empty"),
          body: `${e.message}. ${t("Delete the monitoring data in the target database and continue?")}`,
          confirmText: t("Clear and continue"),
          danger: true,
        });
        if (ok) return submit(true);
      } else {
        toast(errorText(e), "bad");
      }
    } finally {
      setBusy(false);
    }
  };

  const j = job.data;
  const showJob = j && j.state !== "idle" && Date.now() / 1000 - (j.finished_at || Date.now() / 1000) < 600;
  const cur = info.data?.storage;
  const st = stats.data;
  const history = info.data?.history ?? [];
  return (
    <>
      <Card>
        <CardHeader title={t("Databases")} sub={t("Users, nodes, rules and settings always stay in the local SQLite file vespera.db.")} />
        <div className="grid gap-3 p-5 sm:grid-cols-2">
          <StoreTile
            icon={<HardDrive className="size-4" />}
            title={t("Metadata")}
            kind="SQLite"
            where={st?.meta_path ?? "vespera.db"}
            size={st?.meta_size}
          />
          <StoreTile
            icon={<Database className="size-4" />}
            title={t("Monitoring data")}
            kind={cur ? (cur.kind === "postgres" ? "PostgreSQL" : "SQLite") : "…"}
            where={cur ? describeStorage(cur).replace(/^(SQLite|PostgreSQL) · /, "") : "…"}
            size={st ? (st.mon_is_meta ? undefined : st.mon_size) : undefined}
            note={st?.mon_is_meta ? t("Shares vespera.db (installed before beta.3)") : undefined}
            accent
          />
        </div>
        <div className="space-y-3 border-t border-line px-5 py-4">
          {info.data?.locked ? (
            <LockedNote />
          ) : (
            cur && (
              <div className="flex flex-wrap items-center gap-2">
                {cur.kind === "sqlite" ? (
                  <Button variant="primary" disabled={running} onClick={() => openWith({ kind: "postgres", url: "" }, "migrate")}>
                    <ArrowRightLeft className="size-3.5" />
                    {t("Migrate to PostgreSQL")}
                  </Button>
                ) : (
                  <Button variant="primary" disabled={running} onClick={() => openWith({ kind: "sqlite", path: "metrics.db" }, "migrate")}>
                    <ArrowRightLeft className="size-3.5" />
                    {t("Migrate to SQLite")}
                  </Button>
                )}
                <Button disabled={running} onClick={() => openWith(cur.kind === "sqlite" ? { kind: "postgres", url: "" } : { kind: "sqlite", path: "metrics.db" }, "fresh")}>
                  {t("Change database")}
                </Button>
                <span className="text-xs text-faint">{t("Recording pauses while copying; nothing is lost.")}</span>
              </div>
            )
          )}
          <AnimatePresence>
            {showJob && j && (
              <motion.div
                initial={{ opacity: 0, height: 0 }}
                animate={{ opacity: 1, height: "auto" }}
                exit={{ opacity: 0, height: 0 }}
                className="overflow-hidden"
              >
                <JobProgress job={j} />
              </motion.div>
            )}
          </AnimatePresence>
        </div>
      </Card>

      <Card className="overflow-x-auto">
        <CardHeader
          title={t("Monitoring tables")}
          right={
            <Button size="sm" variant="ghost" loading={stats.isFetching} onClick={() => stats.refetch()}>
              <RefreshCw className="size-3.5" />
              {t("Refresh")}
            </Button>
          }
        />
        <table className="w-full text-sm">
          <tbody className="num">
            {(st?.tables ?? []).map((tb) => (
              <tr key={tb.name} className="border-b border-line last:border-0">
                <td className="px-5 py-2 text-xs text-muted">{t(TABLE_LABELS[tb.name] ?? tb.name)}</td>
                <td className="px-3 font-mono text-xs text-faint">{tb.name}</td>
                <td className="px-5 text-right text-xs">{tb.rows.toLocaleString()}</td>
              </tr>
            ))}
            {!st && (
              <tr>
                <td className="px-5 py-3 text-xs text-faint">{stats.isError ? errorText(stats.error) : t("Counting…")}</td>
              </tr>
            )}
          </tbody>
        </table>
      </Card>

      {history.length > 0 && (
        <Card className="overflow-x-auto">
          <CardHeader title={t("Migration history")} />
          <table className="w-full min-w-[560px] text-sm">
            <tbody>
              {history.map((h) => (
                <tr key={h.started_at} className="border-b border-line align-top last:border-0">
                  <td className="num px-5 py-2.5 text-xs whitespace-nowrap text-muted">{dateTime(h.started_at)}</td>
                  <td className="px-3 py-2.5">
                    <Badge tone={h.ok ? "ok" : "bad"}>{h.mode === "migrate" ? t("Migrate") : t("Start fresh")}</Badge>
                  </td>
                  <td className="px-3 py-2.5 text-xs">
                    <div className="font-mono text-faint">{h.from}</div>
                    <div className="font-mono">→ {h.to}</div>
                    {h.error && <div className="mt-1 break-all text-bad">{h.error}</div>}
                  </td>
                  <td className="num px-5 py-2.5 text-right text-xs whitespace-nowrap text-muted">
                    {h.mode === "migrate" && h.ok && <div>{t("{n} rows", { n: h.rows.toLocaleString() })}</div>}
                    <div className="text-faint">{duration(Math.max(0, h.finished_at - h.started_at))}</div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </Card>
      )}

      <Modal
        open={open}
        onClose={() => setOpen(false)}
        title={t("Change monitoring database")}
        wide
        footer={
          <>
            <Button onClick={() => setOpen(false)}>{t("Cancel")}</Button>
            <Button variant="primary" loading={busy} onClick={() => submit()}>
              {mode === "migrate" ? t("Start migration") : t("Switch")}
            </Button>
          </>
        }
      >
        <div className="space-y-5">
          <StoragePicker value={target} onChange={setTarget} />
          <div className="space-y-2">
            <div className="text-xs font-medium text-muted">{t("Existing data")}</div>
            <div className="grid gap-2 sm:grid-cols-2">
              <OptionCard active={mode === "migrate"} onClick={() => setMode("migrate")} title={t("Migrate")}>
                {t("Copy all history to the new database. Recording pauses while copying; nothing is lost.")}
              </OptionCard>
              <OptionCard active={mode === "fresh"} onClick={() => setMode("fresh")} title={t("Start fresh")}>
                {t("Use the new database as it is. Current history stays in the old database.")}
              </OptionCard>
            </div>
          </div>
        </div>
      </Modal>
    </>
  );
}

function StoreTile({
  icon,
  title,
  kind,
  where,
  size,
  note,
  accent,
}: {
  icon: React.ReactNode;
  title: string;
  kind: string;
  where: string;
  size?: number;
  note?: string;
  accent?: boolean;
}) {
  return (
    <div className={cx("rounded-lg border p-3.5", accent ? "border-accent/30 bg-accent/5" : "border-line bg-panel-2")}>
      <div className="flex items-center gap-2 text-xs text-muted">
        <span className={accent ? "text-accent" : "text-faint"}>{icon}</span>
        {title}
        {size != null && <span className="num ml-auto">{bytes(size)}</span>}
      </div>
      <div className="mt-1.5 text-base font-semibold tracking-tight">{kind}</div>
      <div className="mt-0.5 truncate font-mono text-[11px] text-faint" title={where}>
        {where}
      </div>
      {note && <div className="mt-1 text-[11px] text-faint">{note}</div>}
    </div>
  );
}

function JobProgress({ job }: { job: StorageJob }) {
  const { t } = useI18n();
  const p = job.total > 0 ? (job.copied / job.total) * 100 : job.state === "done" ? 100 : 0;
  return (
    <div
      className={cx(
        "rounded-lg border px-3.5 py-3 text-xs",
        job.state === "failed" ? "border-bad/30 bg-bad/5" : job.state === "done" ? "border-ok/25 bg-ok/5" : "border-line",
      )}
    >
      <div className="mb-2 flex items-center gap-1.5 font-medium">
        {job.state === "running" && <Loader2 className="size-3.5 animate-spin text-accent" />}
        {job.state === "done" && <Check className="size-3.5 text-ok" />}
        {job.state === "failed" && <X className="size-3.5 text-bad" />}
        {job.state === "running"
          ? job.table
            ? t("Copying {table}…", { table: job.table })
            : t("Preparing…")
          : job.state === "done"
            ? t("Monitoring database changed")
            : t("Migration failed")}
        {job.total > 0 && (
          <span className="num ml-auto font-normal text-muted">
            {job.copied.toLocaleString()} / {job.total.toLocaleString()}
          </span>
        )}
      </div>
      {job.state !== "failed" && <Bar value={p} />}
      {job.error && <p className="mt-1 break-all text-bad">{job.error}</p>}
    </div>
  );
}
