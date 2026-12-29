//! `T8-Lan-hulp.exe`: het hulpdeel van T8-Lan. Alles staat in `helper/`.
#![windows_subsystem = "windows"]

fn main() {
    std::process::exit(t8_lan_lib::helper::host::main());
}
