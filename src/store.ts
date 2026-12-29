import { create } from "zustand";
import type { Settings, CurrentStatus, DeviceInfo, DhcpStatus } from "./lib/ipc";

export type Flash = { msg: string; kind: "ok" | "err" | "warn" } | null;
export type SwitchPulse = { kind: "ok" | "err"; at: number } | null;
/** De laatste aanroep van een assistent (MCP); `om` in milliseconden. */
export type McpCall = { tool: string; fout: boolean; om: number } | null;

export type PingRequest = { ip: string; at: number } | null;

/** Een openstaande bevestigingsvraag (huisstijl-dialoog i.p.v. window.confirm). */
export type ConfirmChoice = "confirm" | "cancel" | "alt";

export type ConfirmRequest = {
  title: string;
  body: string;
  /** Zonder deze knop is het alleen een mededeling. */
  confirmLabel?: string;
  cancelLabel: string;
  /** Optionele derde keuze (bv. "10 starts niet tonen"); knoppen staan dan onder elkaar. */
  altLabel?: string;
  /** Rode, "enge" variant voor riskante acties. */
  danger?: boolean;
  resolve: (choice: ConfirmChoice) => void;
} | null;

type State = {
  settings: Settings | null;
  /** Waarom de instellingen niet te lezen waren; `null` als het goed ging. */
  settingsError: string | null;
  /** Er loopt een wijziging op een netwerkkaart (zie `runSwitch`). */
  switching: boolean;
  status: CurrentStatus | null;
  flash: Flash;
  switchPulse: SwitchPulse;
  mcpLast: McpCall;
  dnsAlive: boolean | null;
  dnsRtt: number | null;
  pingRequest: PingRequest;
  // Network-scan results persist across tab switches so they survive navigating away.
  scanDevices: DeviceInfo[];
  scanDone: boolean;
  scanning: boolean;
  scanPct: number;
  /** Codes van de backend voor wat de scan minder laat vinden ("sadp", "firewall", "routed"). */
  scanWarnings: string[];
  /** Door de monteur opgegeven subnet; leeg = het eigen subnet van de adapter. */
  scanTarget: string;
  dhcpStatus: DhcpStatus | null;
  /** Er loopt een opdracht voor de DHCP-server of hotspot; "looking" is zoeken naar een andere server.
   *  Staat hier omdat het door moet lopen als je intussen een ander tabblad opent. */
  dhcpJob: "looking" | "busy" | null;
  confirmReq: ConfirmRequest;
  setSettings: (s: Settings) => void;
  setSettingsError: (msg: string) => void;
  setSwitching: (v: boolean) => void;
  setStatus: (s: CurrentStatus) => void;
  setFlash: (f: Flash) => void;
  setSwitchPulse: (p: SwitchPulse) => void;
  setMcpLast: (c: McpCall) => void;
  setDnsHealth: (alive: boolean | null, rtt: number | null) => void;
  requestPing: (ip: string) => void;
  clearPingRequest: () => void;
  setScanDevices: (updater: DeviceInfo[] | ((prev: DeviceInfo[]) => DeviceInfo[])) => void;
  setScanDone: (v: boolean) => void;
  setScanning: (v: boolean) => void;
  setScanPct: (v: number) => void;
  addScanWarning: (code: string) => void;
  setScanTarget: (target: string) => void;
  resetScan: () => void;
  setDhcpStatus: (s: DhcpStatus | null) => void;
  setDhcpJob: (job: State["dhcpJob"]) => void;
  setConfirmReq: (r: ConfirmRequest) => void;
};

export const useStore = create<State>((set) => ({
  settings: null,
  settingsError: null,
  switching: false,
  status: null,
  flash: null,
  switchPulse: null,
  mcpLast: null,
  dnsAlive: null,
  dnsRtt: null,
  pingRequest: null,
  scanDevices: [],
  scanDone: false,
  scanning: false,
  scanPct: 0,
  scanWarnings: [],
  scanTarget: "",
  dhcpStatus: null,
  dhcpJob: null,
  confirmReq: null,
  setSettings: (settings) => set({ settings, settingsError: null }),
  setSettingsError: (settingsError) => set({ settingsError }),
  setSwitching: (switching) => set({ switching }),
  setStatus: (status) => set({ status }),
  setFlash: (flash) => set({ flash }),
  setSwitchPulse: (switchPulse) => set({ switchPulse }),
  setMcpLast: (mcpLast) => set({ mcpLast }),
  setDnsHealth: (dnsAlive, dnsRtt) => set({ dnsAlive, dnsRtt }),
  requestPing: (ip) => set({ pingRequest: { ip, at: Date.now() } }),
  clearPingRequest: () => set({ pingRequest: null }),
  setScanDevices: (updater) =>
    set((s) => ({
      scanDevices: typeof updater === "function" ? updater(s.scanDevices) : updater,
    })),
  setScanDone: (scanDone) => set({ scanDone }),
  setScanning: (scanning) => set({ scanning }),
  setScanPct: (scanPct) => set({ scanPct }),
  addScanWarning: (code) =>
    set((s) => (s.scanWarnings.includes(code) ? s : { scanWarnings: [...s.scanWarnings, code] })),
  setScanTarget: (scanTarget) => set({ scanTarget }),
  resetScan: () => set({ scanDevices: [], scanDone: false, scanPct: 0, scanWarnings: [] }),
  setDhcpStatus: (dhcpStatus) => set({ dhcpStatus }),
  setDhcpJob: (dhcpJob) => set({ dhcpJob }),
  setConfirmReq: (confirmReq) => set({ confirmReq }),
}));

let flashTimer: number | undefined;
/** Show a transient in-app status message. Stays longer when there is more to read. */
export function flash(msg: string, kind: "ok" | "err" | "warn" = "ok") {
  useStore.getState().setFlash({ msg, kind });
  if (flashTimer) window.clearTimeout(flashTimer);
  flashTimer = window.setTimeout(() => useStore.getState().setFlash(null), Math.max(3500, msg.length * 70));
}

/**
 * Vraag de gebruiker om bevestiging via de huisstijl-dialoog (<ConfirmHost/> in App).
 * Resolvet met true (bevestigd) of false (geannuleerd / Escape / klik buiten).
 */
export function confirmDialog(opts: Omit<NonNullable<ConfirmRequest>, "resolve">): Promise<boolean> {
  return askDialog(opts).then((c) => c === "confirm");
}

let lastDialog: Promise<unknown> = Promise.resolve();

/**
 * Als `confirmDialog`, maar geeft de gekozen knop terug (voor dialogen met drie keuzes).
 * Staat er al een vraag open, dan komt deze erna; een antwoord hoort altijd bij wat er stond.
 */
export function askDialog(opts: Omit<NonNullable<ConfirmRequest>, "resolve">): Promise<ConfirmChoice> {
  const answer = lastDialog.then(
    () => new Promise<ConfirmChoice>((resolve) => useStore.getState().setConfirmReq({ ...opts, resolve })),
  );
  lastDialog = answer;
  return answer;
}
