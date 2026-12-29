import { listen } from "@tauri-apps/api/event";

/**
 * Luister naar een gebeurtenis van de kern en geef de functie terug die ermee stopt. Stoppen
 * werkt ook als het aanmelden nog loopt; anders bleef de luisteraar dan voor altijd staan.
 */
export function subscribe<T>(event: string, handler: (payload: T) => void): () => void {
  let active = true;
  const stop = listen<T>(event, (e) => active && handler(e.payload));
  return () => {
    active = false;
    void stop.then((unlisten) => unlisten());
  };
}
