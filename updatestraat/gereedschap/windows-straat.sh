#!/usr/bin/env bash
# Gedeelde updatestraat voor de Windows-programma's (Rust, Tauri, met of zonder frontend). Elk project heeft een dunne
# aanroeper updatestraat/windows.sh die alleen de VARIABELEN hieronder zet en dan dit script start. Kopie in
# updatestraat/gereedschap/ van elk project (gereedschap/VERSIE houdt de sha256 bij).
#
# Wat de rit doet (altijd op een schone kopie van HEAD onder P:\bouw\<project>\schoon, dus werk van een andere sessie in de
# projectmap raakt niets en de bouw bewijst de stand die vastgelegd wordt):
#  1. controle: C: heeft minstens 100 GB vrij, er loopt geen andere cargo-bouw (een slot onder P:\bouw);
#  2. versies uitlezen (voor) uit alle Cargo.lock en package-lock.json;
#  3. gericht bijwerken: cargo_leeftijd.py (alleen versies van minstens 7 volle dagen oud, nooit jonger) per Cargo.lock;
#     met de vlag --alleen naam=versie ... alleen die crates. Npm: alleen als UPDATELIJST is gezet, via lockbijwerken.py;
#  4. bouwen en testen onder P:\bouw (CARGO_TARGET_DIR, npm-cache, -j 4, een bouw tegelijk): CARGO_STAPPEN en NPM_STAPPEN;
#  5. verslag in VERSLAGMAP (versies voor en na, uitslag);
#  6. groen: alleen de lockbestanden (en package.json) vastleggen op de gewone tak en pushen als er een remote is. Dat gaat met
#     git-plumbing op de HEAD van de projectmap, dus ander onvastgelegd werk blijft onaangeroerd. Rood: er wordt niets vastgelegd.
# NOOIT: tekenen, een uitgave maken, publiceren, een repository aanmaken. Er komt geen versienummer bij.
#
# Variabelen van de aanroeper:  PROJECT, BOUWNAAM (optioneel: mapnaam onder P:ouw zonder spaties), PM (projectmap), CARGOMAPPEN=(...) (mappen met Cargo.lock, vanaf PM),
#   CARGOSTAPPEN=("check --workspace --all-targets" "test --workspace") (cargo-argumenten; -j 4 komt er vanzelf bij),
#   NPMMAPPEN=(...) (mappen met package-lock.json die bijgewerkt en gebouwd worden), NPMSTAPPEN="run build",
#   ARCHIEFPADEN=(Windows) (alleen deze paden van HEAD in de schone kopie; leeg = alles),
#   WERKMAPPEN=(rust-everon) (mappen waarvan de bron niet in git staat: de werkmap gaat erbij, het lockbestand komt uit HEAD),
#   HOUDVAST="regex" (crates die bij het bijwerken blijven staan; voor een stel dat samen moet, zoals tauri en gtk),
#   VOORBOUW="..." (opdracht in de schone kopie vlak voor cargo, bijvoorbeeld een lege dist voor Tauri), VERSLAGMAP.
# Vlaggen: --droog (alleen bijwerken en tonen wat er zou veranderen, geen bouw), --alleen-test (niets bijwerken, wel bouwen en testen),
#   --alleen naam=versie ... (gerichte cargo-updates), --geen-commit.
# Van buiten: UPDATELIJST (optioneel, voor npm), VERSLAGMAP.
# Laatste regel van het log: STRAAT KLAARGEZET, STRAAT ROOD: <reden> of STRAAT: niets te doen.
set -uo pipefail
for v in NPMMAPPEN ARCHIEFPADEN CARGOSTAPPEN WERKMAPPEN; do declare -p $v >/dev/null 2>&1 || eval "$v=()"; done   # niet gezette lijsten zijn leeg
GEREED="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
m() { cygpath -m "$1"; }
pad() { if [ "$1" = . ]; then echo "$2"; else echo "$1/$2"; fi; }   # pad in de repo; "." is de hoofdmap
DATUM=$(date +%F)
BOUWWORTEL="/p/bouw/${BOUWNAAM:-$PROJECT}"; SCHOON="$BOUWWORTEL/schoon"
DROOG=nee; ALLEENTEST=nee; COMMIT=ja; ALLEEN=()
while [ $# -gt 0 ]; do case "$1" in
  --droog) DROOG=ja ;; --alleen-test) ALLEENTEST=ja ;; --geen-commit) COMMIT=nee ;;
  --alleen) shift; while [ $# -gt 0 ] && [[ "$1" == *=* ]]; do ALLEEN+=("$1"); shift; done; continue ;;
  *) echo "onbekende vlag $1"; exit 1 ;; esac; shift; done
VERSLAGMAP="${VERSLAGMAP:-$PM/updatestraat/verslagen}"; mkdir -p "$VERSLAGMAP"
LOG="$VERSLAGMAP/windows-$PROJECT-$DATUM.log"
SLOT=/p/bouw/.cargo-bouw.slot

rood() { echo "STRAAT ROOD: $*"; rmdir "$SLOT" 2>/dev/null; exit 1; }

rit() {
echo "== $(date '+%F %T') windows-straat $PROJECT"
# 1. veiligheid: schijfruimte en een bouw tegelijk
vrij=$(df -BG /c | awk 'NR==2{gsub("G","",$4);print $4}')
[ "$vrij" -ge 100 ] || rood "C: heeft nog maar $vrij GB vrij (minimaal 100)"
mkdir "$SLOT" 2>/dev/null || rood "er loopt al een andere bouw (slot $SLOT; is hij oud en leeg, dan rmdir)"
trap 'rmdir "$SLOT" 2>/dev/null' EXIT
export npm_config_cache="$(m /p/bouw)/npm-cache" CARGO_INCREMENTAL=0

# 2. schone kopie van HEAD
rm -rf "$SCHOON"; mkdir -p "$SCHOON"
# -m: verse tijdstempels, zodat cargo nooit uitvoer van een oudere rit in de target voor deze bron aanziet (12-12-2026,
# data/testscripts-gedeelde-map-2026-12-11.md in T8-Updatecheck; zelfde reparatie als Teamaet c73b3bb9).
git -C "$PM" archive HEAD "${ARCHIEFPADEN[@]}" | tar -x -m -C "$SCHOON" 2>/dev/null || rood "git archive van HEAD mislukte"
# WERKMAPPEN: mappen waarvan de bron niet (helemaal) in git staat; de bestanden uit de werkmap gaan erbij, behalve het lockbestand
for d in "${WERKMAPPEN[@]}"; do tar -C "$PM/$d" --exclude=target --exclude=Cargo.lock --exclude=.git -cf - . | tar -C "$SCHOON/$d" -m -xf - || rood "werkmap $d kopieren mislukte"; done
TAK=$(git -C "$PM" branch --show-current); KOP=$(git -C "$PM" rev-parse HEAD)
# Een target per tak: twee takken delen nooit bouwuitvoer.
export CARGO_TARGET_DIR="$(m "$BOUWWORTEL")/target-$(printf %s "${TAK:-los}" | tr -c 'A-Za-z0-9._-' _)"
echo "schone kopie van $TAK ${KOP:0:7}"
for d in "${CARGOMAPPEN[@]}"; do cp "$SCHOON/$d/Cargo.lock" "$BOUWWORTEL/voor-$(echo "$d" | tr '/' '_').lock"; done

# 3. bijwerken
if [ $ALLEENTEST = nee ]; then
  echo "== bijwerken (cargo, alleen versies van minstens 7 volle dagen oud)"
  for d in "${CARGOMAPPEN[@]}"; do
    echo "-- $d"
    if [ ${#ALLEEN[@]} -gt 0 ]; then py -I "$(m "$GEREED/cargo_leeftijd.py")" "$(m "$SCHOON/$d")" --alleen "${ALLEEN[@]}"
    else py -I "$(m "$GEREED/cargo_leeftijd.py")" "$(m "$SCHOON/$d")" ${HOUDVAST:+--houdvast "$HOUDVAST"}; fi || rood "cargo bijwerken in $d mislukte"
  done
  if [ ${#NPMMAPPEN[@]} -gt 0 ] && [ -n "${UPDATELIJST:-}" ]; then
    echo "== bijwerken (npm, via de lijst)"
    py -I "$(m "$GEREED/lockbijwerken.py")" "$(m "$UPDATELIJST")" "$PROJECT" "$(m "$SCHOON")" 2>&1 | grep -v bijvangst
    [ "${PIPESTATUS[0]}" = 0 ] || [ "${PIPESTATUS[0]}" = 3 ] || rood "npm bijwerken mislukte"
  fi
fi
[ $DROOG = ja ] && { echo "STRAAT: droog, geen bouw"; return 0; }

# 4. bouwen en testen onder P:\bouw
for d in "${NPMMAPPEN[@]}"; do
  echo "== npm $d: ci en $NPMSTAPPEN"
  (cd "$SCHOON/$d" && npm ci --no-audit --no-fund 2>&1 | tail -3 && npm $NPMSTAPPEN 2>&1 | tail -15) || rood "npm in $d mislukte"
done
[ -n "${VOORBOUW:-}" ] && { (cd "$SCHOON" && eval "$VOORBOUW") || rood "voorbouw mislukte"; }
for d in "${CARGOMAPPEN[@]}"; do
  for s in "${CARGOSTAPPEN[@]}"; do
    echo "== cargo $s ($d)"
    (cd "$SCHOON/$d" && eval "cargo $s -j 4" 2>&1 | grep -v -E "^\s*(Compiling|Checking|Downloaded|Downloading|Blocking|Updating|Locking|Adding|Fresh)" | tail -40; exit "${PIPESTATUS[0]}") || rood "cargo $s in $d mislukte"
  done
done

# 5. verschil en vastleggen
GEWIJZIGD=()
for d in "${CARGOMAPPEN[@]}"; do cmp -s "$SCHOON/$d/Cargo.lock" "$BOUWWORTEL/voor-$(echo "$d" | tr '/' '_').lock" || GEWIJZIGD+=("$(pad "$d" Cargo.lock)"); done
for d in "${NPMMAPPEN[@]}"; do git -C "$PM" show "HEAD:$(pad "$d" package-lock.json)" 2>/dev/null | tr -d '\r' | cmp -s - <(tr -d '\r' < "$SCHOON/$d/package-lock.json") || GEWIJZIGD+=("$(pad "$d" package-lock.json)" "$(pad "$d" package.json)"); done
[ ${#GEWIJZIGD[@]} -gt 0 ] || { echo "STRAAT: niets te doen"; return 0; }
echo "gewijzigd: ${GEWIJZIGD[*]}"
[ $COMMIT = ja ] || { echo "STRAAT KLAARGEZET (niet vastgelegd, --geen-commit)"; return 0; }
IDX="$BOUWWORTEL/index.tmp"; rm -f "$IDX"
export GIT_INDEX_FILE="$IDX"; git -C "$PM" read-tree HEAD
for f in "${GEWIJZIGD[@]}"; do
  [ -f "$SCHOON/$f" ] || continue
  blob=$(git -C "$PM" hash-object -w --path="$f" "$SCHOON/$f")
  git -C "$PM" update-index --cacheinfo "100644,$blob,$f"
done
boom=$(git -C "$PM" write-tree); unset GIT_INDEX_FILE
nieuw=$(git -C "$PM" -c user.name="$(git -C "$PM" log -1 --format=%an)" -c user.email="$(git -C "$PM" log -1 --format=%ae)" \
  commit-tree "$boom" -p "$KOP" -m "Updates $DATUM: bibliotheken bijgewerkt (minstens 7 dagen oud), gebouwd en getest onder P:/bouw (updatestraat)

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>")
git -C "$PM" update-ref "refs/heads/$TAK" "$nieuw" "$KOP" || rood "de tak is intussen verschoven; niets vastgelegd"
echo "vastgelegd: $(git -C "$PM" log --oneline -1 "$TAK")"
for f in "${GEWIJZIGD[@]}"; do [ -f "$SCHOON/$f" ] && git -C "$PM" reset -q HEAD -- "$f"; done   # index weer gelijk aan HEAD, werkmap blijft zoals hij is
# de projectmap zelf gelijktrekken: een schoon bestand wordt gewoon vervangen; een bestand met ander onvastgelegd werk (Cargo.toml
# wijkt af) krijgt dezelfde versies via precise-updates, zodat een latere commit van die sessie de bijwerking niet terugdraait
for f in "${GEWIJZIGD[@]}"; do
  [ -f "$SCHOON/$f" ] || continue
  if git -C "$PM" diff --quiet "$KOP" -- "$f"; then cp "$SCHOON/$f" "$PM/$f"
  elif [[ "$f" == */Cargo.lock || "$f" == Cargo.lock ]]; then
    echo "projectmap $f heeft ander werk: versies volgen"
    py -I "$(m "$GEREED/cargo_leeftijd.py")" "$(m "$PM/$(dirname "$f")")" --volg "$(m "$SCHOON/$f")" | tail -2
  else echo "LET OP: $f in de projectmap heeft ander werk; niet gelijkgetrokken"; fi
done
REMOTE=$(git -C "$PM" remote | head -1)
if [ -n "$REMOTE" ]; then git -C "$PM" push -q "$REMOTE" "$TAK" && echo "gepusht naar $REMOTE" || echo "LET OP: pushen is mislukt"; fi
echo "STRAAT KLAARGEZET: $PROJECT bijgewerkt, gebouwd en getest; geen uitgave, niet getekend."
}
rit 2>&1 | tee -a "$LOG"
exit "${PIPESTATUS[0]}"
