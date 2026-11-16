// Billing calendar: when each node renews or expires, and what a month costs.
// The page asks for a month at a time; the same dates go out as an iCalendar feed
// behind a secret address, for calendar apps that cannot sign in.
const v = require("vespera");

// ---- days: plain calendar dates in the server's time zone ---------------------
const DAY = 86400000;
const pad = (n) => String(n).padStart(2, "0");
const day = (y, m, d) => new Date(Date.UTC(y, m - 1, d));
const iso = (d) => `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())}`;
/** The local date a timestamp falls on. */
function dateOf(ts, offsetMin) {
  const d = new Date((ts + offsetMin * 60) * 1000);
  return day(d.getUTCFullYear(), d.getUTCMonth() + 1, d.getUTCDate());
}

/** Nodes with a date, as the calendar needs them. */
async function billed() {
  const now = v.time.now();
  const nodes = await v.nodes.list();
  return nodes
    .filter((n) => n.expired_at > 0)
    .map((n) => ({
      id: n.id,
      name: n.name,
      price: n.price > 0 ? n.price : 0,
      currency: (n.currency || "").trim(),
      cycle: n.billing_cycle > 0 ? n.billing_cycle : 0,
      // A node that renews on its own is paid for again every cycle.
      renews: !!n.auto_renew && n.billing_cycle > 0,
      due: dateOf(n.expired_at, now.offset_min),
    }));
}

/** The days in [from, to] on which a node is due: its date, and for one that renews every cycle from it. */
function dueDays(n, from, to) {
  if (!n.renews) return n.due >= from && n.due <= to ? [n.due] : [];
  const step = n.cycle * DAY;
  // The first due day at or after `from`, counting cycles back or forth from the known one.
  let t = n.due.getTime() + Math.ceil((from.getTime() - n.due.getTime()) / step) * step;
  const out = [];
  for (; t <= to.getTime() && out.length < 400; t += step) out.push(new Date(t));
  return out;
}

function addTo(totals, n) {
  if (n.price > 0) totals[n.currency] = Math.round(((totals[n.currency] || 0) + n.price) * 100) / 100;
}

/** One month: what is due on each day, and what it adds up to per currency. */
function month(nodes, y, m) {
  const from = day(y, m, 1);
  const to = new Date(day(y, m + 1, 1).getTime() - DAY);
  const days = {};
  const totals = {};
  let count = 0;
  for (const n of nodes) {
    for (const d of dueDays(n, from, to)) {
      (days[iso(d)] = days[iso(d)] || []).push({ id: n.id, name: n.name, price: n.price, currency: n.currency, renews: n.renews });
      addTo(totals, n);
      count++;
    }
  }
  for (const k in days) days[k].sort((a, b) => (a.name < b.name ? -1 : 1));
  return { year: y, month: m, days, totals, count };
}

/** What the nodes cost per month on average, each price spread over its cycle. */
function monthlyAverage(nodes) {
  const totals = {};
  for (const n of nodes) {
    if (n.price > 0 && n.cycle > 0) totals[n.currency] = (totals[n.currency] || 0) + (n.price * 365.25) / 12 / n.cycle;
  }
  for (const k in totals) totals[k] = Math.round(totals[k] * 100) / 100;
  return totals;
}

function query(req) {
  const out = {};
  for (const part of (req.query || "").split("&")) {
    const [k, val] = part.split("=");
    if (k) out[decodeURIComponent(k)] = decodeURIComponent(val || "");
  }
  return out;
}

v.route("GET", "/month", async (req) => {
  const now = v.time.now();
  const q = query(req);
  const y = Math.min(Math.max(parseInt(q.year, 10) || now.year, 2000), 2100);
  const m = Math.min(Math.max(parseInt(q.month, 10) || now.month, 1), 12);
  const nodes = await billed();
  const today = day(now.year, now.month, now.day);
  const upcoming = [];
  for (const n of nodes) {
    const next = dueDays(n, today, new Date(today.getTime() + 370 * DAY))[0];
    if (next) upcoming.push({ id: n.id, name: n.name, date: iso(next), days: Math.round((next - today) / DAY), price: n.price, currency: n.currency, renews: n.renews });
  }
  upcoming.sort((a, b) => a.days - b.days || (a.name < b.name ? -1 : 1));
  // Past their date and not renewing: these need a look.
  const overdue = nodes.filter((n) => !n.renews && n.due < today).map((n) => ({ id: n.id, name: n.name, date: iso(n.due) }));
  return Object.assign(month(nodes, y, m), {
    today: iso(today),
    average: monthlyAverage(nodes),
    upcoming: upcoming.slice(0, 8),
    overdue,
    nodes: nodes.length,
  });
});

// ---- the calendar feed --------------------------------------------------------
const TOKEN = "feed_token";
const feedPath = (token) => `/api/plugin/${v.plugin.id}/feed/${token}.ics`;

v.route("GET", "/feed-link", async () => {
  const token = await v.storage.get(TOKEN);
  return { path: token ? feedPath(token) : null };
});
// A new address; whoever had the old one stops getting updates.
v.route("POST", "/feed-link", async () => {
  const token = await v.token();
  await v.storage.set(TOKEN, token);
  return { path: feedPath(token) };
});
v.route("DELETE", "/feed-link", async () => {
  await v.storage.delete(TOKEN);
  return { ok: true };
});

const text = (s) => String(s).replace(/\\/g, "\\\\").replace(/;/g, "\\;").replace(/,/g, "\\,").replace(/\r/g, "").replace(/\n/g, "\\n");
/** Byte length of one character in UTF-8, for folding lines at 75 octets. */
function octets(ch) {
  const c = ch.codePointAt(0);
  return c < 0x80 ? 1 : c < 0x800 ? 2 : c < 0x10000 ? 3 : 4;
}
function fold(line) {
  let out = "", width = 0;
  for (const ch of line) {
    const w = octets(ch);
    if (width + w > 75) {
      out += "\r\n ";
      width = 1;
    }
    out += ch;
    width += w;
  }
  return out + "\r\n";
}
const ymd = (d) => iso(d).replace(/-/g, "");

function ical(site, nodes, english, remindDays) {
  const now = v.time.now();
  const stamp = new Date(now.ts * 1000).toISOString().replace(/[-:]/g, "").slice(0, 15) + "Z";
  const lines = ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//Vespera//Billing calendar//EN", "CALSCALE:GREGORIAN", "METHOD:PUBLISH"];
  lines.push(`X-WR-CALNAME:${text(english ? `${site}: node billing` : `${site} 节点续费`)}`);
  lines.push("REFRESH-INTERVAL;VALUE=DURATION:PT12H", "X-PUBLISHED-TTL:PT12H");
  for (const n of nodes.slice().sort((a, b) => a.due - b.due || a.id - b.id)) {
    const title = english ? `${n.name} ${n.renews ? "renews" : "expires"}` : `${n.name} ${n.renews ? "续费" : "到期"}`;
    const notes = [];
    if (n.price > 0) notes.push(`${n.price} ${n.currency}`.trim() + (n.cycle ? (english ? ` / ${n.cycle} days` : ` / ${n.cycle} 天`) : ""));
    if (n.renews) notes.push(english ? "Renews automatically" : "自动续费");
    lines.push("BEGIN:VEVENT", `UID:node-${n.id}@vespera-billing`, `DTSTAMP:${stamp}`);
    lines.push(`DTSTART;VALUE=DATE:${ymd(n.due)}`, `DTEND;VALUE=DATE:${ymd(new Date(n.due.getTime() + DAY))}`);
    if (n.renews) lines.push(`RRULE:FREQ=DAILY;INTERVAL=${n.cycle}`);
    lines.push(`SUMMARY:${text(title)}`);
    if (notes.length) lines.push(`DESCRIPTION:${text(notes.join("\n"))}`);
    lines.push("TRANSP:TRANSPARENT");
    if (remindDays > 0) lines.push("BEGIN:VALARM", "ACTION:DISPLAY", `TRIGGER:-P${remindDays}D`, `DESCRIPTION:${text(title)}`, "END:VALARM");
    lines.push("END:VEVENT");
  }
  lines.push("END:VCALENDAR");
  return lines.map(fold).join("");
}

// Open to anyone who has the address: the token in it is the key.
v.route("GET", "/feed/*", async (req) => {
  const token = await v.storage.get(TOKEN);
  const given = req.path.slice("/feed/".length).replace(/\.ics$/, "");
  if (!token || given.length !== token.length) return { status: 404, body: "" };
  let diff = 0;
  for (let i = 0; i < token.length; i++) diff |= token.charCodeAt(i) ^ given.charCodeAt(i);
  if (diff !== 0) return { status: 404, body: "" };
  const [site, cfg, nodes] = [await v.site.info(), await v.config.get(), await billed()];
  const remind = Math.min(Math.max(Math.round(Number(cfg.remind_days) || 0), 0), 30);
  return {
    status: 200,
    headers: { "content-type": "text/calendar; charset=utf-8", "cache-control": "private, max-age=300", "content-disposition": 'inline; filename="vespera.ics"' },
    body: ical(site.name, nodes, query(req).lang === "en", remind),
  };
});
