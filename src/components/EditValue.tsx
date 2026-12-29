import { useState } from "react";
import DraftInput, { type Check } from "./DraftInput";

type Props = {
  value: string;
  /** Wat er staat als er niet bewerkt wordt; standaard de waarde zelf. */
  shown?: string;
  check: Check;
  onSave: (value: string) => void | Promise<boolean>;
  disabled?: boolean;
  /** Uitgeschakeld maar wel gewoon leesbaar, zonder bewerkstreepje. */
  locked?: boolean;
  placeholder?: string;
  maxLength?: number;
};

/** Een waarde die een invoerveld wordt als je erop klikt. */
export default function EditValue({ value, shown, check, onSave, disabled, locked, placeholder, maxLength }: Props) {
  const [editing, setEditing] = useState(false);

  if (editing) {
    return (
      <DraftInput
        autoFocus
        className="status-edit mono"
        value={value}
        check={check}
        onSave={onSave}
        onDone={() => setEditing(false)}
        placeholder={placeholder}
        maxLength={maxLength}
      />
    );
  }
  return (
    <button
      type="button"
      className={`status-edit-val mono ${locked ? "" : "status-edit-val--edit"}`}
      disabled={disabled || locked}
      onClick={() => setEditing(true)}
    >
      {shown ?? (value || "-")}
    </button>
  );
}
