//! De MCP-server van T8-Lan: een assistent (Claude Code, een eigen agent) bedient T8-Lan zoals de
//! knoppen in het venster dat doen. Ontwerp en afwegingen: `docs/mcp.md`.
//!
//! - [`bridge`]: `T8-Lan.exe mcp`, het programma dat de assistent start. Het praat over stdin en
//!   stdout met de assistent en over een pipe met het venster. Geen poort, geen sleutel.
//! - [`door`]: de pipe in het venster. Alleen het eigen programma van dezelfde gebruiker, achter het
//!   scherm, komt erin, en alleen als MCP in het venster aan staat.
//! - [`protocol`]: JSON-RPC en de MCP-specificatie (2026-07-28 en de oudere met `initialize`).
//! - [`tools`] en [`paths`]: vier tools, en per pad wat het doet. [`lan`]: de knoppen zelf.
//!
//! Een wijziging aan een netwerkkaart loopt door dezelfde functies als de knop, dus zonder
//! beheerdersrechten via het hulpdeel met dezelfde grenzen. MCP krijgt nooit meer dan het venster.

pub mod bridge;
mod door;
pub mod lan;
mod paths;
pub mod protocol;
mod talk;
mod tools;
mod words;

pub use door::open as open_door;

/// De naam van de pipe, per sessie: twee gebruikers op een pc (extern bureaublad) zitten elkaar
/// zo niet in de weg.
pub fn pipe_name(session: u32) -> String {
    format!(r"\\.\pipe\T8-Lan-mcp-{session}")
}

/// Langste bericht in een richting. Groter wordt geweigerd, niet afgekapt.
pub const MAX: usize = 256 * 1024;

#[cfg(test)]
mod tests;
