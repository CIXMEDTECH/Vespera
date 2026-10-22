import { useSyncExternalStore } from "react";

export interface LiveReport {
  cpu: number;
  mem: number;
  mem_total: number;
  swap: number;
  swap_total: number;
  disk: number;
  disk_total: number;
  rx: number;
  tx: number;
  rx_total: number;
  tx_total: number;
  load: [number, number, number];
  tcp: number;
  udp: number;
  procs: number;
  uptime: number;
}

export interface LiveNode {
  online: boolean;
  since: number;
  r?: LiveReport;
  /** Absent when cycle traffic is hidden from guests. */
  cycle_rx?: number;
  cycle_tx?: number;
}

interface Frame {
  type: "live";
  full: boolean;
  ts: number;
  meta: number;
  nodes: Record<string, LiveNode>;
}

/** Recent values per node for sparklines (newest last). */
export interface History {
  cpu: number[];
  rx: number[];
  tx: number[];
}

export interface LiveState {
  connected: boolean;
  ts: number;
  meta: number;
  nodes: Record<string, LiveNode>;
  history: Record<string, History>;
}

const HISTORY = 60;

class LiveStore {
  private state: LiveState = { connected: false, ts: 0, meta: 0, nodes: {}, history: {} };
  private listeners = new Set<() => void>();
  private ws: WebSocket | null = null;
  private retry = 1000;
  private timer: number | undefined;
  private metaListeners = new Set<() => void>();
  private started = false;

  subscribe = (fn: () => void) => {
    this.listeners.add(fn);
    this.start();
    return () => {
      this.listeners.delete(fn);
    };
  };

  get = () => this.state;

  onMeta(fn: () => void): () => void {
    this.metaListeners.add(fn);
    return () => {
      this.metaListeners.delete(fn);
    };
  }

  /** Reconnect, e.g. after login so the admin view (hidden nodes) is received. */
  reconnect() {
    this.ws?.close();
  }

  private start() {
    if (this.started) return;
    this.started = true;
    this.connect();
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "visible" && !this.ws) this.connect();
    });
  }

  private set(next: Partial<LiveState>) {
    this.state = { ...this.state, ...next };
    this.listeners.forEach((l) => l());
  }

  private connect() {
    window.clearTimeout(this.timer);
    const proto = location.protocol === "https:" ? "wss" : "ws";
    const ws = new WebSocket(`${proto}://${location.host}/api/ws`);
    this.ws = ws;
    ws.onopen = () => {
      this.retry = 1000;
      this.set({ connected: true });
    };
    ws.onmessage = (ev) => {
      let f: Frame;
      try {
        f = JSON.parse(ev.data as string);
      } catch {
        return;
      }
      if (f.type !== "live") return;
      const nodes = f.full ? { ...f.nodes } : { ...this.state.nodes, ...f.nodes };
      const history = { ...this.state.history };
      for (const [uuid, n] of Object.entries(f.nodes)) {
        if (!n.r) continue;
        const h = history[uuid] ?? { cpu: [], rx: [], tx: [] };
        history[uuid] = {
          cpu: [...h.cpu, n.r.cpu].slice(-HISTORY),
          rx: [...h.rx, n.r.rx].slice(-HISTORY),
          tx: [...h.tx, n.r.tx].slice(-HISTORY),
        };
      }
      const metaChanged = this.state.meta !== 0 && f.meta !== this.state.meta;
      this.set({ nodes, history, ts: f.ts, meta: f.meta });
      if (metaChanged) this.metaListeners.forEach((l) => l());
    };
    ws.onclose = () => {
      if (this.ws === ws) this.ws = null;
      this.set({ connected: false });
      this.retry = Math.min(this.retry * 2, 15000);
      this.timer = window.setTimeout(() => this.connect(), document.visibilityState === "visible" ? this.retry : 30000);
    };
  }
}

export const live = new LiveStore();

export function useLive(): LiveState {
  return useSyncExternalStore(live.subscribe, live.get);
}
