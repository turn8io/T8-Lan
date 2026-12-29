import { useStore, flash } from "../store";
import { ipc, type Settings } from "./ipc";
import { t } from "./i18n";

/**
 * Lezen en bewaren van de instellingen. Elke wijziging begint bij wat er nu bewaard staat en
 * stuurt alleen de gewijzigde velden: ook een wissel en het systeemvak schrijven, en een oude
 * kopie uit het venster zou dat weer wissen. Alles loopt op volgorde, een voor een.
 */

type Changes = Partial<Omit<Settings, "window">>;

let queue: Promise<unknown> = Promise.resolve();

function inTurn<T>(job: () => Promise<T>): Promise<T> {
  const result = queue.then(job);
  queue = result.catch(() => {});
  return result;
}

/** Instellingen opnieuw lezen; `null` als dat niet lukt. */
export function reloadSettings(): Promise<Settings | null> {
  return inTurn(async () => {
    try {
      const settings = await ipc.loadSettings();
      useStore.getState().setSettings(settings);
      return settings;
    } catch (e) {
      useStore.getState().setSettingsError(String(e));
      return null;
    }
  });
}

/** De instellingen nadat alle lopende wijzigingen bewaard zijn. */
export function savedSettings(): Promise<Settings | null> {
  return inTurn(async () => useStore.getState().settings);
}

/**
 * Bewaar wat `change` teruggeeft. Lukt dat niet, dan ziet de gebruiker de fout en blijft het
 * venster tonen wat er echt bewaard is. `true` als het bewaard is.
 */
export function changeSettings(change: (saved: Settings) => Changes): Promise<boolean> {
  return store(change, (changes) => ipc.saveSettings(changes));
}

/** Als `changeSettings`, en zet de sneltoetsen opnieuw. */
export function changeHotkeys(change: (saved: Settings) => Changes): Promise<boolean> {
  return store(change, async (changes) => {
    const taken = await ipc.updateHotkeys(changes);
    if (taken.length > 0) flash(t("auto.hotkeyTaken").replace("{keys}", taken.join(", ")), "warn");
    return ipc.loadSettings();
  });
}

function store(
  change: (saved: Settings) => Changes,
  save: (changes: Changes) => Promise<Settings>,
): Promise<boolean> {
  return inTurn(async () => {
    try {
      const changes = change(await ipc.loadSettings());
      if (Object.keys(changes).length > 0) useStore.getState().setSettings(await save(changes));
      return true;
    } catch (e) {
      flash(`${t("common.saveFailed")} ${String(e)}`, "err");
      return false;
    }
  });
}
