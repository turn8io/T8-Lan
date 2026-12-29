import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from "react";

type Options = {
  /** Geschatte hoogte van de hele inhoud; bepaalt of het menu onder of boven past. */
  contentHeight: number;
  maxHeight: number;
  /** Plek in de breedte, gegeven de knop waar het menu bij hoort. */
  span: (trigger: DOMRect) => { left: number; width: number };
  /** Sluit als de pagina achter het menu scrolt. */
  closeOnScroll?: boolean;
};

/**
 * Een uitklapmenu dat los over het venster ligt (position: fixed), zodat het niet wordt
 * afgesneden door het scrollende tabblad. Klapt naar boven als er onder te weinig plek is
 * en sluit bij een klik ernaast.
 */
export function useMenu({ contentHeight, maxHeight, span, closeOnScroll = false }: Options) {
  const [open, setOpen] = useState(false);
  const [menuStyle, setMenuStyle] = useState<CSSProperties>({});
  const wrapRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLUListElement>(null);

  useLayoutEffect(() => {
    if (!open || !wrapRef.current) return;
    const trigger = wrapRef.current.getBoundingClientRect();
    const height = Math.min(contentHeight, maxHeight);
    const below = window.innerHeight - trigger.bottom;
    const openUp = below < height + 8 && trigger.top > below;
    setMenuStyle({
      position: "fixed",
      ...span(trigger),
      ...(openUp ? { bottom: window.innerHeight - trigger.top + 4 } : { top: trigger.bottom + 4 }),
      maxHeight: height,
    });
    // `span` is elke keer een nieuwe functie, maar rekent per menu altijd hetzelfde.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, contentHeight, maxHeight]);

  useEffect(() => {
    if (!open) return;
    const inMenu = (target: Node | null) => target !== null && !!menuRef.current?.contains(target);
    const onMouseDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (!inMenu(target) && !wrapRef.current?.contains(target)) setOpen(false);
    };
    // Scrollen in het menu zelf is hoe je de rest van een lange lijst bereikt.
    const onScroll = (e: Event) => {
      if (!inMenu(e.target as Node | null)) setOpen(false);
    };
    document.addEventListener("mousedown", onMouseDown);
    if (closeOnScroll) window.addEventListener("scroll", onScroll, true);
    return () => {
      document.removeEventListener("mousedown", onMouseDown);
      window.removeEventListener("scroll", onScroll, true);
    };
  }, [open, closeOnScroll]);

  return { open, setOpen, menuStyle, wrapRef, menuRef };
}
