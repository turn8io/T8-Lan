import { useStore } from "../store";
import { reloadSettings } from "../lib/settings";
import { t } from "../lib/i18n";

/** Staat er zolang de instellingen er niet zijn; bij een fout met de reden en een nieuwe poging. */
export default function Loading() {
  const error = useStore((s) => s.settingsError);
  if (!error) return <p className="hint">{t("common.loading")}</p>;
  return (
    <section className="tab-content">
      <p className="hint hint--err">
        {t("common.loadFailed")} {error}
      </p>
      <button className="btn btn--ghost btn--full" onClick={() => void reloadSettings()}>
        {t("common.retry")}
      </button>
    </section>
  );
}
