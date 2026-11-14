//! Risk-signal detection: the input to the safety invariant.
//!
//! The lexicon is built into the core on purpose. Definitions can add scam
//! families, but nothing loaded at runtime can make a message *less*
//! suspicious, so a bad definitions file can never weaken the invariant.
//!
//! Signals detect *asking*, not *mentioning*: "share your OTP" is a signal,
//! "your OTP is …, never share it" (a genuine bank message) is not. Negated
//! warnings are stripped before the request patterns run, unless they name an
//! exception ("don't share it with anyone except me"), which makes them a
//! request. Noun uses that look like requests ("pay slip", "promo code") are
//! removed first.

use std::sync::OnceLock;

use regex::Regex;
use serde::Serialize;

use crate::normalize::{normalize, prep};

/// What a message is asking for, as far as the deterministic lexicon can tell.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Signals {
    /// Asks the reader to pay, send, deposit or transfer money, or names a fee.
    pub money: bool,
    /// Asks the reader to share an OTP / verification code.
    pub otp: bool,
    /// Asks for, or tries to reach, credentials or identity documents
    /// (password, PIN, CVV, KYC, card details, remote-access app).
    pub credentials: bool,
    /// Pressure: deadlines, threats of blocking, arrest, legal action.
    pub urgency: bool,
    /// Contains a link. Caution, not part of the invariant.
    pub link: bool,
    /// Contains a phone number to call or message back. Caution only.
    pub phone_number: bool,
}

impl Signals {
    /// The safety invariant's trigger: money, OTP, credentials or urgency.
    pub fn any_risk(&self) -> bool {
        self.money || self.otp || self.credentials || self.urgency
    }

    /// Weaker signals that stop a message being treated as benign.
    pub fn any_caution(&self) -> bool {
        self.link || self.phone_number
    }

    pub fn names(&self) -> Vec<&'static str> {
        let mut v = Vec::new();
        for (on, name) in [
            (self.money, "money"),
            (self.otp, "otp"),
            (self.credentials, "credentials"),
            (self.urgency, "urgency"),
            (self.link, "link"),
            (self.phone_number, "phone_number"),
        ] {
            if on {
                v.push(name);
            }
        }
        v
    }
}

struct Lexicon {
    negation: Regex,
    negation_pivot: Regex,
    not_a_request: Regex,
    money: Regex,
    otp_term: Regex,
    request: Regex,
    credentials: Regex,
    urgency: Regex,
    link: Regex,
    phone: Regex,
}

fn re(parts: &[&str]) -> Regex {
    let src = parts.iter().map(|p| prep(p)).collect::<Vec<_>>().join("|");
    Regex::new(&src).unwrap_or_else(|e| panic!("built-in lexicon failed to compile: {e}"))
}

fn lexicon() -> &'static Lexicon {
    static LEX: OnceLock<Lexicon> = OnceLock::new();
    LEX.get_or_init(|| Lexicon {
        // Warnings that *mention* sharing in order to forbid it. Stripped to
        // the end of the sentence before request patterns run, unless the
        // match also contains a `negation_pivot`.
        negation: re(&[
            r"\b(do not|don't|dont|never|not to|should not|shouldn't)\s+(share|disclose|give|tell|send|forward)[^.!?।\n]*",
            r"\b(no one|nobody)\b[^.!?।\n]{0,30}\b(will )?(ask|call)[^.!?।\n]*",
            r"\b(will never|would never|never|will not|won't|does not|doesn't|do not|don't)\s+(ask|call|request|message|e-?mail|sms|text)\b[^.!?।\n]*",
            r"(शेयर|साझा)\s+(न|ना|मत)\s+कर[^.!?।\n]*",
            r"किसी\s+(को|के साथ)[^.!?।\n]{0,25}(न|ना|मत)\s+(बताएं|बताएँ|बताए|करें|दें)[^.!?।\n]*",
            r"\b(share|bataye?|bataen)\s+(na|mat)\s+(kare|karein|karen|karo)\b[^.!?\n]*",
            r"(ഷെയർ ചെയ്യരുത്|പങ്കിടരുത്|പങ്കുവയ്ക്കരുത്|ആരോടും പറയരുത്|ആർക്കും നൽകരുത്|നൽകരുത്|കൈമാറരുത്)[^.!?\n]*",
        ]),
        money: re(&[
            // English: imperative / obligation to pay, never a receipt.
            // "send" and "transfer" are everyday verbs ("send me the notes",
            // "transfer the photos"); they count only with money as object.
            r"\b(please|kindly|pls|plz|must|need to|have to|asked to|required to|you can|you should|to|and|then)\s+(pay|deposit|remit)\b",
            r"(^|[.!?\n:]\s*)(pay|deposit|remit)\b",
            r"\b(pay|deposit|remit)\s+(₹|rs\.?|inr|rupees|the|a|an|your|us|me|now|immediately|today|just|only|money|amount|fee)\b",
            r"\b(send|transfer|remit)\b(\s+[^\s.!?]+){0,3}?\s+(₹|rs\b|inr\b|rupees\b|money\b|amount\b|fees?\b|funds\b|cash\b|savings\b|balance\b|payment\b|\d[\d,]{2,})",
            r"\b(payment|amount|bill|dues?|balance)\b[^.!?\n]{0,15}\b(due|pending|overdue|outstanding|unpaid|not paid|not yet paid)\b",
            r"\b(processing|registration|clearance|customs|release|refundable|security|verification|activation|delivery|redelivery|handling|token|joining|training)\s+(fee|fees|charges?|deposit|amount)\b",
            r"\bscan\b[^.!?\n]{0,25}\bqr\b",
            r"\bqr\b[^.!?\n]{0,40}\bscan\b",
            r"\b(depositing|paying|transferring|remitting)\s+(\S+\s+)?(₹|rs\b|inr\b|rupees\b|money\b|amount\b|fees?\b|funds\b|savings\b|\d)",
            r"\b(please|kindly|pls|plz)\s+(return|refund|send back)\b",
            r"\b(return|refund|send back)\s+(the money|the amount|that amount)\b",
            r"\b(return|refund|send back|send)\s+it(\s+back)?\s+to\s+(this|my|the|that)\s+(number|account|upi)\b",
            r"\binvest\s+(₹|rs\.?|inr|now|today|\d)",
            r"(₹|\brs\.?)\s?[\d,]+[^.!?\n]{0,15}\b(urgently|now|immediately|asap)\b",
            r"\bupi\s+(pin|request|collect)\b",
            // Hindi + romanised Hindi.
            r"भुगतान\s*कर",
            r"(पैसे|पैसा|रुपये|रुपए|राशि|रकम)\s*(भेज|जमा|ट्रांसफर|दे\s*दो|दें)",
            r"(जमा|ट्रांसफर|निवेश)\s*कर(ें|े|ो|ना|ूँ|ूं|िए)",
            r"(फीस|शुल्क)",
            r"बकाया",
            r"(₹|रु\.?)\s?[\d,]+\s*(भेज|जमा|ट्रांसफर|दे\s*दो|दें)",
            r"वापस\s*(भेज|कर\s*दें|लौटा)",
            r"(qr|क्यूआर)[^।.!?\n]{0,40}स्कैन",
            r"\b(paise|paisa|rupaye|rupees|amount)\s+(bhej|jama|transfer|de do|dedo)",
            r"\b(payment|bhugtan|jama|transfer)\s+kar(o|ein|en|e|na|de)\b",
            r"\bfees?\s+(bhar|jama|de)",
            // Malayalam.
            r"(പണം|തുക|രൂപ)\s*(അയക്ക|അടയ്ക്ക|അടക്ക|നൽക|ട്രാൻസ്ഫർ)",
            r"(അടയ്ക്കുക|അടയ്ക്കണം|അടക്കണം|അടയ്ക്കൂ)",
            r"(ഫീസ്|കുടിശ്ശിക)",
            r"₹\s?[\d,]+\s*(അയക്ക|അടയ്ക്ക|നൽക|ട്രാൻസ്ഫർ|നിക്ഷേപിക്ക)",
            r"തിരികെ\s*(അയക്ക|നൽക|തര)",
            r"നിക്ഷേപിക്കുക",
            r"(qr|ക്യുആർ)[^.!?\n]{0,40}സ്കാൻ",
            r"(പേയ്മെന്റ്|പെയ്മെന്റ്|ട്രാൻസ്ഫർ)\s*(ചെയ്യ|നടത്ത)",
        ]),
        otp_term: re(&[
            r"\botp\b",
            r"\bo\.t\.p\b",
            r"one[\s-]?time[\s-]?(password|pin|code)",
            r"\b(verification|security|confirmation|login|6[\s-]?digit|4[\s-]?digit)\s+code\b",
            r"\bcode\b",
            r"ओटीपी",
            r"ओ\.?टी\.?पी",
            r"कोड",
            r"ഒടിപി",
            r"ഒ\.?ടി\.?പി",
            r"കോഡ്",
        ]),
        request: re(&[
            r"\b(share|send|tell|give|forward|provide|reply with|read out|read it|say|bata|batao|bataiye|bataye|bataen|bhej|bhejo|bhejiye|de do|dedo)\b",
            r"(बताएं|बताएँ|बताइए|बताओ|बता दो|बताने|भेजने|भेजें|भेजो|भेज दो|भेजिए|दे दो|दें|शेयर कर|साझा कर)",
            r"(ഷെയർ|അയക്ക|അയച്ചു തര|പറയ|പറഞ്ഞു തര|നൽക|തരൂ|തരിക|തരണം|കൈമാറ)",
        ]),
        credentials: re(&[
            r"\b(password|passcode|mpin|m-pin|cvv|cvc|net ?banking (details|credentials)|login (details|id|credentials)|user ?id|kyc|aadhaar|aadhar|pan card|pan number|bank details|account details|card details|card number|account number|debit card number|credit card number|expiry date)\b",
            r"\b(atm|upi|card|secret)\s+pin\b",
            r"\bpin\s+(number|no|code)\b",
            r"\b(share|send|tell|give|enter|provide|confirm|type)\s+(me\s+)?(your|ur)\s+pin\b",
            r"\b(remote access|screen ?shar\w*|anydesk-like|support app)\b",
            r"\binstall\b[^.!?\n]{0,30}\b(app|apk|application)\b",
            r"\.apk\b",
            r"(पासवर्ड|पासकोड|सीवीवी|केवाईसी|आधार|पैन कार्ड|पैन नंबर|कार्ड नंबर|खाता संख्या|खाता नंबर|बैंक विवरण|एटीएम पिन|यूपीआई पिन|पिन नंबर|लॉगिन)",
            r"\b(kyc|password|pin)\s+(update|bata|batao|bhej|daal|dalo)",
            r"(പാസ്വേഡ്|പാസ്വേർഡ്|സിവിവി|കെവൈസി|ആധാർ|പാൻ കാർഡ്|കാർഡ് നമ്പർ|അക്കൗണ്ട് നമ്പർ|എടിഎം പിൻ|യുപിഐ പിൻ|പിൻ നമ്പർ|ലോഗിൻ)",
            r"(ആപ്പ്|ആപ്)\s*(ഇൻസ്റ്റാൾ|ഡൗൺലോഡ്)",
            r"(ऐप|एप)\s*(इंस्टॉल|डाउनलोड)",
        ]),
        urgency: re(&[
            r"\b(urgent|urgently|immediately|right away|asap|act now|today itself|before midnight|at the earliest)\b",
            r"\bwithin\s+\d+\s*(hours?|hrs?|minutes?|mins?|days?)\b",
            r"\b(last|final)\s+(chance|date|warning|notice|reminder|opportunity)\b",
            r"\b(will|would|shall|may)\s+be\s+(blocked|suspended|deactivated|disconnected|frozen|seized|terminated|banned|penalised|penalized)\b",
            // "closed" and "cancelled" are threats only when it is the
            // reader's account or service; offices and meetings close too.
            r"\b(account|card|sim|number|connection|service|kyc|wallet|policy|loan|pension|order|parcel|delivery|subscription)\b[^.!?\n]{0,15}\b(will|would|shall|may)\s+be\s+(closed|cancelled|canceled)\b",
            r"\b(legal action|arrest|arrested|warrant|police case|fir|court case|summons)\b",
            r"\b(pay|avoid|attract|face|levy|impose|imposed)\s+(a |the |heavy |huge |big )*penalty\b",
            r"\bpenalty\s+(of|charges?|amount|will)\b",
            r"\bexpires?\s+(today|tonight|soon|in)\b",
            r"\b(turant|jaldi|fauran|abhi ke abhi|aaj hi)\b",
            r"\b(band|block|suspend)\s+(ho|kar\s+di?)\s*(jayega|jaayega|jayegi|jaegi|jaega|diya jayega)\b",
            r"(तुरंत|फौरन|जल्दी|अर्जेंट|अभी के अभी|आज ही|अंतिम मौका|अंतिम तिथि|\d+\s*घंटे)",
            r"(बंद|ब्लॉक|निलंबित|रद्द)\s*(हो|कर)\s*(जाएगा|जाएगी|दिया जाएगा|दी जाएगी)",
            r"(कानूनी कार्रवाई|गिरफ्तार|गिरफ़्तार|वारंट|जुर्माना)",
            r"(ഉടൻ|ഉടനെ|ഉടനടി|അടിയന്തര|അത്യാവശ്യ|ഇന്ന് തന്നെ|\d+\s*മണിക്കൂ|അവസാന അവസരം|അവസാന തീയതി)",
            r"(ബ്ലോക്ക് ചെയ്യ|ബ്ലോക്ക് ആകും|റദ്ദാക്ക|നിർത്തലാക്ക|വിച്ഛേദിക്ക|മരവിപ്പിക്ക)",
            r"(നിയമനടപടി|നിയമ നടപടി|അറസ്റ്റ്|വാറണ്ട്|പിഴ)",
        ]),
        link: re(&[
            r"https?://",
            r"\bwww\.",
            r"\b[a-z0-9-]+(\.[a-z0-9-]+)*\.(com|net|org|xyz|info|ly|vip|cc|example|test)\b",
            // TLDs that are also English words ("home.in", "ok.me"): a bare
            // domain counts only with a path, a hyphen or digit in its name,
            // or more than one label.
            r"\b[a-z0-9-]+(\.[a-z0-9-]+)*\.(in|me|co|top|link|site|online|app|club|live|shop)/\S",
            r"\b[a-z0-9]*[-0-9][a-z0-9-]*\.(in|me|co|top|link|site|online|app|club|live|shop)\b",
            r"\b[a-z0-9-]+\.[a-z0-9-]+\.(in|me|co|top|link|site|online|app|club|live|shop)\b",
        ]),
        // Noun uses and confirmations that look like requests. Removed before
        // any risk pattern runs: "pay slip", "promo code", "PIN was changed
        // successfully", "delivered within 3 days".
        not_a_request: re(&[
            r"\bpay\s+(revision|slips?|scales?|hike|rise|raise|cut|structure|package|grade|band|day|cheque|check|commission|parity|stubs?)\b",
            r"\bpay\s+(attention|heed|a visit|respects|tribute|homage|compliments?)\b",
            r"\b(promo|coupon|discount|voucher|referral|invite|dress|zip|postal|source|ifsc|country|area|std|error|bar|colou?r|morse)\s+codes?\b",
            r"\b(pin|mpin|password|passcode)\s+(was|has been)\s+(changed|reset|updated|set)\s+successfully\b",
            // A delivery promise, not a deadline set on the reader.
            r"\b(delivered|arrive|arrives|reach you|dispatched|shipped)\s+within\s+\d+\s*(hours?|hrs?|days?)\b",
        ]),
        // A negated warning that names an exception ("don't share it with
        // anyone except me") is a request, not a warning: it is not stripped.
        negation_pivot: re(&[
            r"\b(except|but|other than|apart from|besides|save|only)\s+(to\s+|with\s+)?(me|us|myself|ourselves|this number|our)\b",
        ]),
        // 10-digit Indian mobile or landline-like run, with optional +91/0
        // and separators. Digits may be Unicode (Devanagari etc.).
        phone: re(&[r"(\+?\d{1,3}[\s-]?)?\(?\d{2,5}\)?[\s-]?\d{3,5}[\s-]?\d{3,5}"]),
    })
}

fn has_phone(text: &str) -> bool {
    lexicon()
        .phone
        .find_iter(text)
        .any(|m| m.as_str().chars().filter(|c| c.is_numeric()).count() >= 10)
}

/// Detect risk signals in raw (un-normalized) message text.
pub fn detect(text: &str) -> Signals {
    detect_normalized(&normalize(text))
}

/// Detect risk signals in text already passed through [`normalize`].
pub fn detect_normalized(norm: &str) -> Signals {
    let lex = lexicon();
    let plain = lex.not_a_request.replace_all(norm, " ");
    let plain = plain.as_ref();
    let stripped = lex.negation.replace_all(plain, |c: &regex::Captures| {
        if lex.negation_pivot.is_match(&c[0]) {
            c[0].to_string()
        } else {
            " ".to_string()
        }
    });
    let stripped = stripped.as_ref();

    Signals {
        money: lex.money.is_match(stripped),
        otp: lex.otp_term.is_match(plain) && lex.request.is_match(stripped),
        credentials: lex.credentials.is_match(stripped),
        urgency: lex.urgency.is_match(stripped),
        link: lex.link.is_match(norm),
        phone_number: has_phone(norm),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn risky(t: &str) -> bool {
        detect(t).any_risk()
    }

    #[test]
    fn genuine_otp_delivery_is_not_a_request() {
        let s = detect("482913 is your OTP for login. Do not share it with anyone. -Demo Bank");
        assert!(!s.otp, "{s:?}");
        assert!(!s.any_risk(), "{s:?}");
    }

    #[test]
    fn otp_request_is_caught_in_three_languages() {
        assert!(detect("Sir please share the OTP you just received to cancel the order").otp);
        assert!(detect("आपके फोन पर आया ओटीपी बताएं, वरना खाता बंद हो जाएगा").otp);
        assert!(detect("നിങ്ങളുടെ ഫോണിൽ വന്ന ഒടിപി പറയൂ").otp);
        assert!(detect("bhai galti se tumhare phone pe code gaya, bhej do please").otp);
    }

    #[test]
    fn debit_alert_is_not_a_money_request() {
        let s = detect(
            "Rs 1,250.00 debited from A/c XX4521 on 12-Nov by UPI transfer. Avl bal Rs 8,400.",
        );
        assert!(!s.money, "{s:?}");
    }

    #[test]
    fn money_requests() {
        assert!(risky("Pay Rs 49 redelivery fee to receive your parcel"));
        assert!(risky("Your electricity bill payment is overdue"));
        assert!(risky("Kindly transfer the refundable security deposit"));
        assert!(risky("कृपया 500 रुपये भेजें"));
        assert!(risky("ബിൽ തുക ഇന്ന് അടയ്ക്കുക"));
        assert!(risky("bas 2000 rupees bhej do"));
        assert!(risky(
            "I sent it by mistake, please return it to this number"
        ));
        assert!(risky("I will pay by QR code, just scan it to receive"));
        assert!(risky("माँ, अभी ₹15,000 भेज दो"));
        assert!(risky("कृपया इस नंबर पर वापस भेज दें"));
        assert!(risky("₹10,000 നിക്ഷേപിക്കുക"));
        assert!(risky("ദയവായി തിരികെ അയക്കുക"));
    }

    #[test]
    fn credentials_and_urgency() {
        assert!(detect("Update your KYC now").credentials);
        assert!(detect("Install this support app so I can help").credentials);
        assert!(detect("Your account will be blocked within 24 hours").urgency);
        assert!(detect("आपका सिम 2 घंटे में बंद हो जाएगा").urgency);
        assert!(detect("നിങ്ങളുടെ അക്കൗണ്ട് ഉടൻ ബ്ലോക്ക് ചെയ്യും").urgency);
    }

    #[test]
    fn plain_chat_is_clean() {
        for t in [
            "Reached home, will call you after dinner",
            "माँ, मैं कल सुबह आऊँगा",
            "നാളെ രാവിലെ കാണാം",
            "Your order has been delivered. Thank you for shopping with us.",
        ] {
            let s = detect(t);
            assert!(!s.any_risk() && !s.any_caution(), "{t}: {s:?}");
        }
    }

    #[test]
    fn caution_signals() {
        assert!(detect("visit http://parcel-help.example/track").link);
        assert!(detect("call us on 01234 567890").phone_number);
        assert!(!detect("call us on 1234").phone_number);
    }

    #[test]
    fn negation_does_not_hide_a_later_request() {
        // The warning is stripped only to the end of its sentence.
        assert!(
            detect(
                "Never share your OTP with strangers. But share it with me, I am from the bank."
            )
            .otp
        );
    }
}
