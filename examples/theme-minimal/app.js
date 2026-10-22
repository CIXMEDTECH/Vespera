// Minimal Vespera theme: fetch site info, theme config and nodes, then keep a
// table up to date from the /api/ws live feed. See docs/THEME.md.
(async function () {
  const get = (p) => fetch(p, { credentials: "same-origin" }).then((r) => (r.ok ? r.json() : Promise.reject(r)));

  const info = await get("/api/public/info");
  const theme = await get("/api/public/theme");
  const cfg = theme.config || {};
  document.documentElement.style.setProperty("--accent", cfg.accent || "#e0a030");
  const title = cfg.title || info.site_name;
  document.getElementById("title").innerHTML = `<span>✦</span> ${escape(title)}`;
  document.title = title;
  if (info.geoip_attribution) {
    document.getElementById("footer").insertAdjacentHTML(
      "beforeend",
      ' · <a href="https://db-ip.com" target="_blank" rel="noopener">IP Geolocation by DB-IP</a>',
    );
  }

  let nodes = [];
  const live = {};
  const loadNodes = async () => (nodes = await get("/api/public/nodes"));
  await loadNodes();

  function escape(s) {
    return String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
  }
  function bytes(n) {
    const u = ["B", "KB", "MB", "GB", "TB"];
    let i = 0;
    while (n >= 1024 && i < u.length - 1) (n /= 1024), i++;
    return `${n.toFixed(i ? 1 : 0)} ${u[i]}`;
  }
  const speed = (b) => `${((b * 8) / 1e6).toFixed(1)} Mbps`;
  const flag = (cc) => (cc ? [...cc.toUpperCase()].map((c) => String.fromCodePoint(0x1f1e6 + c.charCodeAt(0) - 65)).join("") + " " : "");
  function uptime(s) {
    const d = Math.floor(s / 86400), h = Math.floor((s % 86400) / 3600);
    return d ? `${d}d ${h}h` : `${h}h ${Math.floor((s % 3600) / 60)}m`;
  }

  function render() {
    let list = nodes.filter((n) => cfg.show_offline !== false || live[n.uuid]?.online);
    if (cfg.sort === "name") list = [...list].sort((a, b) => a.name.localeCompare(b.name));
    if (cfg.sort === "cpu") list = [...list].sort((a, b) => (live[b.uuid]?.r?.cpu ?? -1) - (live[a.uuid]?.r?.cpu ?? -1));
    const online = nodes.filter((n) => live[n.uuid]?.online).length;
    document.getElementById("summary").textContent = `${online} / ${nodes.length} online`;
    document.getElementById("rows").innerHTML = list
      .map((n) => {
        const l = live[n.uuid];
        const r = l?.online ? l.r : null;
        if (!r) return `<tr class="off"><td><span class="dot"></span>${flag(n.region)}${escape(n.name)}</td><td colspan="4">offline</td></tr>`;
        const mem = r.mem_total ? (r.mem / r.mem_total) * 100 : 0;
        return `<tr class="on">
          <td><span class="dot"></span>${flag(n.region)}${escape(n.name)}</td>
          <td><span class="bar"><i style="width:${r.cpu}%"></i></span>${r.cpu.toFixed(0)}%</td>
          <td><span class="bar"><i style="width:${mem}%"></i></span>${bytes(r.mem)}</td>
          <td>${speed(r.tx)} / ${speed(r.rx)}</td>
          <td>${uptime(r.uptime)}</td></tr>`;
      })
      .join("");
  }

  let lastMeta = 0;
  function connect() {
    const ws = new WebSocket(`${location.protocol === "https:" ? "wss" : "ws"}://${location.host}/api/ws`);
    ws.onmessage = async (ev) => {
      const f = JSON.parse(ev.data);
      if (f.type !== "live") return;
      if (f.full) for (const k of Object.keys(live)) delete live[k];
      Object.assign(live, f.nodes);
      if (lastMeta && f.meta !== lastMeta) await loadNodes();
      lastMeta = f.meta;
      render();
    };
    ws.onclose = () => setTimeout(connect, 3000);
  }
  render();
  connect();
})().catch(() => {
  // Private site or panel unreachable: let the built-in UI handle login.
  location.href = "/login";
});
