import { useEffect, useState } from "react";
import { useStore, flash } from "../store";
import { ipc } from "../lib/ipc";
import { t, LANGUAGES, type LangSetting } from "../lib/i18n";
import { changeHotkeys, changeSettings, reloadSettings } from "../lib/settings";
import Loading from "../components/Loading";
import Toggle from "../components/Toggle";
import HotkeyInput from "../components/HotkeyInput";
import Select from "../components/Select";
import { copyWithNotice } from "../lib/clipboard";

export default function AutomationTab() {
  const settings = useStore((s) => s.settings);
  const [autostartBusy, setAutostartBusy] = useState(false);
  const mcpLast = useStore((s) => s.mcpLast);
  const [mcpLines, setMcpLines] = useState<[string, string] | null>(null);
  useEffect(() => {
    ipc.mcpCommand().then(setMcpLines).catch(() => {});
  }, []);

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
      <p className="hint">{t("auto.hotkeysNote")}</p>

      {/* Een assistent (MCP): aan of uit en het vragen kunnen alleen hier, nooit via de assistent zelf. */}
      <div className="status-card">
        <div className="hk-row">
          <span className="status-line__key">{t("auto.mcp")}</span>
          <Toggle
            on={settings.mcp_enabled}
            onChange={() => changeSettings((s) => ({ mcp_enabled: !s.mcp_enabled }))}
            aria-label={t("auto.mcp")}
          />
        </div>
        <div className="hk-row" data-disabled={!settings.mcp_enabled}>
          <span className="status-line__key">{t("auto.mcpAsk")}</span>
          <Toggle
            on={settings.mcp_ask}
            onChange={() => changeSettings((s) => ({ mcp_ask: !s.mcp_ask }))}
            aria-label={t("auto.mcpAsk")}
          />
        </div>
      </div>
      {settings.mcp_enabled && (
        <>
          <p className="hint">{t("auto.mcpNote")}</p>
          {mcpLines &&
            [
              { label: "Claude Code", text: mcpLines[0] },
              { label: t("auto.mcpDesktop"), text: mcpLines[1] },
            ].map((line) => (
              <div className="hk-row" key={line.label}>
                <span className="status-line__key">{line.label}</span>
                <code className="mcp-command">{line.text}</code>
                <button type="button" className="btn btn--ghost" onClick={() => void copyWithNotice(line.text)}>
                  {t("auto.mcpCopy")}
                </button>
              </div>
            ))}
          {!settings.mcp_ask && <p className="hint">{t("auto.mcpAskOff")}</p>}
          <p className="hint">{t("auto.mcpAskNote")}</p>
          <p className="hint">
            {mcpLast
              ? t("auto.mcpLast")
                  .replace("{tool}", mcpLast.fout ? `${mcpLast.tool} (${t("auto.mcpFailed")})` : mcpLast.tool)
                  .replace("{time}", new Date(mcpLast.om).toLocaleTimeString())
              : t("auto.mcpNone")}
          </p>
        </>
      )}
    </section>
  );
}
