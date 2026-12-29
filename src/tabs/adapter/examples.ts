import { t } from "../../lib/i18n";
import type { RecentIp, Settings } from "../../lib/ipc";

// Voorbeelden die een nieuwe kaart een keer meekrijgt; de gebruiker kan ze hernoemen of verwijderen.
// Het zijn adressen voor de pc zelf, om bij zo'n apparaat te kunnen.
const EXAMPLES = [
  { ip: "192.168.254.88", device: "Hik NVR" },
  { ip: "192.168.1.88", device: "Hik Cam" },
];

/** Wat er aan de voorbeeldadressen te bewaren valt, of `null` als ze al kloppen. */
export function examplesFor(s: Settings, adapter: string): Partial<Settings> | null {
  const list = s.recent_ips_by_adapter[adapter] ?? [];
  const examples = EXAMPLES.map(({ ip, device }) => ({
    ip,
    device,
    label: t("adapter.examplePc").replace("{device}", device),
  }));
  // Een label dat de gebruiker zelf gaf blijft staan. Tot en met 0.6.3 was ons label alleen de naam
  // van het apparaat, en dat leek op het adres van de camera zelf.
  const next = list.map((r) => {
    const example = examples.find((e) => e.ip === r.ip);
    return example && (!r.label || r.label === example.device) ? { ...r, label: example.label } : r;
  });
  if (!s.examples_seeded) {
    const missing = examples.filter((e) => !next.some((r) => r.ip === e.ip));
    next.push(...missing.map(({ ip, label }): RecentIp => ({ ip, label })));
  } else if (next.every((r, i) => r === list[i])) {
    return null;
  }
  return {
    examples_seeded: true,
    recent_ips_by_adapter: { ...s.recent_ips_by_adapter, [adapter]: next },
  };
}
