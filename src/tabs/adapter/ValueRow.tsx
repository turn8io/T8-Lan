import { useState, type ReactNode } from "react";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { type Check } from "../../components/DraftInput";
import EditValue from "../../components/EditValue";

export const EMPTY = "-";
const COPIED_MS = 1000;

type Props = {
  label: string;
  /** Knop achter het label, bij de gateway. */
  extra?: ReactNode;
  shown: string;
  /** Bij DHCP is de echte waarde alleen te kopieren; bij een vast adres is hij te wijzigen. */
  readOnly: boolean;
  check: Check;
  disabled: boolean;
  placeholder?: string;
  onSave: (value: string) => void;
  clip: ReturnType<typeof useCopied>;
};

/** Een regel van de kaart: IP, subnet of gateway. */
export default function ValueRow(props: Props) {
  const { label, extra, shown, readOnly, check, disabled, placeholder, onSave, clip } = props;
  const key = <span className="status-line__key">{label}</span>;
  return (
    <div className="status-card__row">
      {extra === undefined ? key : <span className="gw-keyline">{key}{extra}</span>}
      {readOnly ? (
        <CopyValue value={shown} copied={clip.copied === label} onCopy={() => clip.copy(label, shown)} />
      ) : (
        <EditValue
          value={shown === EMPTY ? "" : shown}
          check={check}
          disabled={disabled}
          placeholder={placeholder}
          onSave={onSave}
        />
      )}
    </div>
  );
}

type CopyProps = { value: string; copied: boolean; onCopy: () => void };

const CopyValue = ({ value, copied, onCopy }: CopyProps) => (
  <button
    type="button"
    className="status-edit-val mono status-edit-val--copy"
    disabled={value === EMPTY}
    onMouseDown={onCopy}
  >
    {value}
    {copied && <span className="tooltip tooltip--bottom">Copied</span>}
  </button>
);

/** Kopieren met een korte melding bij de laatst gekopieerde regel. */
export function useCopied() {
  const [copied, setCopied] = useState<string | null>(null);
  const copy = async (label: string, value: string) => {
    try {
      await writeText(value);
    } catch {
      /* klembord niet beschikbaar */
    }
    setCopied(label);
    window.setTimeout(() => setCopied((now) => (now === label ? null : now)), COPIED_MS);
  };
  return { copied, copy };
}
