import { useEffect, useState } from "react";
import { useStore, flash } from "../store";
import { ipc, type SsidRule } from "../lib/ipc";
import { isHostIp } from "../lib/ip";
import { changeSettings } from "../lib/settings";
import { t } from "../lib/i18n";
import DraftInput, { type Check } from "../components/DraftInput";
import Loading from "../components/Loading";
import Select from "../components/Select";

const RULE_IP: Check = { ok: (v) => v === "" || isHostIp(v), error: "invalid.ip" };

/** Zet het volgen van WiFi-netwerken aan of uit; alleen nodig zolang er regels zijn. */
const watch = (on: boolean) =>
  ipc.ssidWatcherSetEnabled(on).catch((e) => flash(String(e), "err"));

export default function WifiTab() {
  const settings = useStore((s) => s.settings);
  const [networks, setNetworks] = useState<string[]>([]);

  useEffect(() => {
    ipc.listWifiNetworks().then(setNetworks).catch(() => setNetworks([]));
  }, []);

  if (!settings) return <Loading />;

  const setRules = (change: (rules: SsidRule[]) => SsidRule[]) =>
    changeSettings((s) => ({ ssid_rules: change(s.ssid_rules) }));

  const addRule = async () => {
    const saved = await setRules((rules) => [...rules, { ssid: "", action: { type: "dhcp" } }]);
    if (saved && settings.ssid_rules.length === 0) await watch(true);
  };

  const updateRule = (idx: number, patch: Partial<SsidRule>) =>
    setRules((rules) => rules.map((r, i) => (i === idx ? { ...r, ...patch } : r)));

  const removeRule = async (idx: number) => {
    const saved = await setRules((rules) => rules.filter((_, i) => i !== idx));
    if (saved && settings.ssid_rules.length === 1) await watch(false);
  };

  return (
    <section className="tab-content">
      <div className="field">
        <span className="field__label">
          {t("auto.ssidRules")} ({settings.ssid_rules.length})
        </span>
        <p className="hint">{t("auto.ssidInfo")}</p>
        <datalist id="ssid-networks">
          {networks.map((n) => (
            <option key={n} value={n} />
          ))}
        </datalist>
        <ul className="ssid-list">
          {settings.ssid_rules.map((rule, idx) => (
            <SsidRow
              key={idx}
              rule={rule}
              onChange={(patch) => updateRule(idx, patch)}
              onRemove={() => removeRule(idx)}
            />
          ))}
        </ul>
        <button className="btn btn--ghost btn--full btn--compact" onClick={addRule}>
          {t("auto.addRule")}
        </button>
        {networks.length > 0 && settings.ssid_rules.length > 0 && (
          <p className="hint">
            {networks.length} {t("auto.networksInRange")}
          </p>
        )}
      </div>
    </section>
  );
}

function SsidRow({
  rule,
  onChange,
  onRemove,
}: {
  rule: SsidRule;
  onChange: (patch: Partial<SsidRule>) => Promise<boolean>;
  onRemove: () => void;
}) {
  const isStatic = rule.action.type === "static-ip";
  const ipVal = isStatic ? (rule.action as { value: string }).value : "";

  return (
    <li className="ssid-card">
      <div className="ssid-card__top">
        <DraftInput
          className="input ssid-card__ssid"
          list="ssid-networks"
          placeholder={t("auto.ssidName")}
          value={rule.ssid}
          onSave={(ssid) => onChange({ ssid })}
        />
        <Select
          className="ssid-card__action"
          value={rule.action.type}
          options={[
            { value: "dhcp", label: t("auto.dhcp") },
            { value: "static-ip", label: t("auto.static") },
          ]}
          onChange={(v) =>
            onChange({
              action: v === "dhcp" ? { type: "dhcp" } : { type: "static-ip", value: "" },
            })
          }
        />
        <button
          className="recent-item__close ssid-card__del"
          onClick={onRemove}
          aria-label={t("adapter.remove")}
        >
          ×
        </button>
      </div>
      {isStatic && (
        <DraftInput
          className="input mono ssid-card__ip"
          placeholder="192.168.1.100"
          value={ipVal}
          check={RULE_IP}
          onSave={(value) => onChange({ action: { type: "static-ip", value } })}
        />
      )}
    </li>
  );
}
