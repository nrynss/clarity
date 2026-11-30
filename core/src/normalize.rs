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

/// Unicode 16 general category `Cf` (format characters). Kept as ranges so
/// the signal pass needs neither a second Unicode data dependency nor a regex
/// allocation for every message.
fn is_format_character(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{0600}'..='\u{0605}'
            | '\u{061C}'
            | '\u{06DD}'
            | '\u{070F}'
            | '\u{0890}'..='\u{0891}'
            | '\u{08E2}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{110BD}'
            | '\u{110CD}'
            | '\u{13430}'..='\u{1343F}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0001}'
            | '\u{E0020}'..='\u{E007F}'
    )
}

/// Fullwidth ASCII forms have the same visual shape as their ASCII
/// counterparts. Only that block is folded: this is not NFKC and does not
/// turn ligatures, mathematical alphabets or look-alike letters into ASCII.
fn signal_compat_char(c: char) -> char {
    match c {
        '\u{3000}' => ' ',
        '\u{FF01}'..='\u{FF5E}' => {
            char::from_u32(c as u32 - 0xFEE0).expect("fullwidth ASCII maps into ASCII")
        }
        _ => c,
    }
}

/// Whether a signal-only reading can differ from the canonical fold. Ordinary
/// text avoids the extra lexicon pass entirely.
pub(crate) fn needs_signal_fold(s: &str) -> bool {
    s.chars()
        .any(|c| is_format_character(c) || matches!(c, '\u{3000}' | '\u{FF01}'..='\u{FF5E}'))
}

/// Remove Unicode format characters and fold fullwidth ASCII without changing
/// case, whitespace or OCR digits. The signal matcher applies this to an
/// already-normalized reading, including the engine's `1`-as-`l` reading.
pub(crate) fn signal_forms(s: &str) -> String {
    s.chars()
        .filter(|c| !is_format_character(*c))
        .map(signal_compat_char)
        .collect()
}

/// A signal-only reading: remove every Unicode format character (`Cf`) and
/// fold fullwidth ASCII before the usual lowercase and OCR pass. The canonical
/// [`normalize`] output is unchanged, so brands, definitions and corpus dedup
/// keys keep their pinned contract.
pub(crate) fn normalize_signal(s: &str) -> String {
    fold(&signal_forms(s), 'i')
}

/// The same signal-only reading with the ambiguous `1` folded as `l`, for the
/// engine's union with the canonical `1`-as-`i` pass.
pub(crate) fn normalize_signal_l(s: &str) -> String {
    fold(&signal_forms(s), 'l')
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

    #[test]
    fn the_signal_reading_strips_cf_and_folds_fullwidth_ascii() {
        assert_eq!(
            normalize_signal("Sh\u{200E}are y\u{2066}our O\u{180E}TP"),
            "share your otp"
        );
        assert_eq!(
            normalize_signal("ｐａｙ Rs 500 ｉｍｍｅｄｉａｔｅｌｙ"),
            "pay rs 500 immediately"
        );
        assert_eq!(normalize_signal("ＰＡＹ　ＲＳ　５００"), "pay rs 500");
        assert_eq!(normalize_signal_l("ｗｉ１ｌ"), "will");
    }

    #[test]
    fn signal_only_folds_leave_the_canonical_output_pinned() {
        assert_eq!(normalize("ＳＨＡＲＥ"), "ｓｈａｒｅ");
        assert_eq!(normalize("p\u{200E}ay"), "p\u{200E}ay");
        // No broad compatibility or confusables mapping: a ligature and a
        // Cyrillic look-alike stay exactly as the canonical fold writes them.
        assert_eq!(normalize_signal("ﬁle"), normalize("ﬁle"));
        let cyrillic = "p\u{0430}y";
        assert_eq!(normalize_signal(cyrillic), normalize(cyrillic));
    }
}
