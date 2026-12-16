/**
 * Fixed vertical scales for the trend lines on node cards. The same height means the same
 * value on every card, whatever the node's own recent peak was.
 */
export interface SparkScale {
  /** Height of a value on the chart, 0 to 1. */
  at: (v: number) => number;
  /** The value the reference line marks. */
  mark: number;
}

const clamp = (v: number) => Math.min(Math.max(v, 0), 1);

/** Bytes/s in one Mbps. */
const MBPS = 1e6 / 8;

/**
 * Network speed in bytes/s, full height at 10 Gbps. Close to linear below 1 Mbps, so idle
 * chatter stays flat, and logarithmic above, so 10 Mbps and 1 Gbps are both readable.
 * 100 Mbps sits halfway up.
 */
export const NET_SCALE: SparkScale = {
  at: (v) => clamp(Math.log1p(Math.max(v, 0) / MBPS) / Math.log1p(10_000)),
  mark: 100 * MBPS,
};

/** Load relative to the core count: halfway up is one runnable task per core. */
export function loadScale(cores: number): SparkScale {
  const full = Math.max(cores, 1);
  return { at: (v) => clamp(v / (2 * full)), mark: full };
}
