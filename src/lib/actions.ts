import { ipc } from "./ipc";
import { isHostIp } from "./ip";
import { useStore, flash, confirmDialog } from "../store";
import { t } from "./i18n";
import { reloadSettings } from "./settings";

/** De status van de gekozen kaart, niet van de eerste die toevallig aan staat. */
export async function refreshStatus(): Promise<void> {
  const name = useStore.getState().settings?.selected_adapter?.friendly_name;
  const status = await ipc.getCurrentStatus(name);
  // Intussen een andere kaart gekozen: dit antwoord is dan van de vorige.
  if (useStore.getState().settings?.selected_adapter?.friendly_name !== name) return;
  useStore.getState().setStatus(status);
}

/**
 * Voer een wijziging op de netwerkkaart uit. Er loopt er altijd maar een, ook als pijl,
 * invoerveld en Undo vlak na elkaar worden aangeklikt; de rest wordt genegeerd. Daarna de
 * verse stand ophalen. Fouten komen als melding in beeld.
 */
export async function runSwitch(action: () => Promise<void>): Promise<void> {
  if (useStore.getState().switching) return;
  useStore.getState().setSwitching(true);
  try {
    await action();
    // De kaart heeft even nodig voordat Windows de nieuwe waarden teruggeeft.
    await new Promise((r) => setTimeout(r, 350));
    await reloadSettings();
    await refreshStatus();
  } catch (e) {
    flash(String(e), "err");
  } finally {
    useStore.getState().setSwitching(false);
  }
}

/**
 * Apply a static IP to an adapter, with an ARP-conflict confirmation.
 * Recents/DNS/gateway are handled by the backend. The success/error toast is
 * driven by the "switch-result" event, so callers should not toast themselves.
 */
export async function applyStaticIp(adapterName: string, ip: string): Promise<void> {
  const mask = useStore.getState().settings?.subnet;
  if (!isHostIp(ip, mask)) {
    flash(t("invalid.ip").replace("{value}", ip), "warn");
    return;
  }
  const conflictMac = await ipc.checkIpConflict(ip).catch(() => null);
  if (conflictMac) {
    const ok = await confirmDialog({
      title: t("conflict.title"),
      body: t("conflict.body").replace("{ip}", ip).replace("{mac}", conflictMac),
      confirmLabel: t("conflict.confirm"),
      cancelLabel: t("common.cancel"),
      danger: true,
    });
    if (!ok) return;
  }
  await ipc.switchToStatic(adapterName, ip);
}
