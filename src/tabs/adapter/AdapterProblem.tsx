import { type ReactNode } from "react";
import { ipc } from "../../lib/ipc";
import { runSwitch } from "../../lib/actions";
import { t } from "../../lib/i18n";
import type { Adapter, Problem } from "./useAdapter";

/** Wat er mis is met de kaart en wat de monteur kan doen, op de plek van de waarden. */
export default function AdapterProblem({ adapter, problem }: { adapter: Adapter; problem: Problem }) {
  const { name, currentIp, isDhcp } = adapter;
  switch (problem) {
    case "gone":
      return (
        <Message
          title={t("adapter.goneTitle")}
          text={t("adapter.goneText").replace("{adapter}", name ?? "")}
        />
      );
    case "down":
      return (
        <Message title={t("adapter.downTitle")} text={t("adapter.downText")}>
          {!isDhcp && currentIp && <Note text={t("adapter.configured").replace("{ip}", currentIp)} />}
        </Message>
      );
    case "nolease":
      return (
        <Message title={t("adapter.noIpTitle")} text={t("adapter.noIpText")}>
          {currentIp && <Note text={t("adapter.apipa").replace("{ip}", currentIp)} />}
          <button
            className="btn btn--ghost btn--full"
            disabled={adapter.blocked}
            onClick={() => runSwitch(() => ipc.dhcpRenew(name!))}
          >
            {t("adapter.renew")}
          </button>
        </Message>
      );
  }
}

function Message({ title, text, children }: { title: string; text: string; children?: ReactNode }) {
  return (
    <div className="status-problem">
      <span className="status-problem__title">{title}</span>
      <span className="status-problem__text">{text}</span>
      {children}
    </div>
  );
}

const Note = ({ text }: { text: string }) => <span className="status-problem__note mono">{text}</span>;
