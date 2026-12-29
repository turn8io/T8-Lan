import { subscribe } from "./events";
import { useStore } from "../store";
import type { DeviceInfo } from "./ipc";

/**
 * De uitslag van een netwerkscan bijhouden in de store. App luistert de hele tijd, zodat er
 * niets verloren gaat als de monteur tijdens een scan een ander tabblad opent.
 * Geeft de functie terug die het luisteren stopt.
 */
export function listenToScan(): () => void {
  const { setScanDevices, setScanPct, addScanWarning, setScanning } = useStore.getState();
  const stops = [
    subscribe<DeviceInfo>("scan-device", (found) => setScanDevices((prev) => addDevice(prev, found))),
    subscribe<[number, number]>("scan-progress", ([done, total]) => {
      if (total > 0) setScanPct(Math.round((done / total) * 100));
    }),
    subscribe<string>("scan-warning", addScanWarning),
    subscribe("scan-done", () => {
      setScanning(false);
      setScanPct(100);
    }),
  ];
  return () => stops.forEach((stop) => stop());
}

/** Zelfde IP kan via ARP én SADP binnenkomen: samenvoegen i.p.v. negeren, zodat de rijkere
 *  modelinfo (bv. "Hikvision DS-...") de bare "Hikvision" wint. */
function addDevice(prev: DeviceInfo[], found: DeviceInfo): DeviceInfo[] {
  if (!prev.some((d) => d.ip === found.ip)) return [...prev, found];
  return prev.map((d) => (d.ip === found.ip ? mergeDevice(d, found) : d));
}

/** Voeg twee meldingen voor hetzelfde IP samen (ARP, SADP en ONVIF melden elk apart).
 *  Per veld wint de bron met de hoogste rang; de andere vult aan wat ontbreekt. */
function mergeDevice(a: DeviceInfo, b: DeviceInfo): DeviceInfo {
  const [hi, lo] = b.rank > a.rank ? [b, a] : [a, b];
  return {
    ip: a.ip,
    brand: hi.brand ?? lo.brand,
    model: hi.model ?? lo.model,
    rank: hi.rank,
    is_camera: a.is_camera || b.is_camera,
    detail: hi.detail ?? lo.detail,
    web_url: hi.web_url ?? lo.web_url,
  };
}
