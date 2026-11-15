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

/// OCR noise from screenshots and deliberate obfuscation write digits
/// inside words ("acc0unt", "t0day", "BL0CKED", "cred1ted"). A digit that
/// sits between two ASCII letters is read as the letter it stands for. A
/// digit at a word edge or next to another digit or punctuation is a real
/// digit, so amounts, phone numbers, masked accounts and OTP codes are
/// never rewritten.
///
/// `1` is the one ambiguous digit: a screenshot confuses it with both `i`
/// ("cred1ted") and `l` ("detai1s"). No single reading can recover both, so
/// `one` says what a `1` between two letters reads as on this pass: `i` for
/// the canonical fold ([`normalize`]) and `l` for the second reading
/// ([`normalize_l`]), which the engine runs beside the canonical one and
/// unions the risk signals over. Every other digit reads the same on both
/// passes, and the both-sides rule does not change either, so the two
/// readings differ only inside words, on the `1`s a screenshot could have
/// drawn for either letter.
fn digit_as_letter(prev: char, digit: char, next: char, one: char) -> Option<char> {
    if !prev.is_ascii_alphabetic() || !next.is_ascii_alphabetic() {
        return None;
    }
    Some(match digit {
        '0' => 'o',
        '1' => one,
        '3' => 'e',
        '4' => 'a',
        '5' => 's',
        '7' => 't',
        '8' => 'b',
        _ => return None,
    })
}

/// Canonical form of message text for matching: [`prep`], lowercase,
/// digits inside words read as the letters they stand for, whitespace
/// collapsed to single spaces.
///
/// The `1`-between-letters fold keeps its single `i` reading: dropping it
/// would hide genuine 1-for-i noise ("cred1ted"), and this one output is a
/// pinned contract shared with brands matching and the corpus dedup keys,
/// so its shape does not change. A 1-for-l misread therefore reaches this
/// output as an extra `i` where the word has its `l` ("detai1s" reads as
/// "detaiis"); the engine recovers the other reading on top of it — see
/// `normalize_l` and `engine::assess`.
pub fn normalize(s: &str) -> String {
    fold(s, 'i')
}

/// The second reading of the ambiguous `1`: exactly the same fold as
/// [`normalize`] — same table, same both-sides-letters rule, same prep —
/// but a `1` between two letters reads as `l`, the other shape a screenshot
/// draws for it ("detai1s" reads "details", "b1ocked" reads "blocked",
/// "cred1ted" reads the non-word "credlted"). Only the engine's risk-signal
/// pass consumes it ([`crate::engine`]): brands matching, definitions and
/// the corpus dedup keys keep reading [`normalize`]'s single output.
///
/// The rule is unchanged, so the readings differ only on a `1` that has a
/// letter on each side. A digit at a word edge or next to another digit is
/// real in both readings: amounts ("Rs 100"), masked accounts and OTP codes
/// read identically, and word-initial forms ("1ogin") stay out of reach of
/// both.
pub(crate) fn normalize_l(s: &str) -> String {
    fold(s, 'l')
}

fn fold(s: &str, one: char) -> String {
    let lowered = prep(s).to_lowercase();
    let chars: Vec<char> = lowered.chars().collect();
    let mut mapped = String::with_capacity(lowered.len());
    for (i, &c) in chars.iter().enumerate() {
        if c.is_ascii_digit() && i > 0 {
            let prev = chars[i - 1];
            let next = chars.get(i + 1).copied().unwrap_or(' ');
            if let Some(letter) = digit_as_letter(prev, c, next, one) {
                mapped.push(letter);
                continue;
            }
        }
        mapped.push(c);
    }
    mapped.split_whitespace().collect::<Vec<_>>().join(" ")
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

    #[test]
    fn reads_digits_inside_words_as_letters() {
        assert_eq!(normalize("acc0unt"), "account");
        assert_eq!(normalize("BL0CKED"), "blocked");
        assert_eq!(normalize("t0day"), "today");
        assert_eq!(normalize("Y0ur p0ints w0rth"), "your points worth");
        assert_eq!(normalize("cred1ted"), "credited");
        assert_eq!(normalize("s3curity"), "security");
    }

    #[test]
    fn one_is_ambiguous_and_keeps_the_i_reading() {
        // The same digit shape carries both origins: an 'i' misread as 1
        // ("cred1ted") and an 'l' misread as 1 ("detai1s"). The fold cannot
        // tell them apart and keeps the i reading for both, so the l-shaped
        // residue ("detaiis") reaches the matcher as an extra i, not as the
        // digit and not as an l. The credential branch of the signal lexicon
        // reads that residue; the fold itself must stay single-reading.
        assert_eq!(normalize("cred1ted"), "credited");
        assert_eq!(normalize("detai1s"), "detaiis");
    }

    #[test]
    fn real_digits_are_never_rewritten() {
        // A digit needs a letter on both sides; anything else stays.
        assert_eq!(normalize("Rs 3,250"), "rs 3,250");
        assert_eq!(normalize("482913 is your OTP"), "482913 is your otp");
        assert_eq!(normalize("A/c XX4521"), "a/c xx4521");
        assert_eq!(normalize("call 01234 567890"), "call 01234 567890");
        assert_eq!(normalize("2nd floor"), "2nd floor");
        assert_eq!(normalize("match at 7 pm"), "match at 7 pm");
        // OCR noise in a genuine alert: only the digit inside a word moves.
        assert_eq!(
            normalize("Rs 3,600.00 cred1ted to A/c XX452l"),
            "rs 3,600.00 credited to a/c xx452l"
        );
    }

    #[test]
    fn the_second_reading_folds_one_as_l() {
        // The engine's second reading: the same rule, only `1` reads `l`.
        assert_eq!(normalize_l("detai1s"), "details");
        assert_eq!(normalize_l("a1ert"), "alert");
        assert_eq!(normalize_l("b1ocked"), "blocked");
        assert_eq!(normalize_l("p1ease"), "please");
        // The both-sides rule is unchanged, so word edges, digit neighbours
        // and punctuation keep the digit real in both readings.
        assert_eq!(normalize_l("bi11"), "bi11");
        assert_eq!(normalize_l("1ogin"), "1ogin");
        assert_eq!(normalize_l("Rs 100"), "rs 100");
        assert_eq!(normalize_l("A/c XX4521"), "a/c xx4521");
        assert_eq!(normalize_l("482913 is your OTP"), "482913 is your otp");
        // Every other digit reads as before on both passes.
        assert_eq!(normalize_l("acc0unt"), "account");
        assert_eq!(normalize_l("s3curity"), "security");
        // And the canonical reading is exactly what it was.
        assert_eq!(normalize("detai1s"), "detaiis");
        assert_eq!(normalize("b1ocked"), "biocked");
    }
}
