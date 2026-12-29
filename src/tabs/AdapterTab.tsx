import { useMemo, useState } from "react";
import { type Check } from "../components/DraftInput";
import IpCombobox from "../components/IpCombobox";
import Select from "../components/Select";
import { applyStaticIp, runSwitch } from "../lib/actions";
import { t } from "../lib/i18n";
import { isHostIp } from "../lib/ip";
import { ipc, type RecentIp } from "../lib/ipc";
import { changeSettings } from "../lib/settings";
import AddressCard from "./adapter/AddressCard";
import { chooseAdapter, useAdapter, useAdapterList } from "./adapter/useAdapter";

export default function AdapterTab() {
  const adapter = useAdapter();
  const adapters = useAdapterList();
  const [ipInput, setIpInput] = useState("");
  const { name, isDhcp, subnet, settings, blocked } = adapter;
  const gone = adapter.problem === "gone";
  const recents = (name && settings?.recent_ips_by_adapter[name]) || [];
  const ipCheck: Check = { ok: (v) => isHostIp(v, subnet), error: "invalid.ip" };

  // Connected adapters first (nearly always the one you want), keeping the
  // original order within each group because Array.sort is stable. The dot
  // repeats the state in color so it reads at a glance; the "(down)" text
  // stays as the readable fallback.
  const adapterOptions = useMemo(
    () =>
      [...adapters]
        .sort((a, b) => Number(b.is_up) - Number(a.is_up))
        .map((a) => ({
          value: a.friendly_name,
          label: `${a.kind === "wifi" ? "📶" : "🔌"} ${a.friendly_name}`,
          note: a.is_up ? undefined : t("adapter.down"),
          dot: a.is_up ? ("on" as const) : ("off" as const),
        })),
    [adapters],
  );

  const applyIp = async (ip: string) => {
    if (!name) return;
    await runSwitch(async () => {
      await applyStaticIp(name, ip);
      setIpInput("");
    });
  };

  const changeRecents = (change: (list: RecentIp[]) => RecentIp[]) => {
    if (!name) return;
    void changeSettings((s) => ({
      recent_ips_by_adapter: {
        ...s.recent_ips_by_adapter,
        [name]: change(s.recent_ips_by_adapter[name] ?? []),
      },
    }));
  };

  return (
    <section className="tab-content">
      <div className="tile">
        <span className="tile__label">{t("adapter.card")}</span>
        <div className="tile__control">
          <Select
            wide
            value={name ?? ""}
            options={adapterOptions}
            onChange={chooseAdapter}
            placeholder={t("adapter.choose")}
          />
        </div>
      </div>

      <AddressCard adapter={adapter} ipCheck={ipCheck} onApplyIp={applyIp} />

      <div className="tile">
        <span className="tile__label">{t("adapter.setStatic")}</span>
        <div className="tile__control">
          <IpCombobox
            value={ipInput}
            onChange={setIpInput}
            recents={recents}
            onApply={applyIp}
            onEditLabel={(ip, label) =>
              changeRecents((list) => list.map((r) => (r.ip === ip ? { ...r, label: label || null } : r)))
            }
            onRemove={(ip) => changeRecents((list) => list.filter((r) => r.ip !== ip))}
            valid={ipInput === "" || ipCheck.ok(ipInput)}
            disabled={blocked || gone}
          />
        </div>
      </div>

      {!isDhcp && !gone && (
        <button
          className="btn btn--ghost btn--full"
          disabled={blocked}
          onClick={() => runSwitch(() => ipc.switchToDhcp(name!))}
        >
          {t("adapter.toDhcp")}
        </button>
      )}
    </section>
  );
}
