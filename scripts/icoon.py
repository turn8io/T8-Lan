"""Maakt src-tauri/icons/icon.ico: het gele T8-vlak met de netwerkboom, gekozen op 26-12-2026.

Gebruik: python scripts/icoon.py
Leent het vlak, de maten en de foto-functie van de skill t8-beeldmerk. Alleen 16 en 20 pixels tekenen we hier zelf op hele
pixels, omdat de lijnen van de boom daar anders tussen twee pixels vallen en wazig worden."""
import pathlib
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, str(pathlib.Path.home() / ".claude/skills/t8-beeldmerk/scripts"))
import beeldmerk  # noqa: E402

DOEL = pathlib.Path(__file__).parent.parent / "src-tauri/icons/icon.ico"


def rand(l, b, r, o):
    """Een open vak met een rand van 1 pixel."""
    return (l, b, r, b + 1), (l, o - 1, r, o), (l, b, l + 1, o), (r - 1, b, r, o)


# De boom als rechthoeken (links, boven, rechts, onder) in hele pixels.
KLEIN = {
    16: (*rand(6, 2, 10, 6), (7, 6, 9, 8), (4, 8, 12, 9), (4, 9, 5, 10), (11, 9, 12, 10), *rand(3, 10, 7, 14), *rand(9, 10, 13, 14)),
    20: (*rand(7, 2, 13, 7), (9, 7, 11, 10), (5, 10, 15, 11), (5, 11, 6, 12), (14, 11, 15, 12), *rand(3, 12, 8, 17), *rand(12, 12, 17, 17)),
}


def teken(maat):
    if maat not in KLEIN:
        return beeldmerk.svg("Lan", maat)
    vlak = beeldmerk.svg("Lan", maat).split("<g ")[0]
    vakken = "".join(f"M{l} {b}H{r}V{o}H{l}z" for l, b, r, o in KLEIN[maat])
    return f'{vlak}<path transform="scale({64 / maat})" shape-rendering="crispEdges" fill="#0b0b0c" d="{vakken}"/></svg>'


if __name__ == "__main__":
    maten, plaatjes, x = beeldmerk.MATEN, [], 0
    for maat in maten:
        plaatjes.append((x, 0, teken(maat)))
        x += maat + 8
    blad = beeldmerk.foto(plaatjes)
    los = [blad.crop((x, 0, x + m, m)) for (x, _, _), m in zip(plaatjes, maten)]
    # Elke maat is apart getekend; Pillow verkleint dus niets.
    los[-1].save(DOEL, sizes=[(m, m) for m in maten], append_images=los[:-1])
    print(DOEL)
