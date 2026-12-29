//! Een klok op elke opdracht. Blijft Windows hangen, dan hangt het hulpdeel mee: het doet een
//! opdracht tegelijk, dus niemand kan er meer bij en een kaart kan half ingesteld blijven staan.
//! Een draad is niet af te breken, het hele programma wel. Windows start het daarna opnieuw, en
//! de start zet terug wat er nog openstond.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Ruim boven een gewone wissel, die een paar seconden duurt.
pub const LIMIT: Duration = Duration::from_secs(90);

#[derive(Default)]
pub struct Watch {
    busy_since: Mutex<Option<Instant>>,
}

impl Watch {
    /// Voer `work` uit met de klok erop. Loopt `work` vast of stuk, dan blijft de klok lopen.
    pub fn during<T>(&self, work: impl FnOnce() -> T) -> T {
        self.set(Some(Instant::now()));
        let result = work();
        self.set(None);
        result
    }

    fn set(&self, since: Option<Instant>) {
        *self.busy_since.lock().unwrap_or_else(|e| e.into_inner()) = since;
    }

    fn stuck(&self, limit: Duration) -> bool {
        let since = *self.busy_since.lock().unwrap_or_else(|e| e.into_inner());
        since.is_some_and(|s| s.elapsed() >= limit)
    }
}

/// Kijk op een eigen draad mee en roep `give_up` een keer aan als een opdracht te lang duurt. In
/// de dienst sluit die het programma af.
pub fn guard(watch: Arc<Watch>, limit: Duration, give_up: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        while !watch.stuck(limit) {
            std::thread::sleep(limit / 20);
        }
        give_up();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn work_that_hangs_is_given_up_and_other_work_is_not() {
        let watch = Arc::new(Watch::default());
        let (tell, given_up) = mpsc::channel();
        guard(Arc::clone(&watch), Duration::from_secs(3), move || _ = tell.send(()));
        // Kort werk telt niet op, en wachten tussen twee vragen telt niet mee. Samen meer dan de grens, elk
        // stuk er ver onder: op een volle pc duurt een pauze van 50 ms soms meer dan een seconde.
        for _ in 0..9 {
            watch.during(|| std::thread::sleep(Duration::from_millis(200)));
            std::thread::sleep(Duration::from_millis(200));
        }
        assert!(given_up.try_recv().is_err(), "te vroeg opgegeven");

        let (release, hanging) = mpsc::channel::<()>();
        let stuck = Arc::clone(&watch);
        std::thread::spawn(move || stuck.during(|| _ = hanging.recv()));
        assert!(given_up.recv_timeout(Duration::from_secs(30)).is_ok(), "bleef wachten");
        drop(release);
    }

    #[test]
    fn work_that_breaks_counts_as_stuck() {
        let watch = Watch::default();
        let work = || -> () { panic!("nagebootst") };
        let broken = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| watch.during(work)));
        assert!(broken.is_err() && watch.stuck(Duration::ZERO));
    }
}
