"""Zet de updates uit de lijst "wat mag bijgewerkt" in de lockbestanden van een project (npm, pnpm, Cargo, pip).

Zelfstandig gereedschap van de updatestraat: het staat als kopie in updatestraat/gereedschap/ van elk project en heeft niets
anders nodig dan Python 3.11+, npm, pnpm en cargo op de pc. De regels zijn die van b.ven: alleen een vaste versie uit de lijst
(de lijst bevat alleen versies van minstens 7 volle dagen oud), nooit `npm update` of `cargo update` zonder versie. Na het
bijwerken wordt het lockbestand tegen de lijst gecontroleerd: staat een lijstpakket niet precies op de doelversie, of kwam er
iets mee dat jonger is dan 7 dagen of waarvan de leeftijd onbekend is, dan gaan de bestanden terug en volgt een LijstFout.

Als opdracht:  py lockbijwerken.py <lijstbestand> <projectnaam> <map met de code> [--negeer <padvoorvoegsel>] ...
  Zet alle updates van dat project uit de lijst in de map. Regels "bijgewerkt ..." en "niet toegepast ...".
  Exitcode 0 = bijgewerkt, 3 = niets te doen, 1 = fout (de lijst is niet te lezen of een lockbestand wijkt af van de lijst).
Als module:    werklijst(items), toepassen(naam, map, lock, updates, Tijd(900)), LijstFout, lees_lijst(pad)
"""
import atexit
import json
import os
import re
import subprocess
import sys
import tempfile
import time
import tomllib
import urllib.error
import urllib.request
from datetime import datetime, timedelta, timezone
from pathlib import Path
from urllib.parse import quote

NL = chr(10)
WACHTDAGEN = 7
RANG = {"zeer hoog": 0, "hoog": 1, "middel": 2, "laag": 3, "geen": 4}
PNPM_MAJOR = "10"  # de geinstalleerde pnpm; een project met een andere major forceren we niet
PNPM = str(Path(os.environ.get("APPDATA") or Path.home() / "AppData" / "Roaming") / "npm" / "pnpm.cmd")  # volledig pad: een geplande taak heeft een ander PATH
PNPMRC = "minimum-release-age=10080"  # pnpm 10: minuten (7 dagen), in .npmrc; werkt bij update/add, niet bij een frozen install
FOUT = re.compile(r"error|fail|panic|cannot|can't|not found|ERR!|denied|unresolved|mismatch|conflict|ELIFECYCLE", re.I)
GEHEIM = re.compile(r"(?i)((?:api[_-]?key|\w*token|\w*secret|password|passwd|wachtwoord|authorization)\s*[=:]\s*)\S+")


# --- de lijst -------------------------------------------------------------------------------------------------------------

def lees_lijst(pad: Path) -> list[dict]:
    """De items uit het lijstbestand (JSON met "items", zoals de inventaris van T8-Servers die maakt)."""
    return json.loads(Path(pad).read_text(encoding="utf-8"))["items"]


def uitvoerbaar(i: dict) -> bool:
    """Een nieuwere versie die 7 dagen oud is, of een eigen image dat opnieuw gebouwd moet worden (actie)."""
    klaar = bool(i.get("nieuwste")) and i.get("wacht_ok") is True or bool(i.get("actie"))
    return klaar and not i.get("reden_niet") and not i.get("uitzondering")


def werklijst(items: list[dict]) -> dict[str, dict]:
    """{project: {libs: {lockbestand: [items]}, images: [beeld], risico}}; images horen bij de map van hun Dockerfile."""
    uit: dict[str, dict] = {}

    def project(naam: str) -> dict:
        return uit.setdefault(naam, {"libs": {}, "images": [], "risico": "geen"})

    for i in (i for i in items if uitvoerbaar(i)):
        w = i["waar"].get("project")
        if i["soort"] == "bibliotheek" and w:
            for lock in i["details"].get("lockfiles", []):
                project(w)["libs"].setdefault(lock, []).append(i)
        elif i["soort"] == "image" and i["details"].get("dockerfile"):
            w, _, dockerfile = i["details"]["dockerfile"].replace("\\", "/").partition("/")
            project(w)["images"].append({"naam": i["naam"].rsplit("/", 1)[-1], "dockerfile": dockerfile, "actie": bool(i.get("actie")),
                                         "lekken": [l["id"] for l in i["lekken"]]})
        else:
            continue
        uit[w]["risico"] = min(uit[w]["risico"], i["risico"], key=RANG.get)
    for p in uit.values():  # een image dat op meer servers draait bouwen we een keer
        p["images"] = list({b["naam"]: b for b in p["images"]}.values())
    return uit


# --- opdrachten met een tijdslimiet ---------------------------------------------------------------------------------------

class Tijd:
    """De tijd die een project nog heeft (seconden)."""

    def __init__(self, seconden: int):
        self.einde = time.time() + seconden

    def over(self) -> int:
        return int(self.einde - time.time())


# Op de pc wordt nooit op C gebouwd (b.ven 4-12 en 6-12-2026): tijdelijke bestanden en caches van npm, pnpm en cargo onder P:\bouw.
BOUWPLEK = Path(r"P:\bouw\updatestraat") if os.name == "nt" and Path("P:/").exists() else None
BOUW_ENV = {} if BOUWPLEK is None else {
    "TEMP": str(BOUWPLEK / "tmp"), "TMP": str(BOUWPLEK / "tmp"), "npm_config_cache": str(BOUWPLEK / "npm-cache"),
    "npm_config_store_dir": str(BOUWPLEK / "pnpm-store"), "CARGO_TARGET_DIR": str(BOUWPLEK / "cargo-target")}
if BOUWPLEK is not None:
    (BOUWPLEK / "tmp").mkdir(parents=True, exist_ok=True)


def lokaal(opdracht: str, map_: Path, tijd: Tijd, max_s: int = 1500, env: dict | None = None) -> tuple[int, str]:
    """(exitcode, uitvoer) van een opdracht in map_; code 124 bij te traag."""
    wacht = min(max_s, tijd.over())
    if wacht <= 0:
        return 124, "geen tijd meer voor dit project"
    p = subprocess.Popen(opdracht, shell=True, cwd=map_, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
                         env={**os.environ, "CI": "1", **BOUW_ENV, **(env or {})})
    try:
        uit, _ = p.communicate(timeout=wacht)
    except subprocess.TimeoutExpired:
        if os.name == "nt":  # met taskkill stoppen ook de kinderen
            subprocess.run(["taskkill", "/F", "/T", "/PID", str(p.pid)], capture_output=True)
        else:
            p.kill()
        p.communicate()
        return 124, f"te traag (meer dan {wacht // 60} minuten)"
    return p.returncode, uit.decode("utf-8", "replace")


def foutregels(uitvoer: str, n: int = 20) -> str:
    """De laatste n relevante regels (met 'error', 'failed', enz., plus de regel erna); anders de laatste n regels. Zonder geheimen."""
    regels = [GEHEIM.sub(r"\1***", re.sub(r"\x1b\[[0-9;]*[A-Za-z]", "", r)).rstrip() for r in uitvoer.splitlines() if r.strip()]
    kies = sorted({j for i, r in enumerate(regels) if FOUT.search(r) for j in (i, i + 1) if j < len(regels)})
    return NL.join([regels[i] for i in kies][-n:] or regels[-n:])


# --- de leeftijd van een versie -------------------------------------------------------------------------------------------

CACHE = (BOUWPLEK / "tmp" if BOUWPLEK else Path(tempfile.gettempdir())) / "updatestraat-releasedatums.json"  # datums veranderen nooit; alleen om niet opnieuw te vragen
try:
    _datums: dict[str, str] = json.loads(CACHE.read_text(encoding="utf-8"))
except (OSError, ValueError):
    _datums = {}
_nieuw = False


def _json(url: str) -> dict:
    verzoek = urllib.request.Request(url, headers={"User-Agent": "updatestraat"})
    with urllib.request.urlopen(verzoek, timeout=30) as antwoord:
        return json.load(antwoord)


REGISTERS = {
    "npm": lambda n, v: _json(f"https://registry.npmjs.org/{quote(n, safe='@')}")["time"][v],
    "crates.io": lambda n, v: _json(f"https://crates.io/api/v1/crates/{n}/{v}")["version"]["created_at"],
}


def releasedatum(ecosysteem: str, naam: str, versie: str) -> datetime | None:
    """Publicatiedatum van een versie, of None als het register die niet geeft (dan telt de leeftijd als onbekend)."""
    global _nieuw
    sleutel = f"{ecosysteem}|{naam}|{versie}"
    if sleutel not in _datums:
        try:
            _datums[sleutel] = REGISTERS[ecosysteem](naam, versie)
            _nieuw = True
        except (urllib.error.URLError, KeyError, IndexError, ValueError, TimeoutError):
            return None
    return datetime.fromisoformat(_datums[sleutel].replace("Z", "+00:00"))


@atexit.register
def _bewaar() -> None:
    if _nieuw:
        try:
            CACHE.write_text(json.dumps(_datums, indent=1, sort_keys=True), encoding="utf-8")
        except OSError:
            pass


# --- een lockbestand bijwerken --------------------------------------------------------------------------------------------

def pnpm_major(map_: Path) -> str | None:
    """De major van packageManager in package.json (pnpm@10.34.7 geeft '10'); None als er niets staat."""
    pm = json.loads((map_ / "package.json").read_text(encoding="utf-8")).get("packageManager", "")
    return pm.split("@")[1].split(".")[0] if pm.startswith("pnpm@") else None


class LijstFout(RuntimeError):
    """Het lock wijkt na het bijwerken af van de lijst: een doelversie ontbreekt of er kwam iets te jongs bij."""


def lockversies(lock: Path) -> dict[str, set[str]]:
    """{pakketnaam: {versies}} uit package-lock.json, pnpm-lock.yaml of Cargo.lock."""
    tekst, uit = lock.read_text(encoding="utf-8"), {}
    if lock.name == "package-lock.json":
        paren = [(pad.rsplit("node_modules/", 1)[-1], p.get("version")) for pad, p in json.loads(tekst)["packages"].items() if pad]
    elif lock.name == "Cargo.lock":
        paren = [(p["name"], p["version"]) for p in tomllib.loads(tekst).get("package", [])]
    else:
        paren = re.findall(r"^  '?(@?[^@\s']+(?:/[^@\s']+)?)@(\d[^'(:\s]*)", tekst, re.M)
    for naam, versie in paren:
        if versie:
            uit.setdefault(naam, set()).add(versie)
    return uit


def vaste_fouten(lock: Path) -> dict[tuple[str, str, str], str]:
    """{(pad van de vrager, naam, geeiste versie): pad in het lock} waar een exact geeiste afhankelijkheid een andere versie heeft of
    ontbreekt (dan is het pad leeg)
    (playwright 1.66.0 eist playwright-core 1.66.0, het lock had 1.65.1; vondst van Drielingmoeder, 25-12-2026)."""
    pakketten, uit = json.loads(lock.read_text(encoding="utf-8"))["packages"], {}
    for pad, p in pakketten.items():
        for naam, eis in {**p.get("dependencies", {}), **p.get("optionalDependencies", {})}.items():
            if not re.fullmatch(r"\d+\.\d+\.\d+[\w.\-+]*", eis):
                continue
            map_ = pad  # zoeken zoals node: eerst in de eigen node_modules, dan steeds een map hoger
            while (plek := (map_ + "/" if map_ else "") + "node_modules/" + naam) not in pakketten and map_:
                map_ = map_.rpartition("/")[0]
            if plek not in pakketten:
                if naam not in p.get("optionalDependencies", {}):  # optioneel mag ontbreken
                    uit[(pad, naam, eis)] = ""
            elif not pakketten[plek].get("link") and pakketten[plek].get("version") != eis:
                uit[(pad, naam, eis)] = plek
    return uit


def _vaste_herstellen(map_: Path, lock: Path, npm: str, tijd: Tijd, eerder: set) -> None:
    """Haalt verkeerd gekoppelde zusterpakketten en hun vrager uit het lock en laat npm ze opnieuw kiezen (alleen het zusterpakket
    weghalen is niet genoeg: npm vult het dan niet aan, getoetst 25-12-2026). Blijft er een nieuwe fout over die geen
    bewuste override is, dan een LijstFout: liever niets bijwerken dan een half stel."""
    bewust = json.dumps(json.loads((map_ / "package.json").read_text(encoding="utf-8")).get("overrides", {}))
    fout = {k: plek for k, plek in vaste_fouten(lock).items() if f'"{k[1]}"' not in bewust}  # een override wijkt met opzet af
    if not fout:
        return
    data = json.loads(lock.read_text(encoding="utf-8"))
    for plek in {*fout.values(), *(pad for pad, _, _ in fout)}:
        if "node_modules/" in plek:  # de hoofdmap en werkmappen zelf blijven staan
            data["packages"].pop(plek)
    lock.write_text(json.dumps(data, indent=2, ensure_ascii=False) + NL, encoding="utf-8")
    code, uit = lokaal(npm, map_, tijd, 300)
    if code != 0:
        raise LijstFout(f"vaste afhankelijkheden herstellen mislukt: {foutregels(uit, 3)}")
    over = [f"{pad or 'hoofdmap'} eist {n} {eis}" for pad, n, eis in vaste_fouten(lock) if (pad, n, eis) not in eerder and f'"{n}"' not in bewust]
    if over:
        raise LijstFout("vaste afhankelijkheden kloppen niet in het lock: " + "; ".join(over[:10]))


def _spec(spec: str, doel: str) -> str:
    """De spec in package.json bij de doelversie: exact blijft exact, een bereik blijft staan zolang de doelversie erin valt."""
    if re.fullmatch(r"\d[\w.\-+]*", spec):
        return doel
    m = re.fullmatch(r"([\^~])(\d+(?:\.\d+){0,2})", spec)
    if not m:
        return spec  # andere vormen (>=, ||, alias, workspace) laten we zoals ze zijn
    getal = lambda v: ([int(d) for d in re.split(r"[-+]", v)[0].split(".")] + [0, 0, 0])[:3]
    basis, nieuw = getal(m.group(2)), getal(doel)
    vast = 2 if m.group(1) == "~" or not basis[0] else 1  # ~ en ^0.x houden ook het minor-getal vast
    return spec if nieuw >= basis and nieuw[:vast] == basis[:vast] else m.group(1) + doel


def _pins_zetten(map_: Path, voor: bytes, updates: list[dict]) -> None:
    """Schrijft package.json terug zoals het was, met alleen de directe lijstpakketten op hun nieuwe spec."""
    pakket = json.loads(voor)
    for soort in ("dependencies", "devDependencies", "optionalDependencies"):
        for u in updates:
            if u["naam"] in pakket.get(soort, {}):
                pakket[soort][u["naam"]] = _spec(pakket[soort][u["naam"]], u["nieuwste"])
    def vast(over: dict) -> None:  # een vaste pin in overrides op de oude versie houdt npm anders op die versie (minimatch, 6-12-2026)
        for sleutel, waarde in over.items():
            if isinstance(waarde, dict):
                vast(waarde)
            else:
                for u in updates:
                    if sleutel == u["naam"] and waarde == u["versie"]:
                        over[sleutel] = u["nieuwste"]
    vast(pakket.get("overrides", {}))
    inspring = len(m.group(1)) if (m := re.search(rb"\n( +)\"", voor)) else 2
    tekst = json.dumps(pakket, indent=inspring, ensure_ascii=False).encode() + (b"\n" if voor.endswith(b"\n") else b"")
    (map_ / "package.json").write_bytes(tekst.replace(b"\n", b"\r\n") if b"\r\n" in voor else tekst)


def _npm_lock_zetten(map_: Path, lock: Path, updates: list[dict], tijd: Tijd) -> dict[str, str]:
    """Zet in package-lock.json elk lijstpakket exact op de doelversie, met de integrity uit het register; {naam: fout} voor wat niet lukt.
    `npm update` mag dat niet doen: het gaat voor overgeerfde pakketten voorbij de lijstversie."""
    data, mislukt = json.loads(lock.read_text(encoding="utf-8")), {}
    for u in updates:
        code, uit = lokaal(f'npm view "{u["naam"]}@{u["nieuwste"]}" --json', map_, tijd, 120)
        if code != 0:
            mislukt[u["naam"]] = foutregels(uit, 3)
            continue
        meta = json.loads(uit[uit.index("{"):])
        for pad, p in data["packages"].items():
            if pad and pad.rsplit("node_modules/", 1)[-1] == u["naam"] and p.get("version") == u["versie"]:
                p.update(version=u["nieuwste"], resolved=meta["dist"]["tarball"], integrity=meta["dist"]["integrity"])
                for veld in ("dependencies", "optionalDependencies", "peerDependencies", "engines", "bin", "os", "cpu"):
                    if veld in meta:
                        p[veld] = meta[veld]
                    else:
                        p.pop(veld, None)
                p.pop("deprecated", None)
    lock.write_text(json.dumps(data, indent=2, ensure_ascii=False) + NL, encoding="utf-8")
    return mislukt


def _controleer(naam: str, lock: Path, voor: dict[str, set[str]], updates: list[dict]) -> list[str]:
    """Na het bijwerken: elk lijstpakket staat precies op de doelversie. Wat verder nieuw in het lock kwam (bijvangst) komt terug
    als melding met publicatiedatum; een LijstFout bij een afwijking, bij bijvangst jonger dan de wachttijd of zonder bekende datum."""
    na, fouten, meldingen = lockversies(lock), [], []
    for u in updates:
        # Hoger dan de lijst mag als een ander lijstpakket dat afdwingt (react-router-dom 7.18.7 eist react-router 7.18.7 terwijl de
        # lijst 7.18.5 noemde, 4-12-2026): de oude versie moet weg zijn, en de leeftijd van wat er kwam wordt hieronder bewezen.
        nu = na.get(u["naam"], set())
        if not nu:  # het lock liep achter op package.json: het pakket is niet meer nodig en dus ook weg
            meldingen.append(f"{u['naam']} {u['versie']} is uit het lock verdwenen (niet meer nodig)")
            continue
        if u["versie"] in nu or not (u["nieuwste"] in nu or nu - voor.get(u["naam"], set())):
            fouten.append(f"{u['naam']}: lijst {u['nieuwste']} (was {u['versie']}), lock heeft {', '.join(sorted(na.get(u['naam'], ['niets'])))}")
    doelen = {(u["naam"], u["nieuwste"]) for u in updates}
    for n, versies in sorted(na.items()):
        for v in sorted(versies - voor.get(n, set())):
            if (n, v) in doelen:
                continue
            datum = releasedatum("crates.io" if naam == "Cargo.lock" else "npm", n, v)
            # D+8 op datum (afspraak 8-12-2026, gelijk aan pakketten.py): een versie van dag D mag vanaf D+8, dus het verschil in
            # kalenderdagen (UTC) moet groter zijn dan WACHTDAGEN; 7 x 24 uur liet een versie van D 23:00 op D+7 23:00 al toe.
            dagen = (datetime.now(timezone.utc).date() - datum.astimezone(timezone.utc).date()).days if datum else None
            meldingen.append(f"bijvangst {n} {v}, gepubliceerd {datum.date() if datum else 'onbekend'}")
            if dagen is None or dagen <= WACHTDAGEN:
                fouten.append(f"{n} {v} staat niet op de lijst en is " + ("van onbekende leeftijd" if dagen is None else f"pas {dagen} dagen oud"))
    if fouten:
        raise LijstFout(f"{lock.name} wijkt af van de lijst:" + NL + NL.join(fouten))
    return meldingen


def toepassen(naam: str, map_: Path, lock: Path, updates: list[dict], tijd: Tijd) -> tuple[list[str], list[str]]:
    """(toegepast, niet_toegepast) als tekstregels. Controleert achteraf het lock tegen de lijst; bij een afwijking worden de
    bestanden teruggezet en volgt een LijstFout. Een .npmrc dat er niet stond blijft niet achter."""
    if naam == "requirements.txt":
        return _pins(lock, updates)
    if naam == "pnpm-lock.yaml" and pnpm_major(map_) not in (None, PNPM_MAJOR):
        return [], [f"{u['naam']}: project vraagt pnpm {pnpm_major(map_)}, wij hebben pnpm {PNPM_MAJOR}; niet geforceerd" for u in updates]
    if naam not in ("package-lock.json", "pnpm-lock.yaml", "Cargo.lock"):
        return [], [f"{u['naam']}: lockbestand {naam} wordt niet ondersteund" for u in updates]
    voor = lockversies(lock)
    vaste_eerder = set(vaste_fouten(lock)) if naam == "package-lock.json" else set()
    rc, pakket = map_ / ".npmrc", map_ / "package.json"
    bewaard = {p: p.read_bytes() for p in (lock, pakket, rc) if p.exists()}
    mislukt: dict[str, str] = {}
    try:
        if naam == "package-lock.json":  # lijstversies zelf in het lock zetten; npm gelijktrekken zonder iets nieuws te zoeken
            mislukt = _npm_lock_zetten(map_, lock, updates, tijd)
            _pins_zetten(map_, bewaard[pakket], [u for u in updates if u["naam"] not in mislukt])
            # --before: wat npm bij het gelijktrekken zelf nog kiest (een lock dat achterloopt op package.json) is ook minstens
            # 7 dagen oud; zonder dit kwam er jonge bijvangst mee en ging het hele lockbestand terug (vandeven.ai, 5-12-2026).
            grens = (datetime.now(timezone.utc).date() - timedelta(days=WACHTDAGEN)).strftime("%Y-%m-%dT00:00:00Z")   # D+8 op datum
            npm = f"npm install --package-lock-only --ignore-scripts --no-audit --no-fund --before={grens}"
            code, uit = lokaal(npm, map_, tijd, 300)
            if code != 0:
                raise LijstFout(f"npm install --package-lock-only mislukt: {foutregels(uit, 3)}")
            _vaste_herstellen(map_, lock, npm, tijd, vaste_eerder)
            na = lockversies(lock)
            for u in updates:  # npm zette het terug omdat een ander pakket de oude reeks eist: dat ene pakket niet, de rest wel
                if u["naam"] not in mislukt and u["versie"] in na.get(u["naam"], set()):
                    mislukt[u["naam"]] = "npm houdt de oude versie vast (een ander pakket eist die reeks)"
        else:
            if naam == "pnpm-lock.yaml":
                rc.write_text(bewaard.get(rc, b"").decode().rstrip(NL) + NL + PNPMRC + NL, encoding="utf-8")
            for u in updates:
                opdracht = (f'"{PNPM}" update --lockfile-only {u["naam"]}@{u["nieuwste"]}' if naam == "pnpm-lock.yaml"
                            else f"cargo update -p {u['naam']}@{u['versie']} --precise {u['nieuwste']}")
                code, uit = lokaal(opdracht, map_, tijd, 300)
                if code != 0:
                    mislukt[u["naam"]] = foutregels(uit, 3)
            na = lockversies(lock)
            for u in updates:  # een eerdere update kan deze al meegenomen hebben (cargo trekt futures-util mee met futures): dat is geen mislukking
                if u["naam"] in mislukt and u["nieuwste"] in na.get(u["naam"], set()) and u["versie"] not in na[u["naam"]]:
                    del mislukt[u["naam"]]
            if naam == "pnpm-lock.yaml":  # pnpm zet pins om naar ^: terugzetten en het lock gelijktrekken
                _pins_zetten(map_, bewaard[pakket], [u for u in updates if u["naam"] not in mislukt])
                lokaal(f'"{PNPM}" install --lockfile-only --ignore-scripts', map_, tijd, 300)
        gelukt = [u for u in updates if u["naam"] not in mislukt]
        melding = _controleer(naam, lock, voor, gelukt)
    except LijstFout:
        for p, inhoud in bewaard.items():
            p.write_bytes(inhoud)
        raise
    finally:
        if rc in bewaard:
            rc.write_bytes(bewaard[rc])
        else:
            rc.unlink(missing_ok=True)
    return ([f"{u['naam']} {u['versie']} naar {u['nieuwste']}" for u in gelukt] + melding,
            [f"{u['naam']} {u['versie']} naar {u['nieuwste']}: {mislukt[u['naam']]}" for u in updates if u["naam"] in mislukt])


def _pins(lock: Path, updates: list[dict]) -> tuple[list[str], list[str]]:
    """requirements.txt: alleen een ==-pin wordt aangepast; een ondergrens (>=) is geen vaste versie en blijft staan."""
    tekst, ok, niet = lock.read_bytes().decode("utf-8"), [], []  # als bytes: LF of CRLF blijft zoals het was
    for u in updates:
        tekst, n = re.subn(rf"(?im)^({re.escape(u['naam'])}(?:\[[^\]]*\])?\s*==\s*){re.escape(u['versie'])}\b", rf"\g<1>{u['nieuwste']}", tekst)
        (ok if n else niet).append(f"{u['naam']} {u['versie']} naar {u['nieuwste']}" + ("" if n else ": geen ==-pin in requirements.txt"))
    lock.write_bytes(tekst.encode("utf-8"))
    return ok, niet


# --- als opdracht ---------------------------------------------------------------------------------------------------------

def main() -> int:
    sys.stdout.reconfigure(encoding="utf-8")
    args, negeer = sys.argv[1:], []
    while "--negeer" in args:
        i = args.index("--negeer")
        negeer.append(args[i + 1].replace("\\", "/"))
        del args[i:i + 2]
    if len(args) != 3:
        print(__doc__)
        return 2
    lijst, project, werkmap = Path(args[0]), args[1], Path(args[2])
    try:
        werk = werklijst(lees_lijst(lijst)).get(project, {"libs": {}})
    except (OSError, ValueError, KeyError, TypeError) as fout:
        print(f"lijst {lijst} is niet te lezen: {fout}")
        return 1
    toegepast, niet = [], []
    for lock, updates in sorted(werk["libs"].items()):
        rel = lock.replace("\\", "/")
        pad = werkmap / rel
        if (negeer and rel.startswith(tuple(negeer))) or not pad.exists():
            continue
        try:
            ok, mis = toepassen(pad.name, pad.parent, pad, updates, Tijd(900))
        except LijstFout as fout:
            print(f"FOUT {rel}: {fout}")
            return 1
        toegepast += [f"{rel}: {regel}" for regel in ok]
        niet += [f"{rel}: {regel}" for regel in mis]
    for regel in toegepast:
        print(f"bijgewerkt       {regel}")
    for regel in niet:
        print(f"niet toegepast   {regel}")
    return 0 if toegepast else 3


if __name__ == "__main__":
    sys.exit(main())
