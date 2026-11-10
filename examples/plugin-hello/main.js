// A plugin is one script. It runs once when the plugin starts and registers what it
// wants to be called for; `vespera` is everything it can ask of the panel.
const v = require("vespera");

v.log.info(`hello ${v.plugin.version} starting`);

// Every minute, in the server's time zone: "minute hour day month weekday".
v.cron("* * * * *", async (t) => {
  await v.storage.set("last_tick", t.ts);
});

// Needs the "events" permission.
v.on("node.offline", async (e) => {
  const cfg = await v.config.get();
  if (!cfg.count_offline) return;
  const n = ((await v.storage.get("offline")) || 0) + 1;
  await v.storage.set("offline", n);
  v.log.info(`${e.node} went offline (${n} so far)`);
});

// Routes live under /api/plugin/hello/. They need an admin session unless listed
// under "public_routes" in the manifest.
v.route("GET", "/summary", async () => {
  const [cfg, nodes, offline] = await Promise.all([v.config.get(), v.nodes.list(), v.storage.get("offline")]);
  const online = nodes.filter((n) => n.online).length;
  return { greeting: cfg.greeting, nodes: nodes.length, online, offline_events: offline || 0 };
});

v.route("POST", "/reset", async () => {
  await v.storage.delete("offline");
  return { ok: true };
});

// Open to anyone: answer with nothing private.
v.route("GET", "/ping", (req) => ({ pong: true, admin: req.admin }));
