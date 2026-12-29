import { type Check } from "../../components/DraftInput";
import EditValue from "../../components/EditValue";
import { isHostIp, isMask } from "../../lib/ip";
import { t, type TKey } from "../../lib/i18n";
import type { DhcpConfig } from "../../lib/ipc";

/** De velden die als tekst te bewerken zijn. */
type TextField = "server_ip" | "pool_start" | "pool_size" | "subnet" | "hotspot_ssid" | "hotspot_password";

const ADDRESS: Check = { ok: (v) => isHostIp(v), error: "invalid.ip" };
export const PASSWORD: Check = { ok: (v) => v.length >= 8 && v.length <= 63, error: "dhcp.passwordShort" };

const FIELDS: Record<TextField, { label: TKey; check: Check; maxLength: number }> = {
  server_ip: { label: "dhcp.serverIp", check: ADDRESS, maxLength: 15 },
  pool_start: { label: "dhcp.poolStart", check: ADDRESS, maxLength: 15 },
  pool_size: {
    label: "dhcp.poolSize",
    check: { ok: (v) => /^\d+$/.test(v) && +v >= 1 && +v <= 1000, error: "invalid.pool" },
    maxLength: 15,
  },
  subnet: { label: "dhcp.subnet", check: { ok: isMask, error: "invalid.mask" }, maxLength: 15 },
  hotspot_ssid: {
    label: "dhcp.ssid",
    check: { ok: (v) => v.length >= 1 && v.length <= 32, error: "invalid.ssid" },
    maxLength: 32,
  },
  hotspot_password: { label: "dhcp.password", check: PASSWORD, maxLength: 63 },
};

type Props = {
  field: TextField;
  cfg: DhcpConfig;
  /** Wat er staat als er niet bewerkt wordt; standaard de waarde zelf. */
  shown?: string;
  locked: boolean;
  persist: (patch: Partial<DhcpConfig>) => Promise<boolean>;
};

/** Een instelling van de DHCP-server of de hotspot als regel in de kaart. */
export default function ConfigRow({ field, cfg, shown, locked, persist }: Props) {
  const { label, check, maxLength } = FIELDS[field];
  return (
    <div className="status-card__row">
      <span className="status-line__key">{t(label)}</span>
      <EditValue
        value={String(cfg[field])}
        shown={shown}
        check={check}
        locked={locked}
        maxLength={maxLength}
        onSave={(v) => persist({ [field]: field === "pool_size" ? Number(v) : v })}
      />
    </div>
  );
}
