//! Risk-signal detection: the input to the safety invariant.
//!
//! The lexicon is built into the core on purpose. Definitions can add scam
//! families, but nothing loaded at runtime can make a message *less*
//! suspicious, so a bad definitions file can never weaken the invariant.
//!
//! Signals detect *asking*, not *mentioning*: "share your OTP" is a signal,
//! "your OTP is …, never share it" (a genuine bank message) is not. Negated
//! warnings are stripped before the request patterns run, unless they name an
//! exception ("don't share it with anyone except me") or continue into a
//! coordinated request ("not to tell family, and to move funds"), which makes
//! them a request. Noun uses that look like requests ("pay slip", "promo
//! code") are removed first. Text is normalized before matching, so OCR noise
//! that writes digits inside words ("acc0unt", "t0day", "BL0CKED") is read
//! as the words it stands for (see [`normalize`]).
//!
//! `1` is the one digit the fold cannot settle: one reading turns it into
//! `i` ("cred1ted"), the other into `l` ("detai1s"). [`normalize`] keeps the
//! single canonical `i` output. The signal path unions that reading with a
//! line-safe reading, a format-character/fullwidth-ASCII reading and the
//! engine's `1`-as-`l` reading. A 1-for-l misread ("bank detai1s" →
//! "details"), a request on the next line, or a word split by an invisible
//! format character therefore reaches the patterns under its own reading;
//! [`Signals::union`] can only add signals, never drop one. The credential
//! branch's details phrases also read the canonical fold's post-fold residue
//! ("detaiis" as well as "details"), which keeps a single-reading caller of
//! [`detect_normalized`] honest.

use std::sync::OnceLock;

use regex::Regex;
use serde::Serialize;

use crate::normalize::{
    needs_signal_fold, normalize, normalize_l, normalize_signal, normalize_signal_l, prep,
};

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

    /// Field-wise union of the signals found under two readings of the same
    /// text: a signal is on if either reading found it. The union is a
    /// superset of both inputs, so it can only raise suspicion — never lower
    /// it — which is the property the signal path relies on for line breaks,
    /// format characters, fullwidth ASCII and the ambiguous `1`.
    pub(crate) fn union(self, other: Signals) -> Signals {
        Signals {
            money: self.money || other.money,
            otp: self.otp || other.otp,
            credentials: self.credentials || other.credentials,
            urgency: self.urgency || other.urgency,
            link: self.link || other.link,
            phone_number: self.phone_number || other.phone_number,
        }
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
    negation_boundary: Regex,
    negation_continuation: Regex,
    negation_pivot: Regex,
    not_a_request: Regex,
    otp_canonical: Regex,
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
        // Warnings that *mention* sharing in order to forbid it. The tail is
        // bounded and stops before a semicolon. A coordinated clause inside
        // the match is re-scanned by `strip_negation`; only a suffix that is
        // risky on its own is kept, so "do not share your OTP and send it to
        // anyone" stays a warning while "… and pay Rs 500" stays an ask.
        // "Tell" is a warning only when its object is a secret: "don't tell
        // mom, send money" is a request, not a warning about disclosing a code.
        negation: re(&[
            r"\b(do not|don't|dont|never|not to|should not|shouldn't)\s+(share|disclose|give|send|forward)[^.!?।\n;]{0,160}",
            r"\b(do not|don't|dont|never|not to|should not|shouldn't)\s+tell\b[^.!?।\n;]{0,40}\b(otp|o\.t\.p|(?:verification|security|confirmation|login) code|code|pin|password|passcode|cvv|card (?:number|details)|account (?:number|details)|bank details|login details|kyc|aadhaar)\b[^.!?।\n;]{0,160}",
            r"\b(no one|nobody)\b[^.!?।\n;]{0,30}\b(will )?(ask|call)[^.!?।\n;]{0,160}",
            r"\b(will never|would never|never|will not|won't|does not|doesn't|do not|don't)\s+(ask|call|request|message|e-?mail|sms|text)\b[^.!?।\n;]{0,160}",
            r"(शेयर|साझा)\s+(न|ना|मत)\s+कर[^.!?।\n;]{0,160}",
            r"किसी\s+(को|के साथ)[^.!?।\n;]{0,25}(ओटीपी|कोड|पिन|पासवर्ड|पासकोड|सीवीवी|कार्ड नंबर|खाता नंबर|बैंक विवरण)[^.!?।\n;]{0,25}(न|ना|मत)\s+(बताएं|बताएँ|बताए)[^.!?।\n;]{0,160}",
            r"किसी\s+(को|के साथ)[^.!?।\n;]{0,25}(न|ना|मत)\s+(बताएं|बताएँ|बताए)[^.!?।\n;]{0,25}(ओटीपी|कोड|पिन|पासवर्ड|पासकोड|सीवीवी|कार्ड नंबर|खाता नंबर|बैंक विवरण)[^.!?।\n;]{0,160}",
            r"किसी\s+(को|के साथ)[^.!?।\n;]{0,25}(न|ना|मत)\s+(करें|दें)[^.!?।\n;]{0,160}",
            r"\b(share|bataye?|bataen)\s+(na|mat)\s+(kare|karein|karen|karo)\b[^.!?\n;]{0,160}",
            r"(ഷെയർ ചെയ്യരുത്|പങ്കിടരുത്|പങ്കുവയ്ക്കരുത്|ആരോടും പറയരുത്|ആർക്കും നൽകരുത്|നൽകരുത്|കൈമാറരുത്)[^.!?\n;]{0,160}",
        ]),
        // A conjunction inside a warning can introduce a real request. The
        // suffix is kept only when it carries risk independently.
        negation_boundary: re(&[r"\b(?:and|then|but|so|और|फिर)\b"]),
        // A physical line that ends in a negation lead-in is continued by the
        // next line. That next line is not scanned as an independent request;
        // the whole-text reading sees the wrapped warning with its context.
        negation_continuation: re(&[
            r"\b(?:do not|don't|dont|never|not to|should not|shouldn't)\s*$",
            r"\b(?:will never|would never|never|will not|won't|does not|doesn't|do not|don't)\b[^.!?।\n;]*\b(?:for|to|and|or|your|the|a|an)\s*$",
        ]),
        money: re(&[
            // English: imperative / obligation to pay, never a receipt.
            // "send", "transfer" and "move" are everyday verbs ("send me the
            // notes", "transfer the photos", "move the meeting"); they count
            // only with money as the object, reached through at most three
            // function words — so a noun phrase such as "transfer of Rs 500"
            // (a receipt) is not an ask.
            r"\b(please|kindly|pls|plz|must|need to|have to|asked to|required to|you can|you should|to|and|then)\s+(pay|deposit|remit|recharge)\b",
            r"(^|[.!?\n:]\s*)(pay|deposit|remit|recharge)\b",
            r"\b(pay|deposit|remit|recharge)\s+(₹|rs\.?|inr|rupees|the|a|an|your|us|me|now|immediately|today|just|only|money|amount|fee)\b",
            r"\b(send|transfer|remit|move)\b(\s+(the|a|an|my|your|our|their|his|her|this|that|some|me|us|him|her|them|it|back|to|now|please|pls|plz|kindly|quickly|again)){0,3}\s+(₹|rs\b|inr\b|rupees\b|money\b|amount\b|fees?\b|funds\b|cash\b|savings\b|balance\b|payment\b|\d[\d,]{2,})",
            r"\b(need|needs|needed|require|requires|required)\s+(₹|rs\.?|inr\b|rupees\b)",
            r"\b(paid|paying|pays)\s+(a|an|the|your|his|her|their)\s+(duty|fee|fine|penalty|charge|deposit)s?\b",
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
        // "One time password" is an OTP delivery's name for its own code, not
        // a bare "password" credential term: canonicalised to "otp" before
        // any pattern runs.
        otp_canonical: re(&[r"one[\s-]?time[\s-]?(password|pin|code)"]),
        otp_term: re(&[
            r"\botp\b",
            r"\bo\.t\.p\b",
            r"\b(verification|security|confirmation|login|6[\s-]?digit|4[\s-]?digit)\s+code\b",
            r"\bcode\b",
            r"ओटीपी",
            r"ओ\.?टी\.?पी",
            r"कोड",
            r"ഒടിപി",
            r"ഒ\.?ടി\.?പി",
            r"കോഡ്",
        ]),
        // Third-person forms ("if he shares the OTP") describe the ask in a
        // call debrief; past participles ("sent", "shared") describe delivery
        // and stay out.
        request: re(&[
            r"\b(share|shares|send|tell|tells|give|gives|forward|forwards|provide|provides|reply with|read out|read it|say|bata|batao|bataiye|bataye|bataen|bhej|bhejo|bhejiye|de do|dedo)\b",
            r"(बताएं|बताएँ|बताइए|बताओ|बता दो|बताने|भेजने|भेजें|भेजो|भेज दो|भेजिए|दे दो|दें|शेयर कर|साझा कर)",
            r"(ഷെയർ|അയക്ക|അയച്ചു തര|പറയ|പറഞ്ഞു തര|നൽക|തരൂ|തരിക|തരണം|കൈമാറ)",
        ]),
        credentials: re(&[
            // A screenshot misreads 'l' as 1 ("bank detai1s") and the fold
            // reads that digit as 'i', so the noise reaches the patterns as
            // an extra 'i' where the word has its 'l'. The details phrases
            // read that letter as either reading: "details" and the folded
            // noise form "detaiis" both match. The fold itself stays
            // single-reading because 1 is also a genuine 'i' ("cred1ted").
            r"\b(password|passcode|mpin|m-pin|cvv|cvc|net ?banking (detai[li]s|credentials)|login (detai[li]s|id|credentials)|user ?id|kyc|aadhaar|aadhar|pan card|pan number|bank detai[li]s|account detai[li]s|card detai[li]s|card number|account number|account no|debit card number|credit card number|expiry date)\b",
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
            r"\bwithin\s+\d+\s*(hours?|hrs?|minutes?|mins?)\b",
            // "within N days" is pressure only on an action the reader must
            // take; a due date or a delivery promise is a notice, not a
            // threat.
            r"\b(pay|paying|paid|complete|submit|verify|update|link|register|reply|respond|renew|recharge|settle|clear|fail|failing|failure|expires?|kyc)\b[^.!?\n]{0,40}\bwithin\s+\d+\s*days?\b",
            // "last date" is how genuine notices write their deadlines;
            // "last chance"/"final warning" is how pressure reads.
            r"\b(last|final)\s+(chance|warning|notice|reminder|opportunity)\b",
            r"\b(will|would|shall|may)\s+be\s+(blocked|suspended|deactivated|disconnected|frozen|seized|terminated|banned|penalised|penalized)\b",
            // "will be cut" threatens the reader's service, not a cake or a
            // ribbon.
            r"\b(power|electricity|supply|connection|sim|number|service|line|water|calls?)\b[^.!?\n]{0,15}\b(will|would|shall|may)\s+be\s+cut\b",
            // "closed" and "cancelled" are threats only when it is the
            // reader's account or service; offices and meetings close too.
            r"\b(account|card|sim|number|connection|service|kyc|wallet|policy|loan|pension|order|parcel|delivery|subscription)\b[^.!?\n]{0,15}\b(will|would|shall|may)\s+be\s+(closed|cancelled|canceled)\b",
            // "arrest" needs a legal context; a heart can go into arrest too.
            r"\b(legal action|arrest warrant|under( digital)? arrest|arrested|warrant|police case|fir|court case|summons)\b",
            r"\b(pay|avoid|attract|face|levy|impose|imposed)\s+(a |the |heavy |huge |big )*penalty\b",
            r"\bpenalty\s+(of|charges?|amount|will)\b",
            r"\bexpires?\s+(today|tonight|soon)\b",
            r"\bexpires?\s+in\s+\d+\s*(hours?|hrs?|minutes?|mins?)\b",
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
            r"\b[a-z0-9-]+(\.[a-z0-9-]+)*\.(com|net|org|xyz|info|ly|vip|cc|example|test|biz|cf|cn|cyou|ga|gq|icu|io|ml|pro|ru|sbs|tk|uk)\b",
            // TLDs that are also English words ("home.in", "ok.me", "us"):
            // a bare domain counts only with a path, a hyphen or digit in its
            // name, or more than one label.
            r"\b[a-z0-9-]+(\.[a-z0-9-]+)*\.(in|me|co|top|link|site|online|app|club|live|shop|us)/\S",
            r"\b[a-z0-9]*[-0-9][a-z0-9-]*\.(in|me|co|top|link|site|online|app|club|live|shop|us)\b",
            r"\b[a-z0-9-]+\.[a-z0-9-]+\.(in|me|co|top|link|site|online|app|club|live|shop|us)\b",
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
            // A receipt, not an ask: the fee was already settled. "must be
            // paid" and "not paid" stay asks.
            r"\b(fee|fees|charge|charges|deposit|bill|amount|payment|premium|dues|penalty|fine)\b[^.!?\n]{0,30}\b(was|were|has been|have been|is|are)\s+(paid|refunded|received|credited|waived|adjusted|debited|collected)\b",
            // Preparation in person, not exfiltration: carrying a document to
            // a desk is not sending it to a stranger.
            r"\b(bring|carry)\b[^.!?\n]{0,40}\b(aadhaar|aadhar|pan card)\b",
            r"\bkeep\s+(your|the)\s+(account number|account no|card|debit card|credit card|passbook|cheque ?book)\b[^.!?\n]{0,20}\bhandy\b",
        ]),
        // A negated warning that names an exception ("don't share it with
        // anyone except me") or continues into a coordinated request ("not to
        // tell family, and to move funds") is a request, not a warning: it is
        // not stripped.
        negation_pivot: re(&[
            r"\b(except|but|other than|apart from|besides|save|only)\s+(to\s+|with\s+)?(me|us|myself|ourselves|this number|our)\b",
            r"\bbut\s+(?:for\s+verification\s+)?(?:please\s+|kindly\s+|pls\s+|plz\s+)?(share|send|move|transfer|pay|deposit|remit|give|tell|provide|forward)\b",
            r",\s*(and|then)\s+(to\s+|please\s+|kindly\s+|pls\s+)?(share|send|move|transfer|pay|deposit|remit|give|tell|provide|forward)\b",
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
///
/// The whole-text reading is unioned with independent physical-line readings
/// and a signal-only reading that removes Unicode format characters and folds
/// fullwidth ASCII. A line that continues a negation lead-in ("Do not\nshare
/// …") is not scanned independently: the whole-text reading keeps that wrap in
/// context. A line after a complete warning remains independent, so a request
/// on the next line is still seen. The union can only add signals.
pub fn detect(text: &str) -> Signals {
    detect_readings(text, &normalize(text), false)
}

/// The engine's signal input: the same context-aware readings plus both
/// foldings of the ambiguous `1` (`i` and `l`), unioned so no reading can lower
/// suspicion.
pub(crate) fn detect_unioned(text: &str, norm: &str) -> Signals {
    detect_readings(text, norm, true)
}

fn detect_readings(text: &str, norm: &str, include_l: bool) -> Signals {
    let lex = lexicon();
    let mut found = detect_normalized(norm);
    let mut continuation = false;
    if text.contains('\n') || text.contains('\r') {
        for line in text.lines() {
            if !continuation {
                let line_norm = normalize(line);
                found = found.union(detect_normalized(&line_norm));
                if needs_signal_fold(line) {
                    found = found.union(detect_normalized(&normalize_signal(line)));
                }
                if include_l {
                    found = found.union(detect_normalized(&normalize_l(line)));
                    if needs_signal_fold(line) {
                        found = found.union(detect_normalized(&normalize_signal_l(line)));
                    }
                }
            }
            continuation = lex.negation_continuation.is_match(&normalize(line));
        }
    }
    if needs_signal_fold(text) {
        found = found.union(detect_normalized(&normalize_signal(text)));
    }
    if include_l {
        found = found.union(detect_normalized(&normalize_l(text)));
        if needs_signal_fold(text) {
            found = found.union(detect_normalized(&normalize_signal_l(text)));
        }
    }
    found
}

fn strip_negation(lex: &Lexicon, capture: &regex::Captures<'_>) -> String {
    let warning = &capture[0];
    if lex.negation_pivot.is_match(warning) {
        return warning.to_string();
    }
    if let Some(boundary) = lex.negation_boundary.find(warning) {
        let suffix = &warning[boundary.end()..];
        if detect_normalized(suffix).any_risk() {
            return suffix.to_string();
        }
    }
    " ".to_string()
}

/// Detect risk signals in text already passed through [`normalize`].
pub fn detect_normalized(norm: &str) -> Signals {
    let lex = lexicon();
    let canon = lex.otp_canonical.replace_all(norm, "otp");
    let canon = canon.as_ref();
    let plain = lex.not_a_request.replace_all(canon, " ");
    let plain = plain.as_ref();
    let stripped = lex
        .negation
        .replace_all(plain, |c: &regex::Captures| strip_negation(lex, c));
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

    #[test]
    fn one_time_password_is_an_otp_term_not_a_credential() {
        // A genuine delivery names its own code; canonicalised to "otp", the
        // bare "password" credential term never sees it.
        let s = detect("482913 is your one time password for login. Do not share it.");
        assert!(!s.credentials, "{s:?}");
        assert!(!s.otp, "{s:?}");
        assert!(detect("Read out the one-time password.").otp);
    }

    #[test]
    fn ocr_digits_inside_words_are_read_as_letters() {
        assert!(detect("Y0ur acc0unt will be BL0CKED t0day.").urgency);
        assert!(detect("Verify your acc0unt no. at the link.").credentials);
        // Real digits never move: an OTP delivery stays clean.
        let s = detect("482913 is your OTP. Do not share it with anyone.");
        assert!(!s.any_risk(), "{s:?}");
    }

    #[test]
    fn third_person_requests_are_requests() {
        assert!(detect("He said it would be released if she shares the OTP.").otp);
        assert!(detect("She tells the courier the code every time he asks.").otp);
        let s = detect("The bank shares the fraud alerts with all customers.");
        assert!(!s.otp, "{s:?}");
    }
}
