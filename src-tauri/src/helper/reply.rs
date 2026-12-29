//! Het antwoord van het hulpdeel: twee bytes, een versie en een nummer. Er komt dus nooit tekst van
//! het hulpdeel op het scherm; het venster maakt er zelf een zin van.

use super::card::NotAllowed;
use super::request::{Refused, VERSION};
use super::work::Failed;
use crate::network::address::Fault;

pub const LEN: usize = 2;

type Answer = Result<(), Failed>;

/// De plek in deze lijst is het nummer. Nieuwe redenen achteraan, en dan [`VERSION`] ophogen.
const ANSWERS: [Answer; 23] = [
    Ok(()),
    Err(Failed::Windows),
    Err(Failed::Refused(Refused::Malformed)),
    Err(Failed::Refused(Refused::OtherVersion)),
    Err(Failed::Refused(Refused::Card)),
    Err(Failed::Refused(Refused::Address(Fault::Address))),
    Err(Failed::Refused(Refused::Address(Fault::Mask))),
    Err(Failed::Refused(Refused::Address(Fault::Edge))),
    Err(Failed::Refused(Refused::Gateway)),
    Err(Failed::Refused(Refused::Dns)),
    Err(Failed::Refused(Refused::Hotspot)),
    Err(Failed::TooMany),
    Err(Failed::CardGone),
    Err(Failed::NameClash),
    Err(Failed::MoreAddresses),
    Err(Failed::Forbidden),
    Err(Failed::Card(NotAllowed::Never)),
    Err(Failed::Card(NotAllowed::AskFirst)),
    Err(Failed::InUse),
    Err(Failed::AddressTaken),
    Err(Failed::HasFixedAddress),
    Err(Failed::NotRemembered),
    Err(Failed::NothingOpen),
];

/// Een vreemde krijgt nooit antwoord; zo'n reden hoort hier dus niet te komen en wordt "Windows".
pub fn encode(answer: Answer) -> [u8; LEN] {
    let number = ANSWERS.iter().position(|a| *a == answer).unwrap_or(1);
    [VERSION, number as u8]
}

/// `None` als het geen antwoord van dit hulpdeel is.
pub fn decode(raw: &[u8]) -> Option<Answer> {
    match raw {
        [VERSION, number] => ANSWERS.get(usize::from(*number)).copied(),
        [_, _] => Some(Err(Failed::Refused(Refused::OtherVersion))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::who::Stranger;
    use super::*;

    #[test]
    fn every_answer_arrives_as_it_was_sent() {
        for (at, answer) in ANSWERS.into_iter().enumerate() {
            assert_eq!(usize::from(encode(answer)[1]), at, "staat er twee keer in: {answer:?}");
            assert_eq!(decode(&encode(answer)), Some(answer));
        }
        assert_eq!(decode(&encode(Err(Failed::Stranger(Stranger::Unknown)))), Some(Err(Failed::Windows)));
    }

    /// Komt er een reden bij, dan bouwt dit niet meer: zet hem dan ook in [`ANSWERS`].
    fn gets_an_answer(reason: Failed) -> bool {
        match reason {
            Failed::Stranger(_) | Failed::NotListed(_) => false,
            Failed::Refused(_) | Failed::TooMany | Failed::CardGone | Failed::NameClash | Failed::MoreAddresses => true,
            Failed::Forbidden | Failed::Card(_) | Failed::InUse | Failed::AddressTaken | Failed::HasFixedAddress => true,
            Failed::NotRemembered | Failed::NothingOpen | Failed::Windows => true,
        }
    }

    #[test]
    fn a_stranger_has_no_number() {
        assert!(ANSWERS.into_iter().filter_map(Result::err).all(gets_an_answer));
    }

    #[test]
    fn anything_else_is_no_answer() {
        for raw in [&[][..], &[VERSION], &[VERSION, 0, 0], &[VERSION, ANSWERS.len() as u8], &[VERSION, 255]] {
            assert_eq!(decode(raw), None, "{raw:?}");
        }
        assert_eq!(decode(&[VERSION + 1, 0]), Some(Err(Failed::Refused(Refused::OtherVersion))));
    }
}
