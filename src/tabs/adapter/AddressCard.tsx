import { useEffect, useState } from "react";
import { type Check } from "../../components/DraftInput";
import Tooltip from "../../components/Tooltip";
import { IconArrowDown, IconArrowUp } from "../../components/icons";
import { runSwitch } from "../../lib/actions";
import { t } from "../../lib/i18n";
import { gatewaysOf, isHostIp, isMask } from "../../lib/ip";
import { ipc } from "../../lib/ipc";
import { changeSettings } from "../../lib/settings";
import { useStore } from "../../store";
import AdapterProblem from "./AdapterProblem";
import ValueRow, { EMPTY, useCopied } from "./ValueRow";
import type { Adapter } from "./useAdapter";

type Props = { adapter: Adapter; ipCheck: Check; onApplyIp: (ip: string) => void };

/** De kaart met IP, subnet en gateway, of met wat er mis is. */
export default function AddressCard({ adapter, ipCheck, onApplyIp }: Props) {
  const { problem, busy } = adapter;
  const pulse = useSwitchPulse();
  return (
    <div className={`status-card ${pulse} ${problem ? "status-card--problem" : ""}`}>
      {busy && <span className="card-spinner" aria-label="bezig…" />}
      <div className={`status-card__body ${busy ? "is-fading" : ""}`}>
        {problem ? (
          <AdapterProblem adapter={adapter} problem={problem} />
        ) : (
          <AddressRows adapter={adapter} ipCheck={ipCheck} onApplyIp={onApplyIp} />
        )}
      </div>
    </div>
  );
}

/** DHCP shows the live adapter values; static shows the configured values. */
function AddressRows({ adapter, ipCheck, onApplyIp }: Props) {
  const { name, info, isDhcp, currentIp, subnet, settings, busy, blocked } = adapter;
  const mode = settings?.gateway_mode ?? "auto-first";
  const isLast = mode === "auto-last";
  const gateways = gatewaysOf(currentIp, subnet);
  const autoGateway = isLast ? gateways?.last : gateways?.first;
  const otherGateway = isLast ? gateways?.first : gateways?.last;
  const gatewayTip = t("adapter.gatewayTo").replace("{ip}", otherGateway ?? EMPTY);
  const gateway = (mode === "manual" ? settings?.gateway_manual : autoGateway) ?? EMPTY;

  // Een masker waarbij het huidige adres het eerste of laatste van het netwerk wordt, kan niet.
  const maskCheck: Check = {
    ok: (v) => isMask(v) && (!currentIp || isHostIp(currentIp, v)),
    error: "invalid.mask",
  };

  // Bewaar subnet of gateway en zet het huidige adres opnieuw, zodat de kaart ze overneemt.
  // do_static leest de zojuist bewaarde instellingen.
  const saveAndReapply = (changes: ReturnType<Parameters<typeof changeSettings>[0]>) =>
    void runSwitch(async () => {
      const saved = await changeSettings(() => changes);
      if (saved && !isDhcp && name && currentIp) await ipc.switchToStatic(name, currentIp);
    });

  const row = { readOnly: isDhcp, disabled: blocked, clip: useCopied() };
  return (
    <>
      <ValueRow
        {...row}
        label={t(isDhcp ? "adapter.nowDhcp" : "adapter.nowStatic")}
        shown={currentIp ?? EMPTY}
        check={ipCheck}
        placeholder="192.168.1.100"
        onSave={onApplyIp}
      />
      <ValueRow
        {...row}
        label={t("adapter.subnet")}
        shown={isDhcp ? info?.current_subnet ?? EMPTY : subnet}
        check={maskCheck}
        onSave={(v) => saveAndReapply({ subnet: v })}
      />
      <ValueRow
        {...row}
        label={t("adapter.gateway")}
        extra={
          !isDhcp && (
            <Tooltip text={gatewayTip} side="top" delay={300}>
              <button
                type="button"
                className="gw-arrow"
                aria-label={gatewayTip}
                disabled={busy || !gateways}
                onClick={() => saveAndReapply({ gateway_mode: isLast ? "auto-first" : "auto-last" })}
              >
                {isLast ? <IconArrowDown /> : <IconArrowUp />}
              </button>
            </Tooltip>
          )
        }
        shown={isDhcp ? info?.current_gateway ?? EMPTY : gateway}
        check={ipCheck}
        onSave={(v) => saveAndReapply({ gateway_mode: "manual", gateway_manual: v })}
      />
    </>
  );
}

/** Kort groen of rood oplichten na een wissel. */
function useSwitchPulse(): string {
  const pulse = useStore((s) => s.switchPulse);
  const [className, setClassName] = useState("");
  useEffect(() => {
    if (!pulse) return;
    // Only pulse for a fresh switch result — not when this tab is re-mounted
    // (e.g. switching back from another tab) with a stale pulse still in store.
    if (Date.now() - pulse.at > 1500) return;
    setClassName(pulse.kind === "ok" ? "status-card--ok" : "status-card--err");
    const timer = setTimeout(() => setClassName(""), 1300);
    return () => clearTimeout(timer);
  }, [pulse?.at, pulse?.kind]);
  return className;
}
