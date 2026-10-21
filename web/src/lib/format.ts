const UNITS = ["B", "KB", "MB", "GB", "TB", "PB"];

export function bytes(n: number | null | undefined, digits = 1): string {
  if (n == null || !isFinite(n)) return "–";
  let v = Math.max(0, n);
  let i = 0;
  while (v >= 1024 && i < UNITS.length - 1) {
    v /= 1024;
    i++;
  }
  return `${i === 0 ? v.toFixed(0) : v.toFixed(v >= 100 ? 0 : digits)} ${UNITS[i]}`;
}

/** Bytes/s rendered as bits/s, the way people talk about bandwidth. */
export function speed(bps: number | null | undefined): string {
  if (bps == null || !isFinite(bps)) return "–";
  const bits = bps * 8;
  const u = ["bps", "Kbps", "Mbps", "Gbps", "Tbps"];
  let v = bits;
  let i = 0;
  while (v >= 1000 && i < u.length - 1) {
    v /= 1000;
    i++;
  }
  return `${v.toFixed(i === 0 ? 0 : v >= 100 ? 0 : 1)} ${u[i]}`;
}

export function pct(used: number, total: number): number {
  return total > 0 ? Math.min(100, (used / total) * 100) : 0;
}

export function duration(secs: number, short = false): string {
  const s = Math.max(0, Math.floor(secs));
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (short) {
    if (d > 0) return `${d}d`;
    if (h > 0) return `${h}h`;
    if (m > 0) return `${m}m`;
    return `${s}s`;
  }
  if (d > 0) return `${d}d ${h}h`;
  if (h > 0) return `${h}h ${m}m`;
  if (m > 0) return `${m}m`;
  return `${s}s`;
}

export function dateTime(ts: number): string {
  const d = new Date(ts * 1000);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`;
}

export function date(ts: number): string {
  return dateTime(ts).slice(0, 10);
}

export function ago(ts: number, now = Date.now() / 1000): string {
  return duration(now - ts, true);
}

export function trafficUsed(type: string, rx: number, tx: number): number {
  switch (type) {
    case "max":
      return Math.max(rx, tx);
    case "min":
      return Math.min(rx, tx);
    case "up":
      return tx;
    case "down":
      return rx;
    default:
      return rx + tx;
  }
}

export function levelColor(p: number): string {
  if (p >= 90) return "var(--bad)";
  if (p >= 70) return "var(--warn)";
  return "var(--ok)";
}

export function osIcon(os: string): string {
  const o = os.toLowerCase();
  for (const [k, v] of [
    ["ubuntu", "Ubuntu"],
    ["debian", "Debian"],
    ["centos", "CentOS"],
    ["rocky", "Rocky"],
    ["alma", "Alma"],
    ["red hat", "RHEL"],
    ["fedora", "Fedora"],
    ["alpine", "Alpine"],
    ["arch", "Arch"],
    ["openwrt", "OpenWrt"],
    ["proxmox", "Proxmox"],
    ["opensuse", "openSUSE"],
    ["amazon", "Amazon"],
    ["oracle", "Oracle"],
    ["gentoo", "Gentoo"],
    ["nixos", "NixOS"],
    ["macos", "macOS"],
  ] as const) {
    if (o.includes(k)) return v;
  }
  return os.split(" ")[0] || "Linux";
}
