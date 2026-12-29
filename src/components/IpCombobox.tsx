import { useState } from "react";
import { createPortal } from "react-dom";
import type { RecentIp } from "../lib/ipc";
import { t } from "../lib/i18n";
import DraftInput from "./DraftInput";
import { IconChevron } from "./icons";
import { useMenu } from "./useMenu";

type Props = {
  value: string;
  onChange: (v: string) => void;
  recents: RecentIp[];
  onApply: (ip: string) => void;
  onEditLabel: (ip: string, label: string) => void;
  onRemove: (ip: string) => void;
  valid: boolean;
  disabled?: boolean;
};

export default function IpCombobox({
  value,
  onChange,
  recents,
  onApply,
  onEditLabel,
  onRemove,
  valid,
  disabled,
}: Props) {
  const [editing, setEditing] = useState<string | null>(null);
  // Bijna zo breed als het venster, met links en rechts 4 pixels over.
  const { open, setOpen, menuStyle, wrapRef, menuRef } = useMenu({
    contentHeight: recents.length * 30 + 16,
    maxHeight: 220,
    span: () => ({ left: 4, width: window.innerWidth - 8 }),
  });
  const hasMenu = recents.length > 0;
  const canApply = !disabled && valid && value.length > 0;

  return (
    <div className="ipcombo" ref={wrapRef}>
      <div className="ipcombo__field">
        <input
          type="text"
          className={`input mono ipcombo__input ${!valid ? "input--invalid" : ""}`}
          placeholder={t("adapter.typeIp")}
          value={value}
          onChange={(e) => onChange(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && canApply && onApply(value)}
          disabled={disabled}
        />
        {hasMenu && (
          <button
            type="button"
            className="ipcombo__chevron"
            aria-label="Recent IPs"
            disabled={disabled}
            onClick={() => setOpen((o) => !o)}
          >
            <IconChevron size={11} />
          </button>
        )}
      </div>

      {open &&
        hasMenu &&
        createPortal(
          <ul className="ipcombo__menu" style={menuStyle} ref={menuRef}>
            {recents.map((r) => (
              <li key={r.ip} className="ipcombo__row">
                {editing === r.ip ? (
                  <DraftInput
                    autoFocus
                    className="ipcombo__edit"
                    value={r.label ?? ""}
                    placeholder={t("adapter.labelPlaceholder")}
                    onSave={(label) => onEditLabel(r.ip, label)}
                    onDone={() => setEditing(null)}
                  />
                ) : (
                  <button
                    type="button"
                    className="ipcombo__pick"
                    aria-label={r.ip}
                    onClick={() => {
                      onApply(r.ip);
                      setOpen(false);
                    }}
                  >
                    <span className="mono">{r.ip}</span>
                    {r.label && <span className="ipcombo__label">{r.label}</span>}
                  </button>
                )}
                <button
                  type="button"
                  className="ipcombo__icon"
                  aria-label="Label"
                  onClick={() => setEditing(r.ip)}
                >
                  <svg viewBox="0 0 16 16" width="10" height="10" fill="none" stroke="currentColor" strokeWidth="1.4">
                    <path d="M2 12.5V14h1.5l8-8L10 4.5l-8 8z" strokeLinejoin="round" />
                    <path d="M9 5.5l1.5 1.5" />
                  </svg>
                </button>
                <button
                  type="button"
                  className="ipcombo__icon ipcombo__icon--del"
                  aria-label="x"
                  onClick={() => onRemove(r.ip)}
                >
                  ×
                </button>
              </li>
            ))}
          </ul>,
          document.body,
        )}
    </div>
  );
}
