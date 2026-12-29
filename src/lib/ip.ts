/** Controles op IPv4-invoer. De kern controleert een vast adres nog eens (`ip::check_static`). */

function toNumber(ip: string): number {
  return ip.split(".").reduce((n, part) => n * 256 + Number(part), 0);
}

function toText(n: number): string {
  return [24, 16, 8, 0].map((shift) => Math.floor(n / 2 ** shift) % 256).join(".");
}

export function isValidIpv4(s: string): boolean {
  const parts = s.split(".");
  if (parts.length !== 4) return false;
  return parts.every((p) => {
    const n = Number(p);
    return Number.isInteger(n) && n >= 0 && n <= 255 && String(n) === p;
  });
}

/** Leeg mag, want dat betekent "geen"; anders een heel adres. */
export function isEmptyOrIpv4(s: string): boolean {
  return s === "" || isValidIpv4(s);
}

/** Een rij enen en dan nullen, met plek voor minstens twee apparaten (/1 tot en met /30). */
export function isMask(s: string): boolean {
  if (!isValidIpv4(s)) return false;
  const hosts = 2 ** 32 - toNumber(s);
  return hosts >= 4 && hosts < 2 ** 32 && Number.isInteger(Math.log2(hosts));
}

/** Een adres dat een apparaat echt kan hebben; met `mask` ook niet het eerste of laatste. */
export function isHostIp(s: string, mask?: string): boolean {
  if (!isValidIpv4(s)) return false;
  const first = Number(s.split(".")[0]);
  if (first === 0 || first === 127 || first >= 224) return false;
  if (!mask || !isMask(mask)) return true;
  const hosts = 2 ** 32 - toNumber(mask);
  const host = toNumber(s) % hosts;
  return host !== 0 && host !== hosts - 1;
}

/** Het eerste en laatste adres van het netwerk, de twee gebruikelijke plekken voor een router. */
export function gatewaysOf(ip: string | null, mask: string): { first: string; last: string } | null {
  if (!ip || !isValidIpv4(ip) || !isMask(mask)) return null;
  const hosts = 2 ** 32 - toNumber(mask);
  const net = toNumber(ip) - (toNumber(ip) % hosts);
  return { first: toText(net + 1), last: toText(net + hosts - 2) };
}

/** Scanbereik: "192.168.101.1-254", "192.168.101.0/24", "192.168.101.0" of "192.168.101". */
export function isRange(s: string): boolean {
  const [, address, end, prefix] = /^([\d.]+)(?:-(\d{1,3})|\/(\d{1,2}))?$/.exec(s) ?? [];
  if (!address) return false;
  const short = address.split(".").length === 3;
  if (short && (end || prefix)) return false;
  if (!isValidIpv4(short ? `${address}.0` : address)) return false;
  if (end) return Number(end) <= 255 && Number(end) >= Number(address.split(".")[3]);
  return !prefix || Number(prefix) <= 32;
}
