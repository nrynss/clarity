use unicode_normalization::UnicodeNormalization;

/// Invisible characters that scammers (and some keyboards) insert to break
/// naive matching. ZWNJ/ZWJ also appear legitimately in Malayalam and Hindi
/// spellings, so both the text and every pattern are stripped the same way.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}' | '\u{00AD}'
    )
}

/// NFC + strip invisible characters. Case and whitespace untouched, so it is
/// safe to apply to regex source as well as text.
pub fn prep(s: &str) -> String {
    s.nfc()
        .filter(|c| !is_invisible(*c))
        .map(|c| match c {
            '\u{2018}' | '\u{2019}' | '\u{02BC}' => '\'',
            '\u{201C}' | '\u{201D}' => '"',
            other => other,
        })
        .collect()
}

/// Canonical form of message text for matching: [`prep`], lowercase,
/// whitespace collapsed to single spaces.
pub fn normalize(s: &str) -> String {
    prep(s)
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lowercases_and_collapses_whitespace() {
        assert_eq!(
            normalize("  Your  ACCOUNT\n\tis\u{00A0}blocked "),
            "your account is blocked"
        );
    }

    #[test]
    fn strips_zero_width_and_soft_hyphen() {
        assert_eq!(normalize("O\u{200B}T\u{00AD}P"), "otp");
        // Malayalam "password" written with and without ZWNJ normalizes the same.
        assert_eq!(normalize("പാസ്\u{200C}വേഡ്"), normalize("പാസ്വേഡ്"));
    }

    #[test]
    fn curly_quotes_become_ascii() {
        assert_eq!(normalize("Don\u{2019}t"), "don't");
    }
}
