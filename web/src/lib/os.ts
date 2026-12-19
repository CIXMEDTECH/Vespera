import {
  siAlmalinux,
  siAlpinelinux,
  siAndroid,
  siApple,
  siArchlinux,
  siCentos,
  siDebian,
  siDeepin,
  siElementary,
  siFedora,
  siFreebsd,
  siGentoo,
  siKalilinux,
  siLinux,
  siLinuxmint,
  siManjaro,
  siNetbsd,
  siNixos,
  siOpenbsd,
  siOpensuse,
  siOpenwrt,
  siPopos,
  siProxmox,
  siQnap,
  siRaspberrypi,
  siRedhat,
  siRockylinux,
  siSynology,
  siTruenas,
  siUbuntu,
  siUnraid,
  siVoidlinux,
  type SimpleIcon,
} from "simple-icons";

/** An SVG mark: a 24x24 path and its brand color. */
export interface OsMark {
  path: string;
  hex: string;
}

/** Windows has no simple-icons entry; a plain four-pane mark. */
const WINDOWS: OsMark = { path: "M2 3.5 10.5 2.3v8.9H2zM11.5 2.2 22 .8v10.4H11.5zM2 12.2h8.5v8.9L2 19.9zM11.5 12.2H22v10.4l-10.5-1.4z", hex: "0078D4" };

const mark = (i: SimpleIcon): OsMark => ({ path: i.path, hex: i.hex });

// Checked in order: more specific names first (e.g. Kali and Mint before Debian / Ubuntu).
const TABLE: [RegExp, string, OsMark][] = [
  [/proxmox|pve/, "Proxmox VE", mark(siProxmox)],
  [/truenas/, "TrueNAS", mark(siTruenas)],
  [/unraid/, "Unraid", mark(siUnraid)],
  [/synology|\bdsm\b/, "Synology DSM", mark(siSynology)],
  [/qnap|\bqts\b/, "QNAP", mark(siQnap)],
  [/openwrt|immortalwrt|istoreos|\blede\b/, "OpenWrt", mark(siOpenwrt)],
  [/kali/, "Kali", mark(siKalilinux)],
  [/mint/, "Linux Mint", mark(siLinuxmint)],
  [/pop!?_?os/, "Pop!_OS", mark(siPopos)],
  [/elementary/, "elementary OS", mark(siElementary)],
  [/deepin|uos/, "Deepin", mark(siDeepin)],
  [/raspbian|raspberry/, "Raspberry Pi OS", mark(siRaspberrypi)],
  [/armbian/, "Armbian", mark(siDebian)],
  [/ubuntu/, "Ubuntu", mark(siUbuntu)],
  [/debian/, "Debian", mark(siDebian)],
  [/rocky/, "Rocky Linux", mark(siRockylinux)],
  [/alma/, "AlmaLinux", mark(siAlmalinux)],
  [/centos/, "CentOS", mark(siCentos)],
  [/red ?hat|rhel/, "RHEL", mark(siRedhat)],
  [/fedora/, "Fedora", mark(siFedora)],
  [/alpine/, "Alpine", mark(siAlpinelinux)],
  [/manjaro/, "Manjaro", mark(siManjaro)],
  [/arch/, "Arch Linux", mark(siArchlinux)],
  [/opensuse|suse/, "openSUSE", mark(siOpensuse)],
  [/gentoo/, "Gentoo", mark(siGentoo)],
  [/nixos/, "NixOS", mark(siNixos)],
  [/void/, "Void Linux", mark(siVoidlinux)],
  [/freebsd/, "FreeBSD", mark(siFreebsd)],
  [/openbsd/, "OpenBSD", mark(siOpenbsd)],
  [/netbsd/, "NetBSD", mark(siNetbsd)],
  [/android/, "Android", mark(siAndroid)],
  [/mac ?os|darwin|os x/, "macOS", mark(siApple)],
  [/windows server/, "Windows Server", WINDOWS],
  [/windows/, "Windows", WINDOWS],
  [/amazon/, "Amazon Linux", mark(siLinux)],
  [/oracle/, "Oracle Linux", mark(siLinux)],
];

export interface OsInfo {
  /** Distribution name, e.g. "Debian". */
  name: string;
  /** Major (or major.minor) version, e.g. "12" or "24.04". */
  version: string;
  mark: OsMark;
}

const cache = new Map<string, OsInfo>();

/** Recognize the distribution in an agent's OS string, e.g. "Debian GNU/Linux 12 (bookworm)". */
export function osInfo(os: string): OsInfo {
  const hit = cache.get(os);
  if (hit) return hit;
  const lower = os.toLowerCase();
  const found = TABLE.find(([re]) => re.test(lower));
  // A number standing alone or after a "v": "12", "24.04.1" -> "24.04", "v3.20".
  const version = /(?:^|\s)v?(\d+(?:\.\d+)?)/.exec(os)?.[1] ?? "";
  const info: OsInfo = found
    ? { name: found[1], version, mark: found[2] }
    : { name: os.split(" ")[0] || "Linux", version, mark: mark(siLinux) };
  cache.set(os, info);
  return info;
}

/** Short label for lists: "Debian 12". */
export function osLabel(os: string): string {
  const i = osInfo(os);
  return i.version ? `${i.name} ${i.version}` : i.name;
}

/** Relative luminance of a `rrggbb` color (0 = black, 1 = white). */
export function luminance(hex: string): number {
  const [r, g, b] = [0, 2, 4].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
