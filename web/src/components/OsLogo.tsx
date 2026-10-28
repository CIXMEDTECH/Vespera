import { luminance, osInfo } from "../lib/os";
import { cx } from "./ui";

/** Distribution logo in its brand color; near-black or near-white marks follow the text color instead. */
export function OsLogo({ os, className }: { os: string; className?: string }) {
  const { name, mark } = osInfo(os);
  const l = luminance(mark.hex);
  const neutral = l < 0.03 || l > 0.6;
  return (
    <svg
      viewBox="0 0 24 24"
      role="img"
      aria-label={name}
      className={cx("size-4 shrink-0", neutral && "text-fg", className)}
      style={neutral ? undefined : { color: `#${mark.hex}` }}
      fill="currentColor"
    >
      <title>{name}</title>
      <path d={mark.path} />
    </svg>
  );
}
