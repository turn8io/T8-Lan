import { useEffect, useState } from "react";
import Titlebar from "./components/Titlebar";
import Tabs, { type TabKey } from "./components/Tabs";
import {
  IconAdapter,
  IconSubnet,
  IconDhcp,
  IconWifi,
  IconGlobe,
  IconPing,
  IconSettings,
  IconAbout,
} from "./components/icons";
import ConfirmDialog from "./components/ConfirmDialog";
import AdapterTab from "./tabs/AdapterTab";
import NetworkTab from "./tabs/NetworkTab";
import DhcpTab from "./tabs/DhcpTab";
import WifiTab from "./tabs/WifiTab";
import DnsTab from "./tabs/DnsTab";
import PingTab from "./tabs/PingTab";
import AutomationTab from "./tabs/AutomationTab";
import AboutTab from "./tabs/AboutTab";
import { useStore, flash, askDialog, type McpCall } from "./store";
import { ipc, dnsPrimary, type SwitchResultEvent, type DhcpRivalEvent, type DhcpStatus } from "./lib/ipc";
import { t, resolveLang, setLanguage } from "./lib/i18n";
import { scheduleUpdateCheck } from "./lib/update";
import { subscribe } from "./lib/events";
import { listenToScan } from "./lib/scan";
import { reloadSettings } from "./lib/settings";
import { refreshStatus } from "./lib/actions";

export default function App() {
  const [active, setActive] = useState<TabKey>("adapter");
  const [prev, setPrev] = useState<TabKey>("adapter");
  const status = useStore((s) => s.status);
  const dnsAlive = useStore((s) => s.dnsAlive);
  const pingRequest = useStore((s) => s.pingRequest);
  const dhcpRunning = useStore((s) => s.dhcpStatus?.running ?? false);
  const langSetting = useStore((s) => s.settings?.language);

  // Taal vóór het renderen van de tabs vastzetten; de shell krijgt de taal als key zodat
  // alle t()-teksten verversen bij een wissel.
  const lang = resolveLang(langSetting);
  setLanguage(lang);

  const TABS = [
    { key: "adapter" as TabKey, label: t("tab.adapter"), icon: <IconAdapter /> },
    { key: "subnet" as TabKey, label: t("tab.network"), icon: <IconSubnet /> },
    {
      key: "dhcp" as TabKey,
      label: t("tab.dhcp"),
      icon: <IconDhcp />,
      // Een draaiende DHCP-server is altijd zichtbaar, ook op andere tabs.
      badge: dhcpRunning ? <span className="tab__dot tab__dot--warn" /> : null,
    },
    { key: "wifi" as TabKey, label: t("tab.wifi"), icon: <IconWifi /> },
    {
      key: "dns" as TabKey,
      label: t("tab.dns"),
      icon: <IconGlobe />,
      tone: dnsAlive === null ? undefined : dnsAlive ? ("ok" as const) : ("err" as const),
    },
    { key: "ping" as TabKey, label: t("tab.ping"), icon: <IconPing /> },
    { key: "automation" as TabKey, label: t("tab.settings"), icon: <IconSettings /> },
    { key: "about" as TabKey, label: t("tab.about"), icon: <IconAbout /> },
  ];

  useEffect(() => {
    void reloadSettings().then((s) => {
      if (s) void refreshStatus().catch(() => {});
      else flash(t("common.loadFailed"), "err");
    });
    const stopScan = listenToScan();
    // DHCP-serverstatus globaal volgen (badge op de tab, ook als de tab niet open is).
    ipc.dhcpStatus().then((s) => useStore.getState().setDhcpStatus(s)).catch(() => {});
    const stopDhcp = subscribe<DhcpStatus>("dhcp-status", (s) => useStore.getState().setDhcpStatus(s));
    const stopRival = subscribe<DhcpRivalEvent>("dhcp-rival", ({ ip, adapter }) => {
      void refreshStatus().catch(() => {});
      void askDialog({
        title: t("dhcp.rivalStoppedTitle"),
        body: t("dhcp.rivalStoppedBody").replace("{ip}", ip).replace("{adapter}", adapter),
        cancelLabel: "OK",
        danger: true,
      });
    });
    const stopSwitch = subscribe<SwitchResultEvent>("switch-result", (p) => {
      useStore.getState().setSwitchPulse({ kind: p.ok ? "ok" : "err", at: Date.now() });
      if (!p.ok) flash(p.msg, "err");
      // Een wissel via systeemvak of sneltoets wijzigt ook de recente adressen; een oude kopie
      // zou die bij de volgende opslag weer wissen.
      void reloadSettings().then(refreshStatus).catch(() => {});
    });

    // Een assistent deed iets: laten zien, en de stand opnieuw lezen (hij kan iets gewijzigd hebben).
    const stopMcp = subscribe<NonNullable<McpCall>>("mcp-call", (c) => {
      useStore.getState().setMcpLast(c);
      void reloadSettings().then(refreshStatus).catch(() => {});
    });

    return () => {
      stopMcp();
      stopScan();
      stopDhcp();
      stopRival();
      stopSwitch();
    };
  }, []);

  // Pas als de instellingen er zijn, want daarin staat of de melding is uitgesteld.
  const loaded = useStore((s) => s.settings !== null);
  useEffect(() => {
    if (loaded) scheduleUpdateCheck();
  }, [loaded]);

  // Pause all CSS animations when the window loses focus (mostly: hidden tray
  // app). The software compositor then does no work for animations nobody sees.
  useEffect(() => {
    const root = document.documentElement;
    const onBlur = () => root.classList.add("is-idle");
    const onFocus = () => root.classList.remove("is-idle");
    if (!document.hasFocus()) root.classList.add("is-idle");
    window.addEventListener("blur", onBlur);
    window.addEventListener("focus", onFocus);
    return () => {
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("focus", onFocus);
    };
  }, []);

  // A "ping this device" click from the network scan jumps to the Ping tab.
  useEffect(() => {
    if (!pingRequest) return;
    setPrev(active);
    setActive("ping");
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pingRequest?.at]);

  // Continuous DNS health ping (2x/sec) → green/red dot on the DNS tab.
  useEffect(() => {
    let cancelled = false;
    // Een antwoord mag langer duren dan de tussentijd. Dan slaan we een beurt over, zodat een
    // laat antwoord nooit een nieuwer overschrijft.
    let waiting = false;
    const targetNow = () => {
      const s = useStore.getState().settings;
      return s ? dnsPrimary(s) : null;
    };
    const tick = async () => {
      if (waiting) return;
      const target = targetNow();
      if (!target) {
        useStore.getState().setDnsHealth(null, null);
        return;
      }
      waiting = true;
      const rtt = await ipc.dnsPing(target).then((r) => r.rtt_ms, () => null);
      waiting = false;
      // Intussen een andere server gekozen: dit antwoord gaat over de vorige.
      if (!cancelled && target === targetNow()) useStore.getState().setDnsHealth(rtt !== null, rtt);
    };
    const id = window.setInterval(tick, 500);
    tick();
    return () => {
      cancelled = true;
      window.clearInterval(id);
    };
  }, []);

  const handleTabChange = (next: TabKey) => {
    setPrev(active);
    setActive(next);
  };

  const direction =
    TABS.findIndex((t) => t.key === active) >
    TABS.findIndex((t) => t.key === prev)
      ? "forward"
      : "back";

  const flashMsg = useStore((s) => s.flash);

  return (
    <div className="app" data-state={status?.state ?? "idle"}>
      <div className="shell" key={lang}>
        <Titlebar />
        <Tabs tabs={TABS} active={active} onChange={handleTabChange} />
        <main className="tab-stage" data-direction={direction}>
          <div key={active} className="tab-panel">
            {active === "adapter" && <AdapterTab />}
            {active === "subnet" && <NetworkTab />}
            {active === "dhcp" && <DhcpTab />}
            {active === "wifi" && <WifiTab />}
            {active === "dns" && <DnsTab />}
            {active === "ping" && <PingTab />}
            {active === "automation" && <AutomationTab />}
            {active === "about" && <AboutTab />}
          </div>
        </main>
        {flashMsg && (
          <div className={`flashbar flashbar--${flashMsg.kind}`}>{flashMsg.msg}</div>
        )}
      </div>
      <ConfirmDialog />
    </div>
  );
}
