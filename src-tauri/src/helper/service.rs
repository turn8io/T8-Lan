//! Een gesprek met het hulpdeel, van de deur tot het opruimen: wie is het, wat vraagt hij, en wat
//! moet er terug als hij weg is. De verbinding zelf zit achter [`Link`].

use super::watch::Watch;
use super::who::{Stranger, Visitor};
use super::work::{Caller, Failed, Helper, Journal, System};
use super::card::Way;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Zo lang mag een vrager zwijgen als er niets van hem openstaat. Daarna is de plek vrij voor een
/// ander; het venster belt gewoon opnieuw.
const QUIET: Duration = Duration::from_secs(20);
const MINUTE: Duration = Duration::from_secs(60);
/// Meer dan iemand kan klikken. Een programma dat blijft vragen loopt hier tegenaan.
const REQUESTS: usize = 30;
/// Zoveel weigeringen per minuut komen in de lijst. Anders duwt een vreemd programma met steeds
/// opnieuw proberen alles eruit wat er wel toe doet.
const REFUSALS: usize = 5;

pub trait Link {
    /// Wie er belt; bepaald voordat er iets gelezen wordt. `None` als Windows dat niet zegt.
    fn visitor(&self) -> Option<Visitor>;
    /// Het volgende bericht. `None` als de ander weg is of te lang zwijgt; zonder grens wachten
    /// we tot hij weg is.
    fn receive(&mut self, patience: Option<Duration>) -> Option<Vec<u8>>;
    /// `false` als de ander weg is.
    fn answer(&mut self, result: Result<(), Failed>) -> bool;
}

pub struct Service<S, J> {
    pub(super) helper: Helper<S, J>,
    /// Het volle pad van T8-Lan in Program Files.
    window: String,
    watch: Arc<Watch>,
    requests: Brake,
    refusals: Brake,
    /// Weigeringen die de rem buiten de lijst hield.
    not_listed: u32,
}

impl<S: System, J: Journal> Service<S, J> {
    /// Zet eerst terug wat er nog openstond: de vorige keer kan het hulpdeel zijn gestopt zonder
    /// op te ruimen. Pas daarna mag er iemand bij.
    pub fn start(mut helper: Helper<S, J>, window: String, watch: Arc<Watch>) -> Self {
        watch.during(|| helper.clean_up());
        Self { helper, window, watch, requests: Brake::new(REQUESTS), refusals: Brake::new(REFUSALS), not_listed: 0 }
    }

    /// Een heel gesprek. Komt pas terug als de ander weg is en alles van hem is opgeruimd.
    pub fn serve(&mut self, link: &mut impl Link) {
        let Some(visitor) = link.visitor() else {
            let nobody = Caller { program: String::new(), user: String::new() };
            return self.refuse(&nobody, Failed::Stranger(Stranger::Unknown));
        };
        if let Err(reason) = visitor.check(&self.window) {
            return self.refuse(&visitor.caller, Failed::Stranger(reason));
        }
        self.list_the_rest();
        // Een kaart die er bij de start niet was, kan er nu weer zijn.
        self.watch.during(|| self.helper.clean_up());
        loop {
            let patience = (!self.helper.needs_window()).then_some(QUIET);
            let Some(raw) = link.receive(patience) else { break };
            let result = if self.requests.allows(Instant::now()) {
                self.watch.during(|| self.helper.handle(&raw, visitor.caller.clone(), Way::Service))
            } else {
                self.refuse(&visitor.caller, Failed::TooMany);
                Err(Failed::TooMany)
            };
            if !link.answer(result) {
                break;
            }
        }
        self.watch.during(|| self.helper.clean_up());
    }

    fn refuse(&mut self, caller: &Caller, reason: Failed) {
        if self.refusals.allows(Instant::now()) {
            self.list_the_rest();
            self.helper.log_refusal(caller.clone(), reason);
        } else {
            self.not_listed = self.not_listed.saturating_add(1);
        }
    }

    /// Een regel met het aantal dat niet apart is opgeschreven, zodat een golf wel te zien is.
    fn list_the_rest(&mut self) {
        let count = std::mem::take(&mut self.not_listed);
        if count > 0 {
            self.helper.log_refusal(Caller::helper(), Failed::NotListed(count));
        }
    }
}

/// Hooguit zoveel keer per minuut. Geldt over gesprekken heen, dus opnieuw bellen helpt niet.
struct Brake {
    most: usize,
    recent: VecDeque<Instant>,
}

impl Brake {
    fn new(most: usize) -> Self {
        Self { most, recent: VecDeque::new() }
    }

    fn allows(&mut self, now: Instant) -> bool {
        while self.recent.front().is_some_and(|t| now.duration_since(*t) >= MINUTE) {
            self.recent.pop_front();
        }
        let room = self.recent.len() < self.most;
        if room {
            self.recent.push_back(now);
        }
        room
    }
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
