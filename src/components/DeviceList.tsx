import { ipc, type DeviceInfo } from "../lib/ipc";
import { t } from "../lib/i18n";
import IpActions from "./IpActions";
import { IconGlobe } from "./icons";

type Props = { devices: DeviceInfo[] };

/** "a.b.c.d" → numerieke sleutel, voor stabiele oplopende IP-volgorde. */
function ipKey(ip: string): number {
  return ip.split(".").reduce((acc, part) => acc * 256 + (parseInt(part, 10) || 0), 0);
}

/** Het label onder het IP: merk en type, of een generiek camera-label, of niets. Staat
 *  het merk al vooraan in het type ("HIKVISION DS-..."), dan niet nog eens ervoor. */
function brandLabel(d: DeviceInfo): string | null {
  if (d.brand && d.model) {
    const hasBrand = d.model.toLowerCase().startsWith(d.brand.toLowerCase());
    return hasBrand ? d.model : `${d.brand} ${d.model}`;
  }
  if (d.model) return d.model;
  if (d.brand) return d.brand;
  if (d.is_camera) return t("network.cameraUnknown");
  return null;
}

/** Apparatenlijst: IP boven, merk/type eronder; rijen gescheiden door een dunne lijn.
 *  Altijd op numerieke IP-volgorde, dus nieuwe vondsten schuiven netjes op hun plek. */
export default function DeviceList({ devices }: Props) {
  if (devices.length === 0) return null;

  const sorted = [...devices].sort((a, b) => ipKey(a.ip) - ipKey(b.ip));

  return (
    <ul className="device-list">
      {sorted.map((d) => {
        const label = brandLabel(d);
        const clickable = d.web_url != null;
        const open = () => {
          if (d.web_url) ipc.openExternal(d.web_url).catch(() => {});
        };
        return (
          <li
            key={d.ip}
            className={
              "device-row" +
              (d.is_camera ? " device-row--camera" : "") +
              (clickable ? " device-row--link" : "")
            }
            onClick={clickable ? open : undefined}
          >
            <div className="device-row__main">
              <span className="device-ip">{d.ip}</span>
              {d.web_url && (
                <span className="device-web" aria-label={t("network.openInBrowser")}>
                  <IconGlobe size={12} />
                </span>
              )}
              <IpActions ip={d.ip} />
            </div>
            {label && <span className="device-brand">{label}</span>}
            {d.detail && <span className="device-detail">{d.detail}</span>}
          </li>
        );
      })}
    </ul>
  );
}
