import { createPortal } from "react-dom";
import { IconChevron } from "./icons";
import { useMenu } from "./useMenu";

type SelectOption = {
  value: string;
  label: string;
  /** Extra tekst achter het label, alleen in het uitgeklapte menu: de knop zelf is smal. */
  note?: string;
  /** Optional connection dot drawn in front of the label (green = up). */
  dot?: "on" | "off";
};

type Props = {
  value: string;
  options: SelectOption[];
  onChange: (value: string) => void;
  placeholder?: string;
  disabled?: boolean;
  className?: string;
  /**
   * Draw the menu twice the trigger width (clamped to the window) so long
   * entries such as adapter names stay readable in the narrow main window.
   */
  wide?: boolean;
};

/**
 * Custom dark dropdown. Native <select> option popups render with the OS
 * light theme in WebView2 regardless of color-scheme, so we render our own.
 */
export default function Select({
  value,
  options,
  onChange,
  placeholder,
  disabled,
  className,
  wide,
}: Props) {
  const current = options.find((o) => o.value === value);

  const { open, setOpen, menuStyle, wrapRef, menuRef } = useMenu({
    contentHeight: options.length * 28 + 8,
    maxHeight: 200,
    closeOnScroll: true,
    // A wide menu may be broader than the window itself, so clamp it and pull
    // it back inside when the trigger sits near the right edge.
    span: (trigger) => {
      const width = Math.min(wide ? trigger.width * 2 : trigger.width, window.innerWidth - 8);
      return { left: Math.max(4, Math.min(trigger.left, window.innerWidth - width - 4)), width };
    },
  });

  return (
    <div className={`cselect${className ? ` ${className}` : ""}`} ref={wrapRef}>
      <button
        type="button"
        className="cselect__btn"
        disabled={disabled}
        onClick={() => setOpen((o) => !o)}
        data-open={open}
      >
        {current?.dot && <span className="cselect__dot" data-state={current.dot} />}
        <span className="cselect__label">{current?.label ?? placeholder ?? "-"}</span>
        <IconChevron />
      </button>
      {open &&
        createPortal(
          <ul className="cselect__menu" style={menuStyle} ref={menuRef}>
            {options.map((o) => (
              <li key={o.value}>
                <button
                  type="button"
                  className="cselect__opt"
                  data-active={o.value === value}
                  onClick={() => {
                    onChange(o.value);
                    setOpen(false);
                  }}
                >
                  {o.dot && <span className="cselect__dot" data-state={o.dot} />}
                  <span className="cselect__opt-label">{o.note ? `${o.label} ${o.note}` : o.label}</span>
                </button>
              </li>
            ))}
          </ul>,
          document.body,
        )}
    </div>
  );
}
