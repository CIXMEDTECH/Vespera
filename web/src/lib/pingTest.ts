import { useCallback, useEffect, useRef, useState } from "react";
import { api, type PingTestEvent, type PingTestRow } from "./api";

export interface PingTest {
  /** Null until a test has started sending lines. */
  rows: PingTestRow[] | null;
  error: string | null;
  testing: boolean;
  /** Whether there is anything to show yet. */
  shown: boolean;
  run: (path: string, body?: unknown) => void;
  clear: () => void;
}

/** Runs a streaming latency test; each line fills in as its result arrives. */
export function usePingTest(): PingTest {
  const [rows, setRows] = useState<PingTestRow[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [testing, setTesting] = useState(false);
  const current = useRef<AbortController | null>(null);

  const clear = useCallback(() => {
    current.current?.abort();
    current.current = null;
    setRows(null);
    setError(null);
    setTesting(false);
  }, []);

  useEffect(() => () => current.current?.abort(), []);

  const run = useCallback((path: string, body: unknown = {}) => {
    current.current?.abort();
    const controller = new AbortController();
    current.current = controller;
    setError(null);
    setTesting(true);
    const onEvent = (e: PingTestEvent) => {
      if (e.type === "plan") setRows(e.rows.map((r) => ({ ...r, status: "pending" })));
      else setRows((list) => list?.map((r) => (r.id === e.id ? { ...r, status: e.status, rtt_ms: e.rtt_ms } : r)) ?? null);
    };
    api
      .stream<PingTestEvent>(path, body, onEvent, controller.signal)
      .catch((e: unknown) => {
        if (!controller.signal.aborted) setError(e instanceof Error ? e.message : String(e));
      })
      .finally(() => {
        if (current.current !== controller) return;
        current.current = null;
        setTesting(false);
        // The stream ended early: nothing more is coming for these lines.
        setRows((list) => list?.map((r) => (r.status === "pending" ? { ...r, status: "timeout" } : r)) ?? null);
      });
  }, []);

  return { rows, error, testing, shown: rows !== null || error !== null, run, clear };
}
