import { invoke } from "@tauri-apps/api/core";
import { isValidIpv4 } from "./ip";

export type AdapterKind = "ethernet" | "wifi" | "other";
export type StatusState =
  | "idle"
  | "busy"
  | "success"
  | "error"
  | "waitingdhcp";

export type AdapterInfo = {
  friendly_name: string;
  description: string;
  luid: number;
  mac: string;
  kind: AdapterKind;
  is_up: boolean;
  is_dhcp: boolean;
  current_ip: string | null;
  current_subnet: string | null;
  current_gateway: string | null;
  dns_servers: string[];
};

export type CurrentStatus = {
  adapter: AdapterInfo | null;
  state: StatusState;
};

export type RecentIp = {
  ip: string;
  label?: string | null;
  last_used?: number | null;
};

export type DnsPreset = "cloudflare" | "google" | "opendns" | "quad9" | "custom";

export const DNS_PRESET_SERVERS: Record<Exclude<DnsPreset, "custom">, [string, string]> = {
  cloudflare: ["1.1.1.1", "1.0.0.1"],
  google: ["8.8.8.8", "8.8.4.4"],
  opendns: ["208.67.222.222", "208.67.220.220"],
  quad9: ["9.9.9.9", "149.112.112.112"],
};

/** Techniek waarmee de hotspot uiteindelijk is opgezet; de app kiest die zelf per kaart. */
type HotspotMethod = "wifi-direct" | "hosted-network";

/** Fysieke WiFi-kaart waar de hotspot op kan (backend `hotspot::cards`). */
export type HotspotCard = { friendly_name: string; description: string; hosted_capable: boolean };

/** Instellingen van de ingebouwde DHCP-server (zelfde velden als backend `DhcpSettings`). */
export type DhcpConfig = {
  server_ip: string;
  subnet: string;
  pool_start: string;
  pool_size: number;
  lease_secs: number;
  /** WiFi-hotspot met de DHCP-server erachter. */
  hotspot_ssid: string;
  hotspot_password: string;
  /** Friendly name van de gekozen WiFi-kaart; null laat Windows kiezen. */
  hotspot_adapter: string | null;
  /** DHCP-server meedraaien op de hotspot (uit: apparaten met een vast IP). */
  hotspot_dhcp: boolean;
  /** Internet delen via de hotspot (NAT naar de internetverbinding van de pc). */
  hotspot_internet: boolean;
};

export const DHCP_DEFAULTS: DhcpConfig = {
  server_ip: "192.168.8.8",
  subnet: "255.255.255.0",
  pool_start: "192.168.8.100",
  pool_size: 50,
  lease_secs: 3600,
  hotspot_ssid: "T8-Lan",
  hotspot_password: "T8online",
  hotspot_adapter: null,
  hotspot_dhcp: true,
  hotspot_internet: false,
};

export type HotspotInfo = {
  ssid: string;
  adapter: string;
  method: HotspotMethod;
  server_ip: string;
  subnet: string;
  /** Internet delen staat aan (NAT actief). */
  internet: boolean;
};

export type Settings = {
  version: number;
  selected_adapter: { friendly_name: string; luid: number | null } | null;
  subnet: string;
  gateway_mode: "auto-first" | "auto-last" | "manual";
  gateway_manual: string | null;
  dns: {
    apply_on_switch: boolean;
    preset: DnsPreset;
    custom_primary: string | null;
    custom_secondary: string | null;
  };
  recent_ips_by_adapter: Record<string, RecentIp[]>;
  /** Bewaarde scanbereiken ("192.168.101.1-254"), naast het eigen subnet. */
  scan_ranges: string[];
  window: { x: number; y: number; width: number; height: number } | null;
  global_hotkey_enabled: boolean;
  hotkey_dhcp: string;
  hotkey_static: string;
  ssid_rules: SsidRule[];
  examples_seeded: boolean;
  autostart: boolean;
  dhcp: DhcpConfig;
  /** "auto" = taal van Windows; anders een vaste taalcode. */
  language: "auto" | "nl" | "en" | "de" | "fr" | "it" | "es";
  update_snooze_version: string | null;
  update_snooze_remaining: number;
  /** Een assistent mag T8-Lan bedienen (MCP); alleen hier in het venster te wijzigen. */
  mcp_enabled: boolean;
  /** Elke ingrijpende stap van een assistent eerst vragen. */
  mcp_ask: boolean;
};

export type SsidAction =
  | { type: "dhcp" }
  | { type: "static-ip"; value: string };

export type SsidRule = {
  ssid: string;
  action: SsidAction;
};

export type PingResult = {
  target: string;
  timestamp_ms: number;
  rtt_ms: number | null;
  error: string | null;
};

/** Eén ontdekt netwerkapparaat uit de netwerkscan. */
export type DeviceInfo = {
  ip: string;
  /** Merk ("Hikvision") of volledig productlabel ("Nx Witness V6.1"), of null. */
  brand: string | null;
  /** Typenummer ("DS-2CD2387G3-LIS2UY/SL"), los van het merk, of null. */
  model: string | null;
  /** Herkomst van merk en type, oplopend in betrouwbaarheid: 0 onbekend, 1 MAC-adres,
   *  2 ONVIF-naam, 3 ONVIF-hardware, 4 SADP, 5 het apparaat identificeerde zichzelf. */
  rank: number;
  is_camera: boolean;
  /** Optionele derde regel (bv. paneelnaam van een alarmsysteem), of null. */
  detail: string | null;
  /** Klikbare webinterface-URL, of null als er geen webpoort open staat. */
  web_url: string | null;
};

export type DhcpLease = {
  ip: string;
  mac: string;
  hostname: string | null;
  vendor: string | null;
  state: "offered" | "bound";
  since_ms: number;
  expires_ms: number;
};

export type DhcpStatus = {
  running: boolean;
  adapter: string | null;
  server_ip: string | null;
  pool: string | null;
  /** true zodra de socket op het server-IP luistert (adapter heeft link + IP). */
  listening: boolean;
  leases: DhcpLease[];
  error: string | null;
  /** Gevuld als de server op een eigen WiFi-hotspot draait. */
  hotspot: HotspotInfo | null;
  /** De andere DHCP-server waardoor de onze niet startte of vanzelf stopte. */
  rival: string | null;
};

export const ipc = {
  getAdapters: () => invoke<AdapterInfo[]>("get_adapters"),
  getCurrentStatus: (adapter_name?: string) =>
    invoke<CurrentStatus>("get_current_status", { adapterName: adapter_name }),
  switchToDhcp: (adapter_name: string) =>
    invoke<void>("switch_to_dhcp", { adapterName: adapter_name }),
  dhcpRenew: (adapter_name: string) =>
    invoke<void>("dhcp_renew", { adapterName: adapter_name }),
  switchToStatic: (adapter_name: string, ip_addr: string) =>
    invoke<void>("switch_to_static", { adapterName: adapter_name, ipAddr: ip_addr }),
  checkIpConflict: (ip: string) =>
    invoke<string | null>("check_ip_conflict", { ip }),
  /** Scan via de adapter met dit IP. Zonder `target` het eigen subnet (uit het masker),
   *  met `target` een ander subnet ("192.168.101.0/24"). */
  scanDevices: (adapter_ip: string, subnet_mask: string | null, target: string | null) =>
    invoke<void>("scan_devices", { adapterIp: adapter_ip, subnetMask: subnet_mask, target }),
  listWifiNetworks: () => invoke<string[]>("list_wifi_networks"),
  /** Bewaart de wijziging en zet de sneltoetsen opnieuw; geeft de toetsen die niet lukten. */
  updateHotkeys: (changes: Partial<Settings>) =>
    invoke<string[]>("update_hotkeys", { changes }),
  /** Sneltoetsen even uit terwijl er een nieuwe wordt vastgelegd. */
  pauseHotkeys: (paused: boolean) => invoke<void>("pause_hotkeys", { paused }),
  loadSettings: () => invoke<Settings>("load_settings"),
  /**
   * Alleen via `lib/settings.ts`: stuurt de gewijzigde velden en hoe die waren, geeft het geheel terug.
   * `null` als zo'n veld intussen anders is; dan is er niets bewaard.
   */
  saveSettings: (changes: Partial<Settings>, was: Partial<Settings>) =>
    invoke<Settings | null>("save_settings", { changes, was }),
  hasUndo: () => invoke<PreviousConfig | null>("has_undo"),
  hasRedo: () => invoke<PreviousConfig | null>("has_redo"),
  undoLastSwitch: () => invoke<PreviousConfig>("undo_last_switch"),
  redoLastSwitch: () => invoke<PreviousConfig>("redo_last_switch"),
  ssidWatcherSetEnabled: (enabled: boolean) =>
    invoke<void>("ssid_watcher_set_enabled", { enabled }),
  pingStart: (target: string) => invoke<void>("ping_start", { target }),
  pingStop: () => invoke<void>("ping_stop"),
  dnsPing: (target: string) => invoke<PingResult>("dns_ping", { target }),
  openExternal: (url: string) => invoke<void>("open_external", { url }),
  saveWindowPosition: () => invoke<void>("save_window_position"),
  setAutostart: (enabled: boolean) => invoke<void>("set_autostart", { enabled }),
  autostartRegistered: () => invoke<boolean>("autostart_registered"),
  /** [opdracht voor Claude Code, stuk voor claude_desktop_config.json van Claude Desktop] */
  mcpCommand: () => invoke<[string, string]>("mcp_command"),
  /** `besideRival`: de gebruiker wil naast een andere DHCP-server draaien. */
  dhcpStart: (adapter_name: string, config: DhcpConfig, besideRival = false) =>
    invoke<DhcpStatus>("dhcp_start", { adapterName: adapter_name, config, besideRival }),
  dhcpStop: () => invoke<DhcpStatus>("dhcp_stop"),
  dhcpStatus: () => invoke<DhcpStatus>("dhcp_status"),
  hotspotStart: (
    ssid: string,
    password: string,
    adapter: string | null,
    withDhcp: boolean,
    withInternet: boolean,
    config: DhcpConfig,
  ) =>
    invoke<DhcpStatus>("hotspot_start", { ssid, password, adapter, withDhcp, withInternet, config }),
  hotspotStop: () => invoke<DhcpStatus>("hotspot_stop"),
  hotspotCards: () => invoke<HotspotCard[]>("hotspot_cards"),
  hotspotSetInternet: (enabled: boolean) =>
    invoke<DhcpStatus>("hotspot_set_internet", { enabled }),
  getAppVersion: () => invoke<string>("get_app_version"),
  showMainWindow: () => invoke<void>("show_main_window"),
};

export type PreviousConfig = {
  adapter_name: string;
  was_dhcp: boolean;
  ip: string | null;
  subnet: string | null;
  gateway: string | null;
  /** Met de hand ingestelde DNS-servers; leeg als ze van de DHCP-server kwamen. */
  dns: string[] | null;
};

/** De eigen DHCP-server stopte omdat er een andere bij kwam. */
export type DhcpRivalEvent = { ip: string; adapter: string };

export type SwitchResultEvent = {
  ok: boolean;
  msg: string;
  trigger?: string;
};

/** Effective [primary, secondary] DNS for the configured preset. */
export function dnsServers(settings: Settings): [string, string] {
  const d = settings.dns;
  if (d.preset !== "custom") return DNS_PRESET_SERVERS[d.preset];
  return [d.custom_primary ?? "", d.custom_secondary ?? ""];
}

/** Primary DNS server IP for the configured preset (used for the health ping). */
export function dnsPrimary(settings: Settings): string | null {
  const [primary] = dnsServers(settings);
  return primary && isValidIpv4(primary) ? primary : null;
}
