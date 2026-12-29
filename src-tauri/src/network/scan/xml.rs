//! Een waarde uit het XML-antwoord van een apparaat halen.

/// De tekst van het eerste element `<tag>` of `<prefix:tag>`. De prefix (`d:`, `wsdd:`,
/// `tns:`, ...) verschilt per fabrikant.
pub fn text_of(xml: &str, tag: &str) -> Option<String> {
    let mut search_from = 0usize;
    while let Some(rel) = xml[search_from..].find(&format!("{tag}>")) {
        let content = search_from + rel + tag.len() + 1;
        search_from = content;
        let Some(open) = xml[..content].rfind('<') else {
            continue;
        };
        let name = &xml[open + 1..content - 1];
        let local = name.rsplit(':').next().unwrap_or(name);
        // Een '/' vooraan is een sluitende tag.
        if local == tag && !name.starts_with('/') {
            let end = xml[content..].find(&format!("</{name}>"))? + content;
            return Some(xml[content..end].trim().to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_prefix_and_closing_tags() {
        let xml = "<a:Env><b:XAddrs>http://1.2.3.4/x</b:XAddrs></a:Env>";
        assert_eq!(text_of(xml, "XAddrs").as_deref(), Some("http://1.2.3.4/x"));
        assert_eq!(text_of("<X></X>", "XAddrs"), None);
        assert_eq!(text_of("</MAC><DeviceMAC>a</DeviceMAC><MAC> b </MAC>", "MAC").as_deref(), Some("b"));
        assert_eq!(text_of("MAC><MAC>b", "MAC"), None);
    }

    #[test]
    fn broken_answers_never_stop_the_program() {
        for broken in crate::util::mangled(b"<a:Env><b:MAC>50-E5</b:MAC></a:Env>") {
            let _ = text_of(&String::from_utf8_lossy(&broken), "MAC");
        }
    }
}
