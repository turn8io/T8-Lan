import { useState } from "react";
import { useStore, flash } from "../store";
import { ipc } from "../lib/ipc";
import { t, LANGUAGES, type LangSetting } from "../lib/i18n";
import { changeHotkeys, changeSettings, reloadSettings } from "../lib/settings";
import Loading from "../components/Loading";
import Toggle from "../components/Toggle";
import HotkeyInput from "../components/HotkeyInput";
import Select from "../components/Select";

export default function AutomationTab() {
  const settings = useStore((s) => s.settings);
  const [autostartBusy, setAutostartBusy] = useState(false);

  if (!settings) return <Loading />;

  // Autostart: de backend beheert de Taakplanner-taak en bewaart de instelling als dat lukt.
  const toggleAutostart = async () => {
    setAutostartBusy(true);
    await ipc.setAutostart(!settings.autostart).catch((e) => flash(String(e), "err"));
    await reloadSettings();
    setAutostartBusy(false);
  };

  return (
    <section className="tab-content">
      <div className="status-card">
        <div className="hk-row">
          <span className="status-line__key">{t("settings.language")}</span>
          <Select
            className="lang-select"
            value={settings.language ?? "auto"}
            options={LANGUAGES.map((l) => ({ value: l.code, label: l.label }))}
            // App herleidt de effectieve taal uit de instellingen en bouwt het venster opnieuw op.
            onChange={(code) => changeSettings(() => ({ language: code as LangSetting }))}
          />
        </div>
        <div className="hk-row">
          <span className="status-line__key">{t("auto.autostart")}</span>
          <Toggle
            on={settings.autostart}
            disabled={autostartBusy}
            onChange={toggleAutostart}
            aria-label={t("auto.autostart")}
          />
        </div>
      </div>

      <div className="status-card">
        <div className="hk-row">
          <span className="status-line__key">{t("auto.hotkeysOn")}</span>
          <Toggle
            on={settings.global_hotkey_enabled}
            onChange={() => changeHotkeys((s) => ({ global_hotkey_enabled: !s.global_hotkey_enabled }))}
            aria-label={t("auto.hotkeysOn")}
          />
        </div>
        <div className="hk-row" data-disabled={!settings.global_hotkey_enabled}>
          <span className="status-line__key">{t("auto.toDhcp")}</span>
          <HotkeyInput
            value={settings.hotkey_dhcp}
            onChange={(combo) => changeHotkeys(() => ({ hotkey_dhcp: combo }))}
          />
        </div>
        <div className="hk-row" data-disabled={!settings.global_hotkey_enabled}>
          <span className="status-line__key">{t("auto.toLastStatic")}</span>
          <HotkeyInput
            value={settings.hotkey_static}
            onChange={(combo) => changeHotkeys(() => ({ hotkey_static: combo }))}
          />
        </div>
      </div>
    </section>
  );
}
