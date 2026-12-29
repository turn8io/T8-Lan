import Toggle from "../components/Toggle";
import { isValidIpv4 } from "../lib/ip";
import { t } from "../lib/i18n";
import ConfigRow from "./dhcp/ConfigRow";
import HotspotSection from "./dhcp/HotspotSection";
import LeaseList from "./dhcp/LeaseList";
import { useDhcp } from "./dhcp/useDhcp";

/**
 * DHCP-tab: een kleine DHCP-server op de gekozen adapter, voor netwerken zonder DHCP of
 * een apparaat aan een directe kabel. Inschakelen gaat altijd via een waarschuwing.
 * Daaronder de WiFi-hotspot, waarop dezelfde DHCP-server standaard meedraait maar ook
 * uit kan (apparaten met een vast IP); de hotspot houdt dan zelf het server-IP.
 */
export default function DhcpTab() {
  const dhcp = useDhcp();
  const { status, cfg, running, hotspotOn, locked, persist } = dhcp;
  const leases = status?.leases ?? [];
  const poolEnd = poolEndOf(cfg.pool_start, cfg.pool_size);
  const servedNetwork = hotspotOn
    ? `${status?.hotspot?.ssid} (${t("dhcp.viaHotspot")})`
    : status?.adapter ?? "";

  return (
    <section className="tab-content">
      <div className="tile">
        <span className="tile__label">
          <span
            className={`tab__dot dns-health__dot ${
              !running ? "" : status?.listening ? "tab__dot--ok" : "tab__dot--err"
            }`}
          />
          {t("dhcp.server")}
        </span>
        <Toggle
          on={running}
          disabled={dhcp.blocked}
          onChange={dhcp.toggleServer}
          aria-label={t("dhcp.server")}
        />
      </div>

      <div className={`status-card${running ? " dhcp-card--running" : ""}`}>
        <ConfigRow field="server_ip" cfg={cfg} locked={locked} persist={persist} />
        <ConfigRow field="pool_start" cfg={cfg} locked={locked} persist={persist} />
        <ConfigRow
          field="pool_size"
          cfg={cfg}
          shown={`${cfg.pool_size}${poolEnd ? ` (${t("dhcp.upTo")} .${poolEnd})` : ""}`}
          locked={locked}
          persist={persist}
        />
        <ConfigRow field="subnet" cfg={cfg} locked={locked} persist={persist} />
      </div>

      {running && status?.error && <p className="hint hint--err">{status.error}</p>}
      {dhcp.looking && <p className="hint hint--busy" role="status">{t("dhcp.checking")}</p>}
      {running && status?.listening && leases.length === 0 && (
        <p className="hint">{t("dhcp.waiting").replace("{adapter}", servedNetwork)}</p>
      )}
      {hotspotOn && !running && (
        <p className="hint">{t("dhcp.hotspotNoDhcp").replace("{ip}", cfg.server_ip)}</p>
      )}

      <HotspotSection dhcp={dhcp} />
      <LeaseList leases={leases} />
    </section>
  );
}

/** Laatste octet van het laatste pool-adres, of null als de pool het /24 overschrijdt. */
function poolEndOf(start: string, size: number): number | null {
  if (!isValidIpv4(start)) return null;
  const last = Number(start.split(".")[3]) + size - 1;
  return last <= 254 ? last : null;
}
