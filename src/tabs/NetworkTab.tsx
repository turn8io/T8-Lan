import { useState } from "react";
import { useStore, flash } from "../store";
import { ipc } from "../lib/ipc";
import { t, type TKey } from "../lib/i18n";
import { isRange } from "../lib/ip";
import { changeSettings } from "../lib/settings";
import DeviceList from "../components/DeviceList";

/** Wat de scan minder laat vinden. Een nieuwere kern kan een code sturen die hier niet staat. */
const WARNINGS: Partial<Record<string, TKey>> = {
  sadp: "network.warn.sadp",
  firewall: "network.warn.firewall",
  routed: "network.warn.routed",
};

/**
 * Netwerkscan: één knop bovenaan die ook de voortgang toont, met het aantal gevonden
 * apparaten en camera's eronder. Resultaten komen live binnen via `lib/scan.ts`.
 */
export default function NetworkTab() {
  const status = useStore((s) => s.status);
  const settings = useStore((s) => s.settings);
  // Scan results live in the store so they survive navigating to another tab and back.
  const devices = useStore((s) => s.scanDevices);
  const scanned = useStore((s) => s.scanDone);
  const setScanned = useStore((s) => s.setScanDone);
  const pct = useStore((s) => s.scanPct);
  const resetScan = useStore((s) => s.resetScan);
  const warnings = useStore((s) => s.scanWarnings);
  const target = useStore((s) => s.scanTarget);
  const setTarget = useStore((s) => s.setScanTarget);
  const scanning = useStore((s) => s.scanning);
  const setScanning = useStore((s) => s.setScanning);
  const [menuOpen, setMenuOpen] = useState(false);
  const [draft, setDraft] = useState("");
  const ranges = settings?.scan_ranges ?? [];

  const onScan = async () => {
    const adapter = status?.adapter;
    const baseIp = adapter?.current_ip;
    if (!adapter || !baseIp) {
      flash(t("network.noCurrentIp"), "warn");
      return;
    }
    resetScan();
    setScanned(true);
    setScanning(true);
    try {
      await ipc.scanDevices(baseIp, adapter.current_subnet, target.trim() || null);
    } catch (e) {
      flash(String(e), "err");
      setScanning(false);
    }
  };

  const saveRanges = (change: (ranges: string[]) => string[]) =>
    changeSettings((s) => ({ scan_ranges: change(s.scan_ranges) }));

  const choose = (range: string) => {
    setTarget(range);
    setMenuOpen(false);
  };

  // Een nieuw bereik bewaren en meteen kiezen. De backend controleert het bereik bij de
  // scan nog eens; hier vangen we alleen de tikfout af vóór die in de lijst staat.
  const addRange = async () => {
    const range = draft.replace(/\s+/g, "");
    if (!isRange(range)) {
      flash(t("network.rangeInvalid"), "warn");
      return;
    }
    if (!(await saveRanges((all) => (all.includes(range) ? all : [...all, range])))) return;
    setDraft("");
    choose(range);
  };

  const removeRange = async (range: string) => {
    const saved = await saveRanges((all) => all.filter((r) => r !== range));
    if (saved && target === range) setTarget("");
  };

  const cameraCount = devices.filter((d) => d.is_camera).length;

  let label: string;
  if (scanning) {
    label = `${t("network.scanning")} ${pct}%`;
  } else if (scanned) {
    label = t("network.again");
  } else {
    label = t("network.scan");
  }

  return (
    <section className="tab-content">
      <div className="network-scan-bar">
        <div className="scan-split">
          <button
            className="btn btn--primary btn--full btn--compact network-scan-btn"
            disabled={scanning}
            onClick={onScan}
          >
            {label}
          </button>
          <button
            className="btn btn--primary btn--compact scan-split__caret"
            aria-label={t("network.chooseRange")}
            aria-expanded={menuOpen}
            disabled={scanning}
            onClick={() => setMenuOpen((open) => !open)}
          >
            <Caret />
          </button>
        </div>
        {target && !menuOpen && <span className="scan-range mono">{target}</span>}

        {menuOpen && (
          <div className="scan-menu">
            <button
              className={`cselect__opt ${target === "" ? "is-selected" : ""}`}
              onClick={() => choose("")}
            >
              {t("network.ownSubnet")}
            </button>
            {ranges.map((range) => (
              <div key={range} className="scan-menu__row">
                <button
                  className={`cselect__opt mono ${target === range ? "is-selected" : ""}`}
                  onClick={() => choose(range)}
                >
                  {range}
                </button>
                <button
                  className="scan-menu__remove"
                  aria-label={t("adapter.remove")}
                  onClick={() => removeRange(range)}
                >
                  ×
                </button>
              </div>
            ))}
            <div className="scan-menu__row">
              <input
                className="input mono"
                value={draft}
                placeholder="192.168.101.1-254"
                spellCheck={false}
                autoFocus
                onChange={(e) => setDraft(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") addRange();
                }}
              />
              <button className="btn btn--ghost btn--compact" onClick={addRange}>
                {t("network.rangeAdd")}
              </button>
            </div>
          </div>
        )}
      </div>

      {warnings.map((code) => (
        <p key={code} className={code === "routed" ? "hint" : "hint hint--err"}>
          {WARNINGS[code] ? t(WARNINGS[code]) : t("network.warn.other").replace("{code}", code)}
        </p>
      ))}

      {scanned && !scanning && devices.length === 0 && (
        <p className="hint">{t("network.noDevices")}</p>
      )}

      {devices.length > 0 && (
        <p className="hint">
          {t("network.found").replace("{n}", String(devices.length)).replace("{c}", String(cameraCount))}
        </p>
      )}

      <DeviceList devices={devices} />
    </section>
  );
}

const Caret = () => (
  <svg viewBox="0 0 12 12" width="10" height="10" fill="currentColor" aria-hidden="true">
    <path d="M2 4 L10 4 L6 9 Z" />
  </svg>
);
