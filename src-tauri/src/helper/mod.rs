//! Het hulpdeel: het enige stuk van T8-Lan dat straks nog als beheerder draait. Het venster en
//! de scan draaien dan als gewone gebruiker en vragen hier om een wijziging aan een netwerkkaart.
//!
//! - [`request`]: de vraag, en of die klopt.
//! - [`card`]: welke kaarten mogen.
//! - [`work`]: de volgorde bij elke vraag. Weet niets van Windows, zodat alles te proberen is.
//! - [`who`]: wie er mag vragen. [`service`]: een heel gesprek, tot en met het opruimen.
//! - [`pipe`]: de deur, en wie er belt volgens Windows ([`process`], [`signature`]).
//! - [`line`]: het venster belt en kijkt na of het de echte dienst is. [`reply`]: het antwoord.
//!   Beide kanten lezen en schrijven met [`wire`].
//! - [`watch`]: ingrijpen als Windows blijft hangen.
//! - [`command`], [`hosted`] en [`system`]: het echte werk.
//!
//! - [`journal`]: wat er nog terug moet, op schijf. [`eventlog`]: het logboek van Windows.
//! - [`host`]: het programma als dienst. [`scm`]: de dienst zetten, starten en weghalen.
//!   [`job`]: netsh stopt mee.
//! - [`client`]: zo gebruikt het venster dit alles, via `crate::changes`.
//!
//! De installer zet de dienst, werkt hem bij en haalt hem weg (`installer/installer-hooks.nsh`). Lukt het
//! zetten niet, dan doet T8-Lan alles zelf als beheerder. De weg met een beheerdersvraag per wijziging
//! is er nog niet.
#![allow(dead_code)]

pub use client::{available, Client};
pub use journal::anything_open;

/// De naam van de dienst bij Windows.
const SERVICE: &str = "T8-Lan-hulp";

mod card;
mod client;
mod command;
pub(crate) mod eventlog;
pub mod host;
mod hosted;
mod job;
mod journal;
mod line;
mod pipe;
pub(crate) mod process;
mod reply;
mod request;
mod scm;
mod service;
mod signature;
mod system;
mod watch;
mod who;
pub(crate) mod wire;
mod work;
