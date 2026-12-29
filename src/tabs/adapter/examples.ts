import type { RecentIp, Settings } from "../../lib/ipc";

// Example entries seeded once into a fresh adapter's recents. They behave like
// any other recent (the user can rename or delete them permanently).
const EXAMPLE_IPS: RecentIp[] = [
  { ip: "192.168.254.88", label: "Hik NVR" },
  { ip: "192.168.1.88", label: "Hik Cam" },
];

/** Wat er aan de voorbeeldadressen te bewaren valt, of `null` als ze al kloppen. */
export function examplesFor(s: Settings, adapter: string): Partial<Settings> | null {
  const list = s.recent_ips_by_adapter[adapter] ?? [];
  const labelOf = (ip: string) => EXAMPLE_IPS.find((e) => e.ip === ip)?.label;
  // Een label dat de gebruiker zelf gaf blijft staan.
  const next = list.map((r) => (r.label || !labelOf(r.ip) ? r : { ...r, label: labelOf(r.ip) }));
  if (!s.examples_seeded) {
    next.push(...EXAMPLE_IPS.filter((e) => !next.some((r) => r.ip === e.ip)));
  } else if (next.every((r, i) => r === list[i])) {
    return null;
  }
  return {
    examples_seeded: true,
    recent_ips_by_adapter: { ...s.recent_ips_by_adapter, [adapter]: next },
  };
}
