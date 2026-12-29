import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { flash } from "../store";
import { t } from "./i18n";

/** Kopieer een adres en meld dat. Is het klembord niet beschikbaar, dan gebeurt er niets. */
export async function copyWithNotice(ip: string): Promise<void> {
  try {
    await writeText(ip);
    flash(t("network.copied"), "ok");
  } catch {
    /* klembord niet beschikbaar */
  }
}
