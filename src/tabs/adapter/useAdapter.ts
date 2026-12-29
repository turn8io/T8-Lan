import { useEffect, useState } from "react";
import { useStore, flash } from "../../store";
import { ipc, type AdapterInfo } from "../../lib/ipc";
import { refreshStatus } from "../../lib/actions";
import { changeSettings } from "../../lib/settings";
import { examplesFor } from "./examples";

const REFRESH_MS = 3000;

export type Problem = "gone" | "down" | "nolease";

const selected = (friendlyName: string) => ({
  selected_adapter: { friendly_name: friendlyName, luid: null },
});

export const chooseAdapter = (friendlyName: string) => changeSettings(() => selected(friendlyName));

/** De gekozen netwerkkaart en zijn stand, zoals de hele tab die gebruikt. */
export function useAdapter() {
  const status = useStore((s) => s.status);
  const settings = useStore((s) => s.settings);
  const busy = useStore((s) => s.switching);

  const name = settings?.selected_adapter?.friendly_name ?? null;
  const isDhcp = status?.adapter?.is_dhcp ?? false;
  const currentIp = status?.adapter?.current_ip ?? null;

  // De kaart toont een probleem in plaats van waarden als er niets te tonen valt: geen
  // link, of DHCP zonder server (dan geeft Windows een 169.254-noodadres, APIPA, dat een
  // monteur anders voor een echt IP aanziet).
  // Een kaart die er niet meer is (usb-kaart eruit) heeft geen waarden om te tonen of te wijzigen.
  const gone = name !== null && status !== null && status.adapter === null;
  const down = status?.adapter != null && !status.adapter.is_up;
  const noLease = isDhcp && (currentIp === null || currentIp.startsWith("169.254."));
  const problem: Problem | null = gone ? "gone" : down ? "down" : noLease ? "nolease" : null;

  return {
    name,
    info: status?.adapter ?? null,
    isDhcp,
    currentIp,
    subnet: settings?.subnet ?? "255.255.255.0",
    settings,
    problem,
    /** Er loopt een wissel, of er is geen kaart om iets aan te wijzigen. */
    blocked: busy || !name,
    busy,
  };
}

export type Adapter = ReturnType<typeof useAdapter>;

/** Alle netwerkkaarten. Kiest er een als er nog geen gekozen is en houdt de stand bij. */
export function useAdapterList(): AdapterInfo[] {
  const settings = useStore((s) => s.settings);
  const [adapters, setAdapters] = useState<AdapterInfo[]>([]);
  const selectedName = settings?.selected_adapter?.friendly_name ?? null;

  // First run: auto-select a default adapter (active Ethernet, else first active,
  // else first) so the user lands on a working adapter — and so the example IPs
  // below get seeded into its recents.
  useEffect(() => {
    if (!settings || selectedName || adapters.length === 0) return;
    const pick =
      adapters.find((a) => a.kind === "ethernet" && a.is_up) ||
      adapters.find((a) => a.is_up) ||
      adapters[0];
    void changeSettings((s) => (s.selected_adapter ? {} : selected(pick.friendly_name)));
  }, [settings, selectedName, adapters]);

  // Seed the two example IPs once (so they appear initially but can be deleted
  // permanently afterwards), and backfill their labels if a still-present
  // example lost its name in an earlier version. Both steps are idempotent.
  useEffect(() => {
    if (!settings || !selectedName || !examplesFor(settings, selectedName)) return;
    void changeSettings((s) => examplesFor(s, selectedName) ?? {});
  }, [settings, selectedName]);

  useEffect(() => {
    ipc.getAdapters().then(setAdapters).catch((e) => flash(String(e), "err"));
    refreshStatus().catch((e) => flash(String(e), "err"));
    const id = setInterval(() => void refreshStatus().catch(() => {}), REFRESH_MS);
    return () => clearInterval(id);
  }, [selectedName]);

  return adapters;
}
