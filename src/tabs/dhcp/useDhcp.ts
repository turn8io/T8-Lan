import { useStore, flash, confirmDialog } from "../../store";
import { ipc, DHCP_DEFAULTS, type DhcpConfig } from "../../lib/ipc";
import { changeSettings, savedSettings } from "../../lib/settings";
import { t } from "../../lib/i18n";
import { PASSWORD } from "./ConfigRow";

/** De stand van de DHCP-server en de hotspot, en alles wat je ermee kunt doen. */
export function useDhcp() {
  const settings = useStore((s) => s.settings);
  const status = useStore((s) => s.dhcpStatus);
  const setStatus = useStore((s) => s.setDhcpStatus);
  const job = useStore((s) => s.dhcpJob);
  const setJob = useStore((s) => s.setDhcpJob);

  const running = status?.running ?? false;
  const hotspotOn = status?.hotspot != null;
  const adapterName = settings?.selected_adapter?.friendly_name ?? null;
  const cfg: DhcpConfig = { ...DHCP_DEFAULTS, ...(settings?.dhcp ?? {}) };

  const persist = (patch: Partial<DhcpConfig>) =>
    changeSettings((s) => ({ dhcp: { ...DHCP_DEFAULTS, ...s.dhcp, ...patch } }));

  // Wie een veld invult en meteen op de schakelaar klikt, bedoelt de nieuwe waarde.
  const savedConfig = async (): Promise<DhcpConfig> => ({
    ...DHCP_DEFAULTS,
    ...(await savedSettings())?.dhcp,
  });

  /** Voer een opdracht uit terwijl de schakelaars vast staan; een fout komt in beeld. */
  const run = async (action: () => Promise<void>, kind: "looking" | "busy" = "busy") => {
    setJob(kind);
    try {
      await action();
    } catch (e) {
      flash(String(e), "err");
    } finally {
      setJob(null);
    }
  };

  const start = async () => {
    if (!adapterName) {
      flash(t("dhcp.noAdapter"), "warn");
      return;
    }
    const { server_ip } = await savedConfig();
    const ok = await confirmDialog({
      title: t("dhcp.warnTitle"),
      body: t("dhcp.warnBody").replace("{adapter}", adapterName).replace("{ip}", server_ip),
      confirmLabel: t("dhcp.warnConfirm"),
      cancelLabel: t("common.cancel"),
      danger: true,
    });
    if (ok) await launch(adapterName);
  };

  /**
   * Start de server. Deelt er al een ander adressen uit, dan is een extra bevestiging nodig;
   * soms moeten er bewust twee naast elkaar draaien.
   */
  const launch = async (adapter: string, besideRival = false) => {
    let rival: string | null = null;
    await run(async () => {
      const next = await ipc.dhcpStart(adapter, await savedConfig(), besideRival);
      setStatus(next);
      rival = next.running ? null : next.rival;
      if (next.running) flash(t("dhcp.started"), "ok");
    }, besideRival ? "busy" : "looking");
    if (!rival) return;
    const ok = await confirmDialog({
      title: t("dhcp.rivalTitle"),
      body: t("dhcp.rivalBody").replace("{ip}", rival).replace("{adapter}", adapter),
      confirmLabel: t("dhcp.rivalConfirm"),
      cancelLabel: t("common.cancel"),
      danger: true,
    });
    if (ok) await launch(adapter, true);
  };

  const stop = () =>
    run(async () => {
      setStatus(await ipc.dhcpStop());
      flash(t("dhcp.stopped"), "ok");
    });

  // Op de hotspot is de DHCP-server een keuze: standaard mee, maar uit te zetten voor
  // apparaten met een vast IP. Geïsoleerd netwerk, dus geen waarschuwing; de keuze wordt
  // onthouden voor de volgende start.
  const toggleOnHotspot = async () => {
    const hotspotAdapter = status?.hotspot?.adapter;
    if (!hotspotAdapter) return;
    await run(async () => {
      setStatus(running ? await ipc.dhcpStop() : await ipc.dhcpStart(hotspotAdapter, await savedConfig()));
      await persist({ hotspot_dhcp: !running });
      flash(t(running ? "dhcp.stopped" : "dhcp.started"), "ok");
    });
  };

  // Hotspot: eigen WiFi-netwerk met (standaard) de DHCP-server op de virtuele adapter.
  // Geïsoleerd netwerk, dus geen "enge" waarschuwing nodig.
  const startHotspot = () =>
    run(async () => {
      const saved = await savedConfig();
      if (!PASSWORD.ok(saved.hotspot_password)) {
        flash(t(PASSWORD.error), "warn");
        return;
      }
      // De kern weigert dit ook; hier staat de uitleg in de taal van het venster.
      if (saved.hotspot_password === DHCP_DEFAULTS.hotspot_password) {
        flash(t("dhcp.passwordKnown").replace("{password}", saved.hotspot_password), "warn");
        return;
      }
      setStatus(
        await ipc.hotspotStart(
          saved.hotspot_ssid,
          saved.hotspot_password,
          saved.hotspot_adapter,
          saved.hotspot_dhcp,
          saved.hotspot_internet,
          saved,
        ),
      );
      flash(t("dhcp.hotspotStarted").replace("{ssid}", saved.hotspot_ssid), "ok");
    });

  const stopHotspot = () =>
    run(async () => {
      setStatus(await ipc.hotspotStop());
      flash(t("dhcp.hotspotStopped"), "ok");
    });

  // Internet delen mag ook terwijl de hotspot draait: NAT gaat direct aan of uit, en de
  // DNS-servers deelt de DHCP-server altijd al uit. De keuze wordt onthouden.
  const toggleInternet = () => {
    const next = !cfg.hotspot_internet;
    return run(async () => {
      if (hotspotOn) setStatus(await ipc.hotspotSetInternet(next));
      await persist({ hotspot_internet: next });
    });
  };

  return {
    status,
    cfg,
    running,
    hotspotOn,
    // Zolang er iets draait zijn de velden in gebruik en niet te bewerken.
    locked: running || hotspotOn,
    /** T8-Lan zoekt voor het starten naar een andere DHCP-server. */
    looking: job === "looking" || (running && !status?.listening && !status?.error),
    /** De schakelaars staan vast: er loopt iets, of de instellingen zijn er nog niet. */
    blocked: job !== null || !settings,
    persist,
    toggleServer: hotspotOn ? toggleOnHotspot : running ? stop : start,
    toggleHotspot: hotspotOn ? stopHotspot : startHotspot,
    toggleInternet,
  };
}

export type Dhcp = ReturnType<typeof useDhcp>;
