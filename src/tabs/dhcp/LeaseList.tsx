import IpActions from "../../components/IpActions";
import type { DhcpLease } from "../../lib/ipc";
import { t } from "../../lib/i18n";

/** De uitgedeelde adressen; niets zolang er geen zijn. */
export default function LeaseList({ leases }: { leases: DhcpLease[] }) {
  if (leases.length === 0) return null;
  return (
    <>
      <span className="field__label">
        {t("dhcp.leases")} ({leases.length})
      </span>
      <ul className="device-list">
        {leases.map((l) => (
          <LeaseRow key={l.mac} lease={l} />
        ))}
      </ul>
    </>
  );
}

function LeaseRow({ lease }: { lease: DhcpLease }) {
  const sub = [lease.mac, lease.hostname].filter(Boolean).join(" · ");
  return (
    <li className={`device-row${lease.state === "offered" ? " device-row--offered" : ""}`}>
      <div className="device-row__main">
        <span className="device-ip">{lease.ip}</span>
        <IpActions ip={lease.ip} />
      </div>
      <span className="device-brand">{sub}</span>
      {lease.vendor && <span className="device-detail">{lease.vendor}</span>}
    </li>
  );
}
