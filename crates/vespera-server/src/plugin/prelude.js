// Runs before a plugin's entry script and builds the `vespera` module on top of the
// few native functions the host provides: __op (start an async host call), __log,
// __time (local time as JSON), __reply (answer an HTTP request) and __plugin (JSON).
(function (global) {
  "use strict";
  const op = global.__op, log = global.__log, time = global.__time, reply = global.__reply;
  const plugin = JSON.parse(global.__plugin);
  delete global.__op; delete global.__log; delete global.__time; delete global.__reply; delete global.__plugin;

  // ---- async host calls ----------------------------------------------------
  const pending = new Map();
  function call(name, args) {
    return new Promise((resolve, reject) => {
      let id;
      try {
        id = op(name, JSON.stringify(args === undefined ? null : args));
      } catch (e) {
        reject(e);
        return;
      }
      pending.set(id, [resolve, reject]);
    });
  }
  global.__resolve = function (id, ok, json) {
    const p = pending.get(id);
    if (!p) return;
    pending.delete(id);
    if (ok) p[0](json === "" ? undefined : JSON.parse(json));
    else p[1](new Error(json));
  };

  // ---- console -------------------------------------------------------------
  function text(v) {
    if (typeof v === "string") return v;
    if (v instanceof Error) return v.stack ? `${v.message}\n${v.stack}` : String(v);
    try {
      return JSON.stringify(v);
    } catch (e) {
      return String(v);
    }
  }
  const line = (level) => (...args) => log(level, args.map(text).join(" "));
  const logger = { debug: line("debug"), info: line("info"), warn: line("warn"), error: line("error") };
  global.console = { log: logger.info, debug: logger.debug, info: logger.info, warn: logger.warn, error: logger.error };

  function guard(what, fn) {
    try {
      const r = fn();
      if (r && typeof r.then === "function") r.then(undefined, (e) => logger.error(`${what}:`, e));
    } catch (e) {
      logger.error(`${what}:`, e);
    }
  }

  // ---- timers --------------------------------------------------------------
  let seq = 1;
  const timers = new Map(); // id -> { at, every, fn }
  function timer(fn, ms, every) {
    if (typeof fn !== "function") throw new TypeError("a timer needs a function");
    ms = Math.max(every ? 10 : 0, Number(ms) || 0);
    const id = seq++;
    timers.set(id, { at: Date.now() + ms, every: every ? ms : 0, fn });
    return id;
  }
  global.setTimeout = (fn, ms) => timer(fn, ms, false);
  global.setInterval = (fn, ms) => timer(fn, ms, true);
  global.clearTimeout = global.clearInterval = (id) => void timers.delete(id);

  // ---- cron: "minute hour day-of-month month day-of-week", in the server's time zone
  const crons = [];
  const RANGES = [[0, 59], [0, 23], [1, 31], [1, 12], [0, 6]];
  function field(spec, [lo, hi]) {
    const set = new Set();
    for (const part of spec.split(",")) {
      const [range, stepText] = part.split("/");
      const step = stepText === undefined ? 1 : Number(stepText);
      let from, to;
      if (range === "*") [from, to] = [lo, hi];
      else if (range.includes("-")) [from, to] = range.split("-").map(Number);
      else from = to = Number(range);
      if (hi === 6 && from === 7) from = 0;
      if (hi === 6 && to === 7) to = from === 0 ? 0 : 6;
      if (!(Number.isInteger(from) && Number.isInteger(to) && Number.isInteger(step)) || step < 1 || from < lo || to > hi || from > to)
        throw new Error(`bad cron field "${spec}"`);
      for (let v = from; v <= to; v += step) set.add(v);
    }
    return set;
  }
  function cron(expr, fn) {
    if (typeof fn !== "function") throw new TypeError("cron needs a function");
    const parts = String(expr).trim().split(/\s+/);
    if (parts.length !== 5) throw new Error("a cron expression has five fields: minute hour day month weekday");
    crons.push({ fields: parts.map((p, i) => field(p, RANGES[i])), fn, expr });
  }
  let lastMinute = Math.floor(Date.now() / 60000);
  function runCrons() {
    const minute = Math.floor(Date.now() / 60000);
    if (minute === lastMinute || crons.length === 0) {
      lastMinute = minute;
      return;
    }
    lastMinute = minute;
    const t = JSON.parse(time());
    const now = [t.minute, t.hour, t.day, t.month, t.weekday % 7];
    for (const c of crons) {
      if (c.fields.every((f, i) => f.has(now[i]))) guard(`cron "${c.expr}"`, () => c.fn(t));
    }
  }

  /** Run what is due; returns the milliseconds until the host should call again. */
  global.__tick = function () {
    const now = Date.now();
    for (const [id, t] of [...timers]) {
      if (t.at > now || !timers.has(id)) continue;
      if (t.every) t.at = now + t.every;
      else timers.delete(id);
      guard("timer", t.fn);
    }
    runCrons();
    let wait = crons.length ? 60000 - (Date.now() % 60000) + 20 : 3600000;
    for (const t of timers.values()) wait = Math.min(wait, Math.max(1, t.at - Date.now()));
    return wait;
  };

  // ---- events and HTTP routes ------------------------------------------------
  const listeners = new Map();
  const routes = [];
  function on(name, fn) {
    if (typeof fn !== "function") throw new TypeError("on() needs a function");
    if (!listeners.has(name)) listeners.set(name, []);
    listeners.get(name).push(fn);
  }
  function route(method, path, fn) {
    if (typeof fn !== "function") throw new TypeError("route() needs a function");
    if (typeof path !== "string" || !path.startsWith("/")) throw new Error("a route path starts with /");
    routes.push({ method: String(method).toUpperCase(), path, fn });
  }
  function match(method, path) {
    for (const r of routes) {
      if (r.method !== "ANY" && r.method !== method) continue;
      if (r.path === path) return r;
      if (r.path.endsWith("/*") && (path + "/").startsWith(r.path.slice(0, -1))) return r;
    }
    return null;
  }
  // Streams a route answered with: id -> the function that draws the next picture.
  const streams = new Map();
  let streamSeq = 0;
  function respond(rid, r) {
    // `{ stream: () => svg, interval }`: a live picture, drawn again and again.
    if (r && typeof r === "object" && typeof r.stream === "function") {
      const id = ++streamSeq;
      streams.set(id, r.stream);
      const { stream, ...rest } = r;
      return reply(rid, JSON.stringify(Object.assign({ status: 200 }, rest, { stream: id })));
    }
    // `{ image: svg, format }`: one picture, made by the panel.
    if (r && typeof r === "object" && typeof r.image === "string" && typeof r.status !== "number") r = Object.assign({ status: 200 }, r);
    if (r === undefined || r === null) r = { status: 204 };
    else if (typeof r === "string") r = { status: 200, body: r };
    // Only an object with a numeric `status` describes a response ({status, headers,
    // body | json}); anything else is the JSON to answer with.
    else if (typeof r !== "object" || typeof r.status !== "number") r = { status: 200, json: r };
    reply(rid, JSON.stringify(r));
  }
  global.__dispatch = function (kind, json) {
    const m = JSON.parse(json);
    if (kind === "event") {
      for (const fn of listeners.get(m.name) || []) guard(`on("${m.name}")`, () => fn(m.payload));
      return;
    }
    if (kind === "frame") {
      const draw = streams.get(m.stream);
      if (!draw) return reply(m.rid, JSON.stringify({ error: "the stream is gone" }));
      const fail = (e) => reply(m.rid, JSON.stringify({ error: String((e && e.message) || e) }));
      try {
        Promise.resolve(draw()).then((svg) => reply(m.rid, JSON.stringify({ svg: String(svg) })), fail);
      } catch (e) {
        fail(e);
      }
      return;
    }
    if (kind === "close") return void streams.delete(m.stream);
    const r = match(m.method, m.path);
    if (!r) return reply(m.rid, JSON.stringify({ status: 404, json: { error: "not found" } }));
    const req = m;
    req.json = () => JSON.parse(req.body || "null");
    try {
      Promise.resolve(r.fn(req)).then(
        (out) => respond(m.rid, out),
        (e) => {
          logger.error(`${m.method} ${m.path}:`, e);
          reply(m.rid, JSON.stringify({ status: 500, json: { error: String((e && e.message) || e) } }));
        },
      );
    } catch (e) {
      logger.error(`${m.method} ${m.path}:`, e);
      reply(m.rid, JSON.stringify({ status: 500, json: { error: String((e && e.message) || e) } }));
    }
  };

  // ---- the module ------------------------------------------------------------
  const vespera = {
    plugin,
    log: logger,
    on,
    route,
    cron,
    config: { get: () => call("config.get") },
    storage: {
      get: (key) => call("storage.get", { key }),
      set: (key, value) => call("storage.set", { key, value }),
      delete: (key) => call("storage.delete", { key }),
      keys: (prefix) => call("storage.keys", { prefix: prefix || "" }),
    },
    time: { now: () => JSON.parse(time()) },
    site: { info: () => call("site.info") },
    token: () => call("util.token"),
    nodes: {
      list: () => call("nodes.list"),
      live: (id) => call("nodes.live", { id }),
      uptime: (days) => call("nodes.uptime", { days }),
    },
    status: { pages: () => call("status.pages") },
    traffic: { between: (from, to) => call("traffic.between", { from, to }) },
    notify: { channels: () => call("notify.channels"), send: (message) => call("notify.send", message) },
    http: { fetch: (url, options) => call("http.fetch", Object.assign({ url }, options || {})) },
  };
  Object.freeze(vespera);
  global.vespera = vespera;
  global.require = function (name) {
    if (name === "vespera") return vespera;
    throw new Error(`cannot require "${name}": plugins are one script; bundle what you need into it`);
  };
  global.module = { exports: {} };
  global.exports = global.module.exports;
})(globalThis);
