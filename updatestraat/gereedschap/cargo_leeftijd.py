"""Werkt een Cargo.lock bij naar de nieuwste versies die minstens 7 volle dagen oud zijn (cargo kent zelf geen leeftijdsgrens).

Zelfstandig gereedschap van de updatestraat (kopie in updatestraat/gereedschap/ van elk project): alleen Python 3.11+ en cargo.
Werkwijze: 1. `cargo update` (alles, binnen de eisen van Cargo.toml: geen majors in de bronbestanden);
           2. van elk pakket dat veranderde de publicatiedatum bij crates.io nakijken;
           3. is een versie jonger dan 7 dagen, dan met `cargo update -p naam@huidig --precise <nieuwste oude>` terug naar de
              nieuwste compatibele versie die oud genoeg is (of de versie van voor de update); herhalen tot niets te jong is;
           4. lukt dat niet, dan vanaf het oude lockbestand elke crate apart naar de nieuwste versie die oud genoeg is, en terug
              als er iets te jongs meekomt (stuk_voor_stuk; 25-12-2026, vondst van Drielingmoeder bij T8-LAN);
           5. bij --alleen en --familie geen stap 4: dan gaat het lockbestand terug en volgt exitcode 1.
Gebruik:  py cargo_leeftijd.py <map met Cargo.toml> [--alleen naam=versie ... | --familie naam ... | --houdvast regex] [--dagen 7]
  zonder --alleen en --familie: alles bijwerken (met --houdvast <regex>: alles behalve de crates waarvan de naam bij de regex past). Met --familie: alleen die crates en wat ze nodig hebben, naar de nieuwste
  versie (nodig voor een samenhangend stel zoals tauri, tao, wry, muda, tray-icon, die elkaars versie eisen). Met --alleen: alleen die gerichte updates (`cargo update -p naam --precise versie`), met leeftijdscontrole.
Exitcode 0 = bijgewerkt (of niets veranderd), 1 = mislukt (lock teruggezet).
"""
import json
import re
import subprocess
import sys
import time
import tomllib
import urllib.request
from datetime import datetime, timedelta, timezone
from pathlib import Path

UA = "updatestraat/1"  # zonder persoonsgegevens (25-12-2026)
CACHE = Path(r"P:\bouw\tmp\crates-datums.json")  # gedeeld tussen projecten; alleen publicatiedata, die veranderen niet
_cache: dict = {}
_vers: set[str] = set()  # in deze rit opgehaald
_laatste = 0.0


def vers(s: str) -> tuple:
    return tuple(int(x) if x.isdigit() else 0 for x in re.split(r"[.+-]", s)[:3])


def compatibel(a: str, b: str) -> bool:
    """Zelfde semver-reeks: gelijke major, of bij 0.x gelijke minor."""
    x, y = vers(a), vers(b)
    return x[0] == y[0] and (x[0] != 0 or x[1] == y[1])


def datums(naam: str, versie: str = "") -> dict[str, tuple[datetime, bool]]:
    """{versie: (publicatiedatum, ingetrokken)} van een crate, 1 verzoek per seconde. Staat `versie` niet in de bewaarde lijst, dan
    is die lijst verouderd en wordt hij opnieuw opgehaald (eerder telde zo'n versie onterecht als te jong)."""
    global _laatste
    if naam not in _cache or (versie and versie not in _cache[naam] and naam not in _vers):
        wacht = 1.1 - (time.time() - _laatste)
        if wacht > 0:
            time.sleep(wacht)
        req = urllib.request.Request(f"https://crates.io/api/v1/crates/{naam}/versions", headers={"User-Agent": UA})
        for poging in range(4):
            try:
                with urllib.request.urlopen(req, timeout=40) as r:
                    data = json.load(r)
                break
            except Exception:
                time.sleep(5 * (poging + 1))
        else:
            raise SystemExit(f"crates.io niet bereikbaar voor {naam}")
        _laatste = time.time()
        _vers.add(naam)
        _cache[naam] = {v["num"]: [v["created_at"], v["yanked"]] for v in data["versions"]}
        CACHE.parent.mkdir(parents=True, exist_ok=True)
        CACHE.write_text(json.dumps(_cache), encoding="utf-8")
    return {k: (datetime.fromisoformat(d.replace("Z", "+00:00")), y) for k, (d, y) in _cache[naam].items()}


def lock(pad: Path) -> dict[str, set[str]]:
    """{naam: {versies}} van de pakketten uit crates.io."""
    uit: dict[str, set[str]] = {}
    for p in tomllib.loads(pad.read_text(encoding="utf-8")).get("package", []):
        if str(p.get("source", "")).startswith("registry+"):
            uit.setdefault(p["name"], set()).add(p["version"])
    return uit


def cargo(map_: Path, *args: str) -> tuple[int, str]:
    r = subprocess.run(["cargo", *args], cwd=map_, capture_output=True, text=True)
    return r.returncode, (r.stdout + r.stderr)


def ouders_terug(pad: Path, map_: Path, naam: str, v: str, voor: dict) -> bool:
    """Zet de veranderde crates die `naam` vragen terug naar hun versie van voor de update; True als er minstens een terugging."""
    gelukt = False
    for p in tomllib.loads(pad.read_text(encoding="utf-8")).get("package", []):
        if not str(p.get("source", "")).startswith("registry+"):
            continue
        vraagt = any(x == naam or x.startswith(naam + " ") for x in p.get("dependencies", []))
        oud = sorted(voor.get(p["name"], set()), key=vers, reverse=True)
        if vraagt and oud and p["version"] not in oud:
            for x in oud:  # de nieuwste oude versie die cargo accepteert
                if cargo(map_, "update", "-p", f"{p['name']}@{p['version']}", "--precise", x)[0] == 0:
                    print(f"te jong: {naam} {v} gevraagd door {p['name']} {p['version']}, teruggezet naar {x}")
                    gelukt = True
                    break
    return gelukt


def stuk_voor_stuk(map_: Path, pad: Path, voor: dict, namen: list[str], grens: datetime) -> int:
    """Vanaf het oude lockbestand elke crate apart naar de nieuwste versie die oud genoeg is. Komt er iets te jongs mee of weigert
    cargo, dan gaat die ene stap terug. Meerdere rondes, want de ene crate kan pas omhoog na de andere."""
    def te_jong() -> bool:
        return any((d := datums(n, v).get(v)) is None or d[0] > grens for n, vs in lock(pad).items() for v in vs - voor.get(n, set()))
    for _ in range(4):
        klaar = 0
        for naam in namen:
            for v in sorted(lock(pad).get(naam, ()), key=vers):
                kand = [k for k, (dat, weg) in datums(naam).items()
                        if not weg and dat <= grens and "-" not in k and compatibel(k, v) and vers(k) > vers(v)]
                for k in sorted(kand, key=vers, reverse=True)[:3]:
                    stand = pad.read_bytes()
                    if cargo(map_, "update", "-p", f"{naam}@{v}", "--precise", k)[0] == 0 and not te_jong():
                        klaar += 1
                        break
                    pad.write_bytes(stand)
        if klaar == 0:
            break
    return sum(lock(pad).get(n) != voor.get(n) for n in namen)


def volg(map_: Path, doel: Path) -> int:
    """Zet de versies uit het (al gecontroleerde) lockbestand `doel` ook in het lockbestand van map_, met precise-updates (een
    projectmap met onvastgelegd werk: Cargo.toml en de rest blijven zoals ze zijn). Meerdere rondes, want sommige stellen (tauri,
    tauri-utils) moeten tegelijk omhoog; wat niet lukt blijft staan en wordt gemeld."""
    wil = {n: sorted(v, key=vers) for n, v in lock(doel).items()}
    for _ in range(6):
        nu = {n: sorted(v, key=vers) for n, v in lock(map_ / "Cargo.lock").items()}
        todo = [(n, nu[n][0], w[0]) for n, w in wil.items() if n in nu and len(w) == 1 and len(nu[n]) == 1 and nu[n] != w]
        if not todo:
            return 0
        klaar = 0
        for n, oud, nieuw in todo:
            if cargo(map_, "update", "-p", f"{n}@{oud}", "--precise", nieuw)[0] == 0:
                klaar += 1
        if klaar == 0:
            break
    rest = [n for n, w in wil.items() if n in lock(map_ / "Cargo.lock") and sorted(lock(map_ / "Cargo.lock")[n], key=vers) != w and len(w) == 1]
    print(f"niet gevolgd in de projectmap ({len(rest)}): {', '.join(rest[:20])}")
    return 0


def main() -> int:
    args = sys.argv[1:]
    map_ = Path(args.pop(0))
    if "--volg" in args:
        return volg(map_, Path(args[args.index("--volg") + 1]))
    dagen = int(args[args.index("--dagen") + 1]) if "--dagen" in args else 7
    if dagen < 7:  # 7-dagenregel zonder uitzondering (Manager 11-12): --dagen mag strenger, nooit korter
        sys.exit(f"--dagen {dagen} is korter dan 7: niet toegestaan")
    alleen = [a.split("=", 1) for a in args[args.index("--alleen") + 1:] if "=" in a and not a.startswith("--")] if "--alleen" in args else []
    # "minstens 7 volle dagen oud" zoals de lijst van T8-Servers het telt: de publicatiedag plus 7 volle dagen erna (29-11 mag mee vanaf 7-12)
    grens = datetime.combine((datetime.now(timezone.utc) - timedelta(days=dagen)).date(), datetime.min.time(), timezone.utc)
    if CACHE.exists():
        _cache.update(json.loads(CACHE.read_text(encoding="utf-8")))
    pad = map_ / "Cargo.lock"
    oud_tekst = pad.read_bytes()
    voor = lock(pad)

    def terug(reden: str) -> int:
        pad.write_bytes(oud_tekst)
        if not alleen and not familie and gestart:
            print(f"alles tegelijk lukt niet ({reden}); nu crate voor crate ({len(namen)} kandidaten)")
            print(f"crate voor crate: {stuk_voor_stuk(map_, pad, voor, namen, grens)} bijgewerkt")
            return verschil()
        print(f"MISLUKT, lockbestand teruggezet: {reden}")
        return 1

    def verschil() -> int:
        nu = lock(pad)
        for naam in sorted(set(nu) | set(voor)):
            a, b = sorted(voor.get(naam, ())), sorted(nu.get(naam, ()))
            if a != b:
                print(f"bijgewerkt {naam}: {', '.join(a) or '-'} -> {', '.join(b) or '-'}")
        return 0

    namen: list[str] = []
    gestart = False  # pas crate voor crate als de gewone cargo update zelf lukte
    houdvast = args[args.index("--houdvast") + 1] if "--houdvast" in args else ""
    familie = args[args.index("--familie") + 1:] if "--familie" in args else []
    if familie:
        specs = [f"{n}@{v}" for n in familie for v in voor.get(n, ())]
        code, uit = cargo(map_, "update", *[x for sp in specs for x in ("-p", sp)])
        if code:
            return terug(uit.strip()[-300:])
    elif houdvast and not alleen:
        # alles bijwerken behalve de crates die het patroon raakt (een stel dat alleen samen omhoog kan, zoals tauri met gtk)
        specs = [f"{n}@{v}" for n, vs in voor.items() if not re.search(houdvast, n) for v in vs]  # naam@versie: sommige crates staan er twee keer in
        code, uit = cargo(map_, "update", *[x for sp in specs for x in ("-p", sp)])
        if code:
            return terug(uit.strip()[-300:])
    elif alleen:
        for naam, versie in alleen:
            huidig = sorted(voor.get(naam, []), key=vers)
            spec = f"{naam}@{huidig[-1]}" if huidig else naam
            code, uit = cargo(map_, "update", "-p", spec, "--precise", versie)
            if code:
                return terug(f"{naam} {versie}: {uit.strip()[-300:]}")
    else:
        code, uit = cargo(map_, "update")
        if code:
            return terug(uit.strip()[-300:])

    gestart = True
    namen = sorted(n for n, vs in lock(pad).items() if n in voor and vs != voor[n])  # wat de gewone weg wilde bijwerken
    for ronde in range(60):
        nu = lock(pad)
        te_jong = []
        for naam, versies in nu.items():
            for v in versies - voor.get(naam, set()):
                d = datums(naam, v).get(v)
                if d is None or d[0] > grens:
                    te_jong.append((naam, v, d[0] if d else None))
        if not te_jong:
            break
        for naam, v, d in te_jong:
            if v not in lock(pad).get(naam, set()):
                continue  # intussen al weg door een eerdere terugzetting in deze ronde
            # nieuwste compatibele versie die oud genoeg is en niet ingetrokken, nooit hoger dan wat er nu staat
            kand = [k for k, (dat, y) in datums(naam).items() if not y and dat <= grens and compatibel(k, v) and vers(k) < vers(v)]
            kies = max(kand, key=vers) if kand else None
            oudere = sorted((x for x in voor.get(naam, set()) if compatibel(x, v)), key=vers)
            if kies is None and oudere:
                kies = oudere[-1]
            if kies is None:
                # een nieuwe afhankelijkheid zonder oudere versie: de crates die haar vragen en zelf veranderd zijn gaan terug
                if not ouders_terug(pad, map_, naam, v, voor):
                    return terug(f"{naam} {v} is te jong ({d}) en er is geen oudere versie, en geen ouder kan terug")
                continue
            code, uit = cargo(map_, "update", "-p", f"{naam}@{v}", "--precise", kies)
            if code and oudere and kies != oudere[-1]:
                code, uit = cargo(map_, "update", "-p", f"{naam}@{v}", "--precise", oudere[-1])
            if code:
                return terug(f"{naam} {v} kan niet terug naar {kies}: {uit.strip()[-300:]}")
            print(f"te jong: {naam} {v} teruggezet naar {kies}")
    else:
        return terug("te jonge versies bleven terugkomen")

    return verschil()


if __name__ == "__main__":
    sys.exit(main())
