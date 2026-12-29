//! Camera-/CCTV-merkherkenning op basis van de MAC-OUI (eerste 3 bytes).
//!
//! Bewust beperkt tot toegewijde camera-/surveillance-fabrikanten, zodat we geen
//! algemene netwerkapparatuur (switches, access points, pc's) ten onrechte als camera
//! bestempelen. De tabel is pure data; nieuwe prefixes met hoofdletters en dubbele punt ("XX:XX:XX").
//! Nagelopen op 26-12-2026 met de lijst van IEEE (uit Wireshark 4.6.10: `tshark -G manuf`).

/// Merknaam met zijn OUI-prefixes.
type Brands = [(&'static str, &'static [&'static str])];

/// Merken waarvan een apparaat vrijwel zeker een camera of recorder is.
const CAMERA_OUIS: &Brands = &[
    // Hangzhou Hikvision Digital Technology.
    (
        "Hikvision",
        &[
            "00:BC:99", "04:03:12", "04:EE:CD", "08:3B:C1", "08:54:11", "08:A1:89", "08:CC:81",
            "0C:75:D2", "10:12:FB", "18:68:CB", "18:80:25", "24:0F:9B", "24:28:FD", "24:32:AE",
            "24:48:45", "28:57:BE", "2C:A5:9C", "34:09:62", "3C:1B:F8", "40:AC:BF", "40:B5:70",
            "44:19:B6", "44:47:CC", "44:A6:42", "48:78:5B", "4C:1F:86", "4C:62:DF", "4C:BD:8F",
            "4C:F5:DC", "50:E5:38", "54:8C:81", "54:C4:15", "58:03:FB", "58:50:ED", "5C:34:5B",
            "64:DB:8B", "68:6D:BC", "74:3F:C2", "80:48:9F", "80:7C:62", "80:BE:AF", "80:F5:AE",
            "84:94:59", "84:9A:40", "88:DE:39", "8C:22:D2", "8C:E7:48", "94:E1:AC", "98:8B:0A",
            "98:9D:E5", "98:DF:82", "98:F1:12", "A0:FF:0C", "A4:14:37", "A4:29:02", "A4:4B:D9",
            "A4:A4:59", "A4:D5:C2", "AC:B9:2F", "AC:CB:51", "B0:FF:0D", "B4:A3:82", "BC:5E:33",
            "BC:9B:5E", "BC:AD:28", "BC:BA:C2", "C0:51:7E", "C0:56:E3", "C0:6D:ED", "C4:2F:90",
            "C8:A7:02", "CC:13:F3", "D4:E8:53", "DC:07:F8", "DC:D2:6A", "E0:BA:AD", "E0:CA:3C",
            "E0:DF:13", "E4:D5:8B", "E8:A0:ED", "EC:A9:71", "EC:C8:9C", "F8:4D:FC", "FC:9F:FD",
        ],
    ),
    // Zhejiang Dahua Technology en Zhejiang Dahua Zhilian.
    (
        "Dahua",
        &[
            "08:ED:ED", "14:A7:8B", "20:2C:05", "24:52:6A", "30:DD:AA", "38:AF:29", "3C:E3:6B",
            "3C:EF:8C", "40:7A:A4", "4C:11:BF", "4C:99:E8", "5C:F5:1A", "64:FD:29", "6C:1C:71",
            "74:C9:29", "8C:E9:B4", "90:02:A9", "98:F9:CC", "9C:14:63", "A0:BD:1D", "A8:CA:87",
            "B4:4C:3B", "BC:32:5F", "C0:39:5A", "C4:AA:C4", "D4:43:0E", "E0:2E:FE", "E0:50:8B",
            "E4:24:6C", "F4:B1:C2", "F8:CE:07", "FC:5F:49", "FC:B6:9D",
        ],
    ),
    ("Axis", &["00:40:8C", "AC:CC:8E", "B8:A4:4F", "E8:27:25"]),
    // VCS, nu Bosch.
    ("Bosch", &["00:07:5F"]),
    // Samsung Techwin, nu Hanwha Vision.
    ("Hanwha (Wisenet)", &["00:09:18", "44:B4:23", "E4:30:22"]),
    (
        "Uniview",
        &["14:BA:88", "48:EA:63", "6C:F1:7E", "88:26:3F", "C4:79:05"],
    ),
    ("Vivotek", &["00:02:D1"]),
    ("Mobotix", &["00:03:C5"]),
    ("Reolink", &["EC:71:DB"]),
    ("Amcrest", &["00:65:1E", "9C:8E:CD", "A0:60:32"]),
    // Niet ingeschreven bij IEEE.
    ("Foscam", &["00:62:6E"]),
    // Avigilon, nu op naam van Motorola Solutions.
    ("Avigilon", &["00:18:85"]),
];

/// Overige beveiligingsmerken: intercoms, toegangscontrole en alarmpanelen (GE Security, daarna
/// Interlogix/Aritech, nu Carrier). Apart van [`CAMERA_OUIS`], zodat deze apparaten wel een merk
/// krijgen maar niet als camera worden gemarkeerd.
const OTHER_OUIS: &Brands = &[
    ("2N intercom", &["7C:1E:B3"]),
    // 00:13:CB gemeten op een Stentofon (12-11-2026).
    ("Zenitel intercom", &["00:13:CB", "C0:BA:E6"]),
    // Bosch Access Systems. Bosch Security Systems (00:01:31, 00:04:63) staat er bewust niet in: dat
    // kan een camera of een alarmpaneel zijn.
    ("Bosch", &["00:10:17", "00:1B:86"]),
    ("GE/Interlogix alarm", &["00:17:55"]),
    ("UTC/Interlogix alarm", &["00:08:F8", "00:B0:19"]),
    ("Carrier Fire & Security", &["9C:F6:1A"]),
];

fn lookup(table: &Brands, mac: &str) -> Option<&'static str> {
    let prefix = mac.get(..8)?.to_ascii_uppercase();
    table
        .iter()
        .find(|(_, ouis)| ouis.contains(&prefix.as_str()))
        .map(|(brand, _)| *brand)
}

/// Zoek het camera-merk bij een MAC-adres ("XX:XX:XX:XX:XX:XX"). `None` als de
/// fabrikant niet in de camera-tabel staat.
pub fn lookup_brand(mac: &str) -> Option<&'static str> {
    lookup(CAMERA_OUIS, mac)
}

/// Zoek een beveiligingsmerk dat geen cameramerk is. `None` indien niet in [`OTHER_OUIS`].
pub fn lookup_other_brand(mac: &str) -> Option<&'static str> {
    lookup(OTHER_OUIS, mac)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_oui_matches() {
        assert_eq!(lookup_brand("44:19:B6:11:22:33"), Some("Hikvision"));
        assert_eq!(lookup_brand("3C:EF:8C:00:00:00"), Some("Dahua"));
        for oui in ["08:CC:81", "0C:75:D2", "04:EE:CD", "88:DE:39", "CC:13:F3"] {
            assert_eq!(
                lookup_brand(&format!("{oui}:F6:34:54")),
                Some("Hikvision"),
                "{oui}"
            );
        }
    }

    #[test]
    fn lookup_is_case_insensitive() {
        assert_eq!(lookup_brand("44:19:b6:aa:bb:cc"), Some("Hikvision"));
    }

    #[test]
    fn other_oui_matches() {
        assert_eq!(
            lookup_other_brand("00:17:55:00:00:05"),
            Some("GE/Interlogix alarm")
        );
        assert_eq!(
            lookup_other_brand("9C:F6:1A:00:00:00"),
            Some("Carrier Fire & Security")
        );
    }

    #[test]
    fn camera_lookup_ignores_other_ouis() {
        // Een alarm-OUI is géén camera.
        assert_eq!(lookup_brand("00:17:55:00:00:05"), None);
        // Toegangscontrole van Bosch ook niet.
        assert_eq!(lookup_brand("00:1B:86:00:00:00"), None);
        assert_eq!(lookup_other_brand("00:1B:86:00:00:00"), Some("Bosch"));
    }

    /// Stonden tot 0.6.2 als Hikvision in de tabel, maar zijn van Cisco en Samsung.
    #[test]
    fn a_switch_or_phone_is_no_camera() {
        for mac in ["18:80:90:00:00:00", "24:18:1D:00:00:00"] {
            assert_eq!(lookup_brand(mac).or(lookup_other_brand(mac)), None, "{mac}");
        }
    }

    #[test]
    fn every_prefix_is_well_formed_and_has_one_brand() {
        let mut seen = std::collections::HashSet::new();
        for oui in CAMERA_OUIS
            .iter()
            .chain(OTHER_OUIS)
            .flat_map(|(_, ouis)| ouis.iter())
        {
            let well_formed = oui.len() == 8
                && oui.split(':').count() == 3
                && oui
                    .chars()
                    .all(|c| matches!(c, '0'..='9' | 'A'..='F' | ':'));
            assert!(well_formed, "{oui}");
            assert!(seen.insert(oui), "{oui} staat er twee keer in");
        }
    }

    #[test]
    fn unknown_or_too_short_is_none() {
        assert_eq!(lookup_brand("AB:CD:EF:00:00:00"), None);
        assert_eq!(lookup_brand("44:19"), None);
        assert_eq!(lookup_other_brand(""), None);
    }
}
