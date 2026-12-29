import { useEffect, useState } from "react";
import Select from "../../components/Select";
import Toggle from "../../components/Toggle";
import { ipc, DHCP_DEFAULTS, type HotspotCard } from "../../lib/ipc";
import { t } from "../../lib/i18n";
import ConfigRow from "./ConfigRow";
import type { Dhcp } from "./useDhcp";

/** WiFi-hotspot: eigen netwerk met dezelfde DHCP-instellingen erachter. */
export default function HotspotSection({ dhcp }: { dhcp: Dhcp }) {
  const { cfg, running, hotspotOn, locked, blocked, persist } = dhcp;
  const [cards, setCards] = useState<HotspotCard[]>([]);

  useEffect(() => {
    let cancelled = false;
    ipc.hotspotCards().then((c) => !cancelled && setCards(c)).catch(() => {});
    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <>
      <div className="tile">
        <span className="tile__label">
          <span className={`tab__dot dns-health__dot ${hotspotOn ? "tab__dot--ok" : ""}`} />
          {t("dhcp.hotspot")}
        </span>
        <Toggle
          on={hotspotOn}
          disabled={blocked || (running && !hotspotOn)}
          onChange={dhcp.toggleHotspot}
          aria-label={t("dhcp.hotspot")}
        />
      </div>
      {running && !hotspotOn && <p className="hint">{t("dhcp.hotspotLocked")}</p>}
      <div className={`status-card${hotspotOn ? " dhcp-card--running" : ""}`}>
        <ConfigRow field="hotspot_ssid" cfg={cfg} locked={locked} persist={persist} />
        <ConfigRow field="hotspot_password" cfg={cfg} locked={locked} persist={persist} />
        <div className="status-card__row">
          <span className="status-line__key">{t("dhcp.method")}</span>
          <Select
            className="dhcp-method"
            value={cfg.hotspot_adapter ?? ""}
            options={cardOptions(cards, cfg.hotspot_adapter)}
            onChange={(v) => persist({ hotspot_adapter: v || null })}
            disabled={locked}
          />
        </div>
        <div className="status-card__row">
          <span className="status-line__key">{t("dhcp.internet")}</span>
          <Toggle
            on={cfg.hotspot_internet}
            disabled={blocked}
            onChange={dhcp.toggleInternet}
            aria-label={t("dhcp.internet")}
          />
        </div>
      </div>
      {cfg.hotspot_password === DHCP_DEFAULTS.hotspot_password && (
        <p className="hint">{t("dhcp.passwordKnown").replace("{password}", DHCP_DEFAULTS.hotspot_password)}</p>
      )}
    </>
  );
}

/**
 * Kaartkeuze: "" is Automatisch (Windows kiest). Een opgeslagen kaart die nu ontbreekt
 * (USB-stick eruit) blijft zichtbaar, gemarkeerd als down, zodat de keuze niet stil verdwijnt.
 */
function cardOptions(cards: HotspotCard[], chosen: string | null) {
  const options = [
    { value: "", label: t("dhcp.cardAuto") },
    ...cards.map((c) => ({ value: c.friendly_name, label: c.friendly_name })),
  ];
  if (chosen && !cards.some((c) => c.friendly_name === chosen)) {
    options.push({ value: chosen, label: `${chosen} ${t("adapter.down")}` });
  }
  return options;
}
