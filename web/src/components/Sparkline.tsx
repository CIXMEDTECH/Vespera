/** Tiny inline SVG sparkline. */
export function Sparkline({ values, color = "var(--accent)", height = 28, max }: { values: number[]; color?: string; height?: number; max?: number }) {
  if (values.length < 2) return <div style={{ height }} />;
  const w = 100;
  const m = max ?? Math.max(...values, 1e-9);
  // Peaks stop short of the top edge, so the line stays clear of whatever sits above it.
  const top = 3;
  const pts = values.map((v, i) => `${(i / (values.length - 1)) * w},${height - (Math.min(v, m) / m) * (height - top - 1) - 1}`).join(" ");
  return (
    <svg viewBox={`0 0 ${w} ${height}`} preserveAspectRatio="none" className="w-full" style={{ height }}>
      <polyline points={`0,${height} ${pts} ${w},${height}`} fill={color} opacity={0.12} stroke="none" />
      <polyline points={pts} fill="none" stroke={color} strokeWidth={1.25} vectorEffect="non-scaling-stroke" />
    </svg>
  );
}
