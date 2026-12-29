"""Kijkt of er iets in de uitgave zit dat niet openbaar hoort. Toont per naam alleen ja of nee, nooit een waarde.

Gebruik:
  python scripts/geheimencontrole.py <bestand of map> ...   wat er wordt ingepakt, van voor het inpakken
  python scripts/geheimencontrole.py --bron <commit>        de broncode zoals die op GitHub komt

De installer zelf is ingepakt en dus onleesbaar voor deze controle. De exe bevat het scherm ook alleen
ingepakt, geef daarom altijd `dist` mee. Code 0 = schoon, 1 = gevonden, 2 = kon niet controleren.
"""
import json, os, re, subprocess, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SIGNING = ROOT / "Signing"  # alleen op schijf, nooit in git
# Woorden die alleen intern horen, een per regel; met "| mag in broncode" telt het woord alleen voor wat wordt
# ingepakt. De lijst staat niet in git, want hij zegt zelf al te veel.
INTERN = SIGNING / "niet-openbaar.txt"
MIN = 6  # een kortere waarde staat overal wel ergens
SOORTEN = {".exe", ".html", ".css", ".js", ".svg", ".png", ".ico", ".bmp", ".woff2", ".nsh", ".nsi"}
PATRONEN = {
    "prive-sleutel": rb"-----BEGIN [A-Z ]*PRIVATE KEY-----",
    "GitHub-sleutel": rb"gh[pousr]_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{50}",
    "Google-sleutel": rb"AIza[0-9A-Za-z_-]{35}",
    "AWS-sleutel": rb"AKIA[0-9A-Z]{16}",
    "AI-sleutel": rb"sk-[A-Za-z0-9_-]{32}",
    "inlogbewijs (JWT)": rb"eyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.",
    "wachtwoord in een webadres": rb"https?://[\w.%+-]{2,60}:[!#-&(-.0-9;=?A-~]{2,60}@[\w-]",
}
# Rust zet de plek van gedeelde bibliotheken in de exe. Alleen de naam van het Windows-account staat erin, en dat
# mag. Vanaf de versie na 0.6.3 laat release-signed.ps1 dit pad al bij het bouwen weg.
ONSCHULDIG = re.compile(rb"C:\\[U]sers\\[^\\]{1,40}\\\.cargo\\registry", re.I)


def geheimen():
    """Naam en waarde van alles wat geheim is: .env, het tekenpakket en geheime omgevingsvariabelen."""
    uit = {}
    for p in [*ROOT.glob(".env*"), *SIGNING.glob(".env*")]:
        for naam, waarde in re.findall(r"(?m)^\s*(?:export\s+)?(\w+)\s*=\s*(.*?)\s*$", p.read_text("utf-8-sig")):
            uit[f"{p.name}: {naam}"] = waarde.strip("\"'")
    for p in SIGNING.rglob("metadata*.json"):
        for naam, waarde in json.loads(p.read_text("utf-8-sig")).items():
            uit[f"{p.name}: {naam}"] = str(waarde)
    for naam, waarde in os.environ.items():
        if re.search(r"KEY|TOKEN|SECRET|PASS|PWD$", naam, re.I) and naam not in ("PWD", "OLDPWD"):
            uit[f"omgeving: {naam}"] = waarde
    return uit


def inhoud(args):
    """Alle bestanden als (naam, bytes)."""
    if args[0] == "--bron":
        git = lambda *a: subprocess.run(["git", "-C", str(ROOT), *a], check=True, capture_output=True).stdout
        namen = git("ls-tree", "-r", "-z", "--name-only", args[1]).decode().split("\0")
        return [(n, git("show", f"{args[1]}:{n}")) for n in namen if n]
    uit = []
    for a in map(Path, args):
        if not a.exists():
            sys.exit(f"bestaat niet: {a}")
        uit += [(str(f), f.read_bytes()) for f in ([a] if a.is_file() else a.rglob("*")) if f.is_file()]
    return uit


def main(args):
    if not args or not INTERN.exists():
        print(__doc__ if not args else f"ontbreekt: {INTERN}")
        return 2
    bestanden = inhoud(args)
    if not bestanden:
        print("geen bestanden om te controleren")
        return 2
    gevonden = 0

    def meld(naam, treffers):
        nonlocal gevonden
        gevonden += bool(treffers)
        print(f"  {'JA ' if treffers else 'nee'}  {naam}" + (f"  in {', '.join(treffers[:8])}" if treffers else ""))

    def met(waarde):
        # Windows-programma's bewaren tekst ook als UTF-16; in broncode staat een \ dubbel.
        vormen = {v.encode(c) for v in (waarde, waarde.replace("\\", "\\\\")) for c in ("utf-8", "utf-16-le")}
        vormen = {v.lower() for v in vormen}
        return [n for n, b in klein if any(v in b for v in vormen)]

    klein = [(n, ONSCHULDIG.sub(b"", b).lower()) for n, b in bestanden]
    print(f"{len(bestanden)} bestanden")
    for naam, waarde in geheimen().items():
        if len(waarde) < MIN:
            print(f"  -    {naam} (leeg of te kort)")
        else:
            meld(naam, met(waarde))
    for naam, patroon in PATRONEN.items():
        meld(naam, [n for n, b in bestanden if re.search(patroon, b) or re.search(patroon, b.replace(b"\0", b""))])
    woorden = [w.strip() for w in INTERN.read_text("utf-8-sig").splitlines() if w.strip() and not w.startswith("#")]
    for i, regel in enumerate(woorden, 1):
        woord, _, mag = (deel.strip() for deel in regel.partition("|"))
        if mag and args[0] == "--bron":
            continue
        meld(f"intern woord {i} uit {INTERN.name}", met(woord))
    if args[0] != "--bron":
        meld("bestandssoort die er niet hoort", [n for n, _ in bestanden if Path(n).suffix.lower() not in SOORTEN])
    print("NIET SCHOON" if gevonden else "SCHOON")
    return 1 if gevonden else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
