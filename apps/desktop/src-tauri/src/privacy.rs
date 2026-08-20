use std::path::Path;

pub fn redact_for_log(message: &str) -> String {
    let mut words = Vec::new();
    for word in message.split_whitespace() {
        if word.to_ascii_lowercase().starts_with("magnet:?") {
            words.push("[redacted-magnet]".to_owned());
        } else if Path::new(word.trim_matches(['\'', '"', ',', ';', '(', ')'])).is_absolute() {
            words.push("[redacted-path]".to_owned());
        } else if let Some((base, _)) = word.split_once('?')
            && (base.starts_with("http://") || base.starts_with("https://"))
        {
            words.push(format!("{base}?[redacted-query]"));
        } else {
            words.push(word.to_owned());
        }
    }
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::redact_for_log;

    #[test]
    fn redacts_magnet_links_case_insensitively() {
        let output = redact_for_log("failed MAGNET:?xt=urn:btih:secret");
        assert_eq!(output, "failed [redacted-magnet]");
    }

    #[test]
    fn redacts_absolute_paths_even_when_quoted() {
        let output = redact_for_log(r#"cannot open "C:\Users\Alice\private.torrent""#);
        assert_eq!(output, "cannot open [redacted-path]");
    }

    #[test]
    fn redacts_http_query_strings_but_keeps_the_endpoint() {
        let output = redact_for_log("tracker https://example.test/announce?passkey=secret failed");
        assert_eq!(
            output,
            "tracker https://example.test/announce?[redacted-query] failed"
        );
    }

    #[test]
    fn keeps_urls_without_queries() {
        assert_eq!(
            redact_for_log("tracker https://example.test/announce failed"),
            "tracker https://example.test/announce failed"
        );
    }

    #[test]
    fn keeps_ordinary_diagnostic_text() {
        assert_eq!(
            redact_for_log("download engine stopped cleanly"),
            "download engine stopped cleanly"
        );
    }
}
