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
  /** When the current traffic period started (unix seconds). */
  period_at?: number;
  /** Recent samples up to and including `r`; only in the first frame of a connection. */
  history?: History;
}

interface Frame {
  type: "live";
  full: boolean;
  ts: number;
  meta: number;
  /** Panel start time (unix seconds), full frames only. */
  started?: number;
  nodes: Record<string, LiveNode>;
}

/** Recent values per node for sparklines (newest last). */
export interface History {
  cpu: number[];
  /** Memory and disk use in percent. */
  mem: number[];
  disk: number[];
  load: number[];
  rx: number[];
  tx: number[];
}

/**
 * `connecting`: first connection, no data yet. `live`: receiving frames.
 * `reconnecting`: lost the connection; last known data is kept.
 */
export type Phase = "connecting" | "live" | "reconnecting";

export interface LiveState {
  connected: boolean;
  phase: Phase;
  /** A full snapshot has been received at least once. */
  synced: boolean;
  /** Failed reconnect attempts in a row. */
  attempt: number;
  /** When the next reconnect attempt happens (ms epoch), while reconnecting. */
  retryAt: number;
  /** Panel start time (unix seconds), 0 until known. */
  started: number;
  ts: number;
  meta: number;
  nodes: Record<string, LiveNode>;
  history: Record<string, History>;
}

const HISTORY = 60;
const NO_HISTORY: History = { cpu: [], mem: [], disk: [], load: [], rx: [], tx: [] };

/** `h` followed by newer samples, cut to the length of a trend line. */
function extend(h: History, next: History): History {
  const join = (k: keyof History) => [...h[k], ...next[k]].slice(-HISTORY);
  return { cpu: join("cpu"), mem: join("mem"), disk: join("disk"), load: join("load"), rx: join("rx"), tx: join("tx") };
}

/** A report as a history of one sample. */
function sample(r: LiveReport): History {
  const pct = (v: number, total: number) => (total > 0 ? (v / total) * 100 : 0);
  return { cpu: [r.cpu], mem: [pct(r.mem, r.mem_total)], disk: [pct(r.disk, r.disk_total)], load: [r.load[0] ?? 0], rx: [r.rx], tx: [r.tx] };
}

/** After a panel restart, agents get this long to reconnect before showing as offline. */
const WARMUP_S = 90;

export type NodeStatus = "online" | "offline" | "waiting" | "syncing";

/** Display status for a node, which avoids flashing "offline" while data is still arriving. */
export function nodeStatus(s: LiveState, uuid: string, now = Date.now() / 1000): NodeStatus {
  if (!s.synced) return "syncing";
  const n = s.nodes[uuid];
  if (n?.online) return "online";
  if (s.started && now - s.started < WARMUP_S && (!n || n.since <= s.started + 1)) return "waiting";
  return "offline";
}

class LiveStore {
  private state: LiveState = {
    connected: false,
    phase: "connecting",
    synced: false,
    attempt: 0,
    retryAt: 0,
    started: 0,
    ts: 0,
    meta: 0,
    nodes: {},
    history: {},
  };
  private connection = this.connectionState();
  private connectionState() {
    const { phase, synced, retryAt } = this.state;
    return { phase, synced, retryAt };
  }
  getConnection = () => this.connection;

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

  /** Skip the back-off wait and reconnect now. */
  retryNow() {
    if (this.ws) return;
    this.connect();
  }

  /** Open the connection early, before any component subscribes. */
  start() {
    if (this.started) return;
    this.started = true;
    this.connect();
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "visible" && !this.ws) this.connect();
    });
  }

  private set(next: Partial<LiveState>) {
    this.state = { ...this.state, ...next };
    const { phase, synced, retryAt } = this.connection;
    if (phase !== this.state.phase || synced !== this.state.synced || retryAt !== this.state.retryAt) {
      this.connection = this.connectionState();
    }
    this.listeners.forEach((l) => l());
  }

  private connect() {
    window.clearTimeout(this.timer);
    const proto = location.protocol === "https:" ? "wss" : "ws";
    const ws = new WebSocket(`${proto}://${location.host}/api/ws`);
    this.ws = ws;
    ws.onopen = () => {
      this.retry = 1000;
      this.set({ connected: true, phase: "live", attempt: 0, retryAt: 0 });
    };
    ws.onmessage = (ev) => {
      let f: Frame;
      try {
        f = JSON.parse(ev.data as string);
      } catch {
        return;
      }
      if (f.type !== "live") return;
      const nodes = f.full ? f.nodes : { ...this.state.nodes, ...f.nodes };
      const history = { ...this.state.history };
      // The panel keeps samples in memory: after it restarted, its few new ones continue the
      // line drawn so far. Otherwise its samples also cover what was missed while disconnected.
      const restarted = f.started !== undefined && this.state.started !== 0 && f.started !== this.state.started;
      for (const [uuid, n] of Object.entries(f.nodes)) {
        if (!n.r) continue;
        const h = history[uuid] ?? NO_HISTORY;
        history[uuid] = n.history ? extend(restarted ? h : NO_HISTORY, n.history) : extend(h, sample(n.r));
      }
      const metaChanged = this.state.meta !== 0 && f.meta !== this.state.meta;
      this.set({
        nodes,
        history,
        ts: f.ts,
        meta: f.meta,
        synced: this.state.synced || f.full,
        started: f.started ?? this.state.started,
      });
      if (metaChanged) this.metaListeners.forEach((l) => l());
    };
    ws.onclose = () => {
      if (this.ws === ws) this.ws = null;
      const delay = document.visibilityState === "visible" ? this.retry : 30000;
      this.set({
        connected: false,
        phase: this.state.synced ? "reconnecting" : "connecting",
        attempt: this.state.attempt + 1,
        retryAt: Date.now() + delay,
      });
      this.retry = Math.min(this.retry * 2, 15000);
      this.timer = window.setTimeout(() => this.connect(), delay);
    };
  }
}

export const live = new LiveStore();

export function useLive(): LiveState {
  return useSyncExternalStore(live.subscribe, live.get);
}

/** Connection indicators need no renders for ordinary metric frames. */
export function useConnection() {
  return useSyncExternalStore(live.subscribe, live.getConnection);
}
