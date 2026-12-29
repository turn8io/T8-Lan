import { type MouseEvent } from "react";
import { copyWithNotice } from "../lib/clipboard";
import { t } from "../lib/i18n";
import { useStore } from "../store";
import Tooltip from "./Tooltip";
import { IconCopy, IconPing } from "./icons";

/** De knoppen "ping" en "kopieer" achter een adres in een lijst. */
export default function IpActions({ ip }: { ip: string }) {
  const requestPing = useStore((s) => s.requestPing);
  // De rij eromheen kan zelf ook klikbaar zijn; een knop opent die niet.
  const only = (action: () => void) => (e: MouseEvent) => {
    e.stopPropagation();
    action();
  };
  return (
    <span className="device-actions">
      <Tooltip text={t("network.pingDevice")} side="top" delay={300}>
        <button
          className="device-copy device-ping"
          aria-label={t("network.pingDevice")}
          onClick={only(() => requestPing(ip))}
        >
          <IconPing size={14} />
        </button>
      </Tooltip>
      <Tooltip text={t("network.copyIp")} side="top" delay={300}>
        <button
          className="device-copy"
          aria-label={t("network.copyIp")}
          onClick={only(() => void copyWithNotice(ip))}
        >
          <IconCopy size={14} />
        </button>
      </Tooltip>
    </span>
  );
}
