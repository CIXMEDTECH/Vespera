// Loaded by a plugin's page as `_sdk.js`. The page runs in a sandboxed frame with an
// origin of its own, so it cannot call the panel. It asks the admin page around it,
// which forwards requests to this plugin's routes only.
(function () {
  "use strict";
  let seq = 0;
  const waiting = new Map();
  const listeners = [];
  let context = null;
  window.addEventListener("message", (e) => {
    if (e.source !== window.parent || !e.data || e.data.vespera !== 1) return;
    const m = e.data;
    if (m.type === "response") {
      const w = waiting.get(m.id);
      if (!w) return;
      waiting.delete(m.id);
      if (m.error) w[1](new Error(m.error));
      else w[0]({ status: m.status, ok: m.status >= 200 && m.status < 300, text: m.body, json: () => JSON.parse(m.body) });
    } else if (m.type === "context") {
      context = m.context;
      document.documentElement.classList.toggle("dark", !!context.dark);
      document.documentElement.lang = context.lang;
      for (const fn of listeners) fn(context);
    }
  });
  const post = (m) => window.parent.postMessage(Object.assign({ vespera: 1 }, m), "*");

  window.vespera = {
    /** Call one of this plugin's routes: `await vespera.fetch("/send", { method: "POST", json: {...} })`. */
    fetch(path, options) {
      options = options || {};
      const id = ++seq;
      const body = options.json !== undefined ? JSON.stringify(options.json) : options.body;
      return new Promise((resolve, reject) => {
        waiting.set(id, [resolve, reject]);
        post({ type: "request", id, path, method: options.method || (body === undefined ? "GET" : "POST"), body });
      });
    },
    /** `{ lang, dark, accent, plugin, origin }`, now and whenever the admin changes it. */
    onContext(fn) {
      listeners.push(fn);
      if (context) fn(context);
    },
    /** Put text on the clipboard; the admin page does it, since a sandboxed page may not. */
    copy(text) {
      post({ type: "copy", text: String(text) });
    },
    /** Tell the frame how tall the page is; done for you as the page changes size. */
    resize(height) {
      // The body's own height: the document is never shorter than the frame it is in.
      const body = document.body;
      const own = body ? Math.ceil(body.getBoundingClientRect().bottom + parseFloat(getComputedStyle(body).marginBottom || "0")) : 0;
      post({ type: "resize", height: height || own });
    },
  };
  const watch = () => new ResizeObserver(() => window.vespera.resize()).observe(document.body);
  if (document.body) watch();
  else document.addEventListener("DOMContentLoaded", watch);
  post({ type: "ready" });
})();
