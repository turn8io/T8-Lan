#!/usr/bin/env bash
# Windows-kant van T8-LAN (het Windows-programma voor het netwerk): dunne aanroeper van de gedeelde straat in gereedschap/windows-straat.sh.
#   bash updatestraat/windows.sh [--droog | --alleen-test | --geen-commit | --alleen naam=versie ...]
# Uitleg van de rit en de vlaggen: de kop van gereedschap/windows-straat.sh.
HIER="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PM="$(cd "$HIER/.." && pwd)"
PROJECT=T8-LAN
CARGOMAPPEN=(src-tauri)
CARGOSTAPPEN=("check --workspace --all-targets" "test --workspace --no-run")   # de testprogramma-exe van dit project vraagt beheerdersrechten (Windows-fout 740): wel bouwen, niet starten
NPMMAPPEN=(.); NPMSTAPPEN="run build"
HOUDVAST="^(tauri|tao$|wry$|muda$|tray-icon$|webkit2gtk|javascriptcore|gtk|gdk|glib|gio|gobject|pango|cairo|atk|soup|libappindicator|rfd$)"   # tauri en gtk kunnen alleen samen omhoog (wacht op tauri-plugin-dialog 2.9.0 en tauri-plugin-fs 2.8.0 van 30-11)
source "$HIER/gereedschap/windows-straat.sh" "$@"
