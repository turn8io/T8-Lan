// Hide console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Admin elevation is handled by the embedded Windows manifest
    // (requireAdministrator in build.rs), so by the time we get here the
    // process is always elevated.

    // De installer roept dit aan na het kopiëren: registreer de autostart-taak en stop meteen,
    // zonder venster.
    if std::env::args().nth(1).as_deref() == Some("--register-autostart") {
        if let Err(e) = t8_lan_lib::autostart::apply(true) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }

    // Het verwijderprogramma roept dit aan nadat het T8-Lan stopte: draaide de DHCP-server of
    // hotspot nog, dan gaat de netwerkkaart terug naar de vorige instelling.
    if std::env::args().nth(1).as_deref() == Some("--restore") {
        t8_lan_lib::recovery::clean_up();
        return;
    }

    // Nooit twee instanties: een tweede start laat de eerste zijn venster tonen en stopt.
    if !t8_lan_lib::single_instance::claim_primary() {
        return;
    }

    t8_lan_lib::run();
}
