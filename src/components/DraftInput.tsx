import { useEffect, useRef, useState, type InputHTMLAttributes } from "react";
import { flash } from "../store";
import { t, type TKey } from "../lib/i18n";

/** Controle op een veld, met de melding die de gebruiker krijgt als de invoer niet klopt. */
export type Check = { ok: (value: string) => boolean; error: TKey };

type Props = Omit<InputHTMLAttributes<HTMLInputElement>, "onChange" | "onBlur" | "onKeyDown"> & {
  value: string;
  check?: Check;
  /** `false` als bewaren niet lukte; dan komt de oude waarde terug. */
  onSave: (value: string) => void | Promise<boolean>;
  /** Klaar met bewerken, bewaard of niet. */
  onDone?: () => void;
};

/**
 * Invoerveld dat pas bewaart als de invoer af is (Enter of wegklikken) en echt anders is dan
 * wat er stond. Escape zet terug. Foute invoer kleurt rood en geeft een melding.
 */
export default function DraftInput({ value, check, onSave, onDone, className, ...rest }: Props) {
  const [draft, setDraft] = useState(value);
  // Escape haalt het veld weg, en dat kan nog een blur geven; die mag dan niet bewaren.
  const cancelled = useRef(false);

  useEffect(() => setDraft(value), [value]);

  const text = draft.trim();
  const invalid = check !== undefined && text !== value && !check.ok(text);

  const finish = () => {
    if (!cancelled.current && text !== value) {
      if (invalid) flash(t(check.error).replace("{value}", text), "warn");
      else void Promise.resolve(onSave(text)).then((saved) => saved === false && setDraft(value));
    }
    cancelled.current = false;
    onDone?.();
  };

  return (
    <input
      {...rest}
      className={`${className ?? ""} ${invalid ? "input--invalid" : ""}`}
      value={draft}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={finish}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          cancelled.current = true;
          setDraft(value);
        }
        if (e.key === "Enter" || e.key === "Escape") e.currentTarget.blur();
      }}
    />
  );
}
