// Hide console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use t8_lan_lib::changes::{self, Way};
use t8_lan_lib::{autostart, elevation, helper, recovery, single_instance};

fn main() {
    match std::env::args().nth(1).as_deref() {
        // De installer roept dit aan na het kopiëren, als beheerder: registreer de autostart en stop
        // meteen, zonder venster.
        Some("--register-autostart") => {
            if let Err(e) = autostart::apply(true) {
                eprintln!("{e}");
                std::process::exit(1);
            }
            return;
        }
        // De installer en het verwijderprogramma roepen dit aan nadat T8-Lan stopte, en T8-Lan zelf
        // als er nog iets van voor de dienst openstaat: draaide de DHCP-server of hotspot nog, dan
        // gaat de netwerkkaart terug naar de vorige instelling. Uitkomst 2: er kon iets niet terug.
        // Met `--restore-all` ook wat de dienst openheeft. Dat stopt de dienst, dus alleen het
        // verwijderprogramma vraagt het: anders verliest een ander T8-Lan zijn verbinding.
        Some(word @ ("--restore" | "--restore-all")) => {
            if elevation::is_admin() {
                recovery::clean_up();
                let all_back = word == "--restore" || helper::host::put_back();
                if recovery::anything_open() || !all_back {
                    std::process::exit(2);
                }
            }
            return;
        }
        // Een assistent start dit (MCP over stdin en stdout). Geen venster, geen beheerdersvraag:
        // het praat alleen met een T8-Lan dat al draait.
        Some("mcp") => std::process::exit(t8_lan_lib::mcp::bridge::run()),
        _ => {}
    }

    match changes::way(elevation::is_admin(), helper::available()) {
        Way::Direct => {}
        Way::Helper => changes::use_helper(),
        // Draait T8-Lan al, dan is er niets te vragen. Anders opnieuw starten voor het claimen
        // hieronder, want de tweede zou deze nog zien en stoppen.
        Way::AskAdmin => {
            if !single_instance::wake_running() {
                elevation::run_as_admin("", None);
            }
            return;
        }
    }

    // Nooit twee instanties: een tweede start laat de eerste zijn venster tonen en stopt.
    if !single_instance::claim_primary() {
        return;
    }

    t8_lan_lib::run();
}
