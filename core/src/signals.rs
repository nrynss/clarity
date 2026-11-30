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
    signal_forms,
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
    negation_head: Regex,
    negation_secret_head: Regex,
    negation_pivot: Regex,
    clause_boundary: Regex,
    prohibition_continuation: Regex,
    repeated_object: Regex,
    embedded_money: Regex,
    exfiltration_verb: Regex,
    destination: Regex,
    warning_object: Regex,
    threat_context: Regex,
    imperative_urgency: Regex,
    new_request: Regex,
    negation_word: Regex,
    rhetorical_negation: Regex,
    secret: Regex,
    negation_continuation: Regex,
    continuation_particle: Regex,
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
        // Negation heads only. `strip_negations` below evaluates the clause
        // scope, so no regex tail can swallow a later request and no fixed
        // character cap can split one off.
        negation_head: re(&[
            r"\b(?:do not|don't|dont|never|not to|should not|shouldn't)\s+(?:share|disclose|give|send|forward|tell|pay|transfer|move|deposit|remit|enter|type|read|provide)\b",
            r"\b(?:no one|nobody)\b[^.!?।\n;:]*?\b(?:will\s+)?(?:ask|call)\b",
            r"\b(?:will never|would never|never|will not|won't|does not|doesn't|do not|don't)\s+(?:ask|call|request|message|e-?mail|sms|text)\b",
            r"(?:शेयर|साझा)\s+(?:न|ना|मत)\s+कर",
            r"किसी\s+(?:को|के साथ)[^.!?।\n;:]*?(?:न|ना|मत)\s+(?:बताएं|बताएँ|बताए|करें|दें)",
            r"\b(?:share|bataye?|bataen)\s+(?:na|mat)\s+(?:kare|karein|karen|karo)\b",
            r"(?:ഷെയർ ചെയ്യരുത്|പങ്കിടരുത്|പങ്കുവയ്ക്കരുത്|ആരോടും പറയരുത്|ആർക്കും നൽകരുത്|നൽകരുത്|കൈമാറരുത്)",
        ]),
        // "Tell" is a warning only when its scope names a secret: "don't tell
        // mom, send money" is a request, not a warning about disclosing a code.
        negation_secret_head: re(&[
            r"\b(?:do not|don't|dont|never|not to|should not|shouldn't)\s+tell\b",
            r"किसी\s+(?:को|के साथ)[^.!?।\n;:]*?(?:न|ना|मत)\s+(?:बताएं|बताएँ|बताए)",
        ]),
        clause_boundary: re(&[r"[;:,—–]|\b(?:and|then|but|so|और|फिर)\b"]),
        prohibition_continuation: re(&[
            r"^(?:please\s+|kindly\s+|pls\s+|plz\s+)?(?:send|enter|share|forward|read|tell|give|provide|say)\s+(?:it|them|this|that)\b",
        ]),
        repeated_object: re(&[
            r"^(?:please\s+|kindly\s+|pls\s+|plz\s+)?(send|enter|type|share|forward|read|tell|give|provide|say)\s+(?:your|ur)\b",
        ]),
        // An unpunctuated ask can follow a warning after arbitrary filler,
        // even glued to the filler's last token. This signal-only search has
        // no leading word boundary; ordinary money matching stays strict.
        embedded_money: re(&[
            r"(?:pay|deposit|remit|recharge)\s+(?:₹|rs\.?|inr|rupees|the|a|an|your|now|immediately|money|amount|fee)\b",
            r"(?:send|transfer|remit|move)(?:\s+(?:the|a|an|my|your|our|their|his|her|this|that|some|me|us|him|her|them|it|back|to|now|please|pls|plz|kindly|quickly|again)){0,3}\s+(?:₹|rs\b|inr\b|rupees\b|money\b|amount\b|fees?\b|funds\b|cash\b|savings\b|balance\b|payment\b|\d[\d,]{2,})",
        ]),
        exfiltration_verb: re(&[
            r"\b(?:forward(?:ing)?|read(?:\s+(?:it|them))?\s+out|send(?:ing)?|tell(?:ing)?|give|provid(?:e|ing)|shar(?:e|ing))\b",
        ]),
        destination: re(&[
            r"\b(?:to|toward|towards|with|over|on|via|by|through|throughout|at|into|onto|across|using|in|among|amongst|around|round|amid|between|alongside|beyond|near|behind|within|for)\s+([@+a-z0-9-]+(?:\s+[@+a-z0-9-]+){0,5})",
        ]),
        warning_object: re(&[
            r"\b(?:this|that|the|your|my|our|their|his|her)\s+(?:sms|message|text|code|otp|o\.t\.p|pin|password|passcode|cvv|kyc|aadhaar|card(?:\s+(?:number|details))?|account(?:\s+(?:number|details))?|bank\s+details|login\s+details)\b",
            r"(?:₹|rs\.?|inr)\s?[\d,]+(?:\.\d{1,2})?",
            r"\b(?:money|funds|amount|cash|balance|payment|dues?|fees?)\b",
        ]),
        threat_context: re(&[
            r"\b(?:your|account|card|sim|kyc|service|connection|number|policy|loan|parcel|delivery|power|electricity|supply|legal|police|court|warrant|arrest)\b",
        ]),
        imperative_urgency: re(&[
            r"\b(?:act\s+(?:now|immediately|fast|today)|do\s+it\s+now|you\s+(?:must|need\s+to|have\s+to)\s+(?:act|pay|send|transfer|do))\b",
        ]),
        new_request: re(&[
            r"\b(?:please|kindly|pls|plz|i\s+need\s+you|could\s+you|can\s+you|you\s+must|you\s+should)\b",
        ]),
        negation_word: re(&[
            r"\b(?:not|never|no\s+one|nobody|none|dont|won't|cant|cannot|isn't|aren't|doesn't|didn't)\b|n't",
        ]),
        rhetorical_negation: re(&[
            r"\b(?:do not|don't|dont|never)\s+(?:hesitat(?:e|es|ed|ing|ant)|be\s+(?:afraid|shy|reluctant|scared|hesitant)|delay|wait|fail|forget|think\s+twice|overthink(?:s|ing)?|overthought|mind)\b|\bnot\s+(?:only|just)\b",
        ]),
        secret: re(&[
            r"\b(?:otp|o\.t\.p|(?:verification|security|confirmation|login)\s+code|code|pin|password|passcode|cvv|card\s+(?:number|details)|account\s+(?:number|details)|bank\s+details|login\s+details|kyc|aadhaar)\b",
            r"(?:ओटीपी|कोड|पिन|पासवर्ड|पासकोड|सीवीवी|कार्ड नंबर|खाता नंबर|बैंक विवरण|केवाईसी)",
            r"(?:പാസ്വേഡ്|പാസ്വേർഡ്|സിവിവി|കെവൈസി|ആധാർ|പാൻ കാർഡ്|കാർഡ് നമ്പർ|അക്കൗണ്ട് നമ്പർ|എടിഎം പിൻ|യുപിഐ പിൻ|പിൻ നമ്പർ|ലോഗിൻ)",
        ]),
        // A physical line can wrap inside the negator, verb or object. Such a
        // line is accumulated with its continuation and scanned as one context.
        negation_continuation: re(&[
            r"\b(?:do not|don't|dont|never|not to|should not|shouldn't)\s*$",
            r"\b(?:do not|don't|dont|never|not to|should not|shouldn't)\s+(?:share|disclose|give|send|forward|tell|pay|transfer|move|deposit|remit|enter|type|read|provide)\s*$",
            r"\b(?:will never|would never|never|will not|won't|does not|doesn't|do not|don't)\s+(?:ask|call|request|message|e-?mail|sms|text)\s*$",
            r"\b(?:will never|would never|never|will not|won't|does not|doesn't|do not|don't)\b[^.!?।\n;:]*\b(?:for|to|and|or|your|the|a|an)\s*$",
        ]),
        continuation_particle: re(&[r"\b(?:for|to|and|or|your|the|a|an|with|from|of)\s*$"]),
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
            // A message that is only a currency-marked amount carries the
            // amount signal. Amounts embedded in receipts keep their context.
            r"^\s*(?:₹|rs\.?|inr)\s?[\d,]+(?:\.\d{1,2})?\s*$",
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
            r"\b(share|shares|sharing|send|sends|sending|tell|tells|telling|give|gives|giving|forward|forwards|forwarding|provide|provides|providing|reply with|read out|read it|reading|say|bata|batao|bataiye|bataye|bataen|bhej|bhejo|bhejiye|de do|dedo)\b",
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
/// The whole-text reading is unioned with physical-line readings. A line that
/// wraps inside a negation lead-in is accumulated with its continuation and
/// scanned as one context, so "Do not\nshare …" is a warning rather than an
/// independent "share …" request. A request after a complete warning line is
/// still independent. Every added reading is union-only.
pub fn detect(text: &str) -> Signals {
    detect_readings(text, &normalize(text), false)
}

/// The engine's signal input: the same context-aware readings plus the second
/// folding of the ambiguous `1` (`l`), unioned so no reading can lower
/// suspicion.
pub(crate) fn detect_unioned(text: &str, norm: &str) -> Signals {
    detect_readings(text, norm, true)
}

fn scan_reading(text: &str, include_l: bool) -> Signals {
    let folded = needs_signal_fold(text);
    let norm = if folded {
        normalize_signal(text)
    } else {
        normalize(text)
    };
    let mut found = detect_normalized(&norm);
    if include_l {
        let l_reading = if folded {
            normalize_signal_l(text)
        } else {
            normalize_l(text)
        };
        found = found.union(detect_normalized(&l_reading));
    }
    found
}

fn signal_context(text: &str) -> String {
    if needs_signal_fold(text) {
        normalize_signal(text)
    } else {
        normalize(text)
    }
}

fn line_starts_negation_continuation(lex: &Lexicon, line: &str) -> bool {
    lex.negation_continuation.is_match(&signal_context(line))
}

fn line_extends_negation_continuation(lex: &Lexicon, line: &str) -> bool {
    let context = signal_context(line);
    lex.continuation_particle.is_match(&context) || lex.negation_continuation.is_match(&context)
}

fn detect_readings(text: &str, norm: &str, include_l: bool) -> Signals {
    let lex = lexicon();
    let folded = needs_signal_fold(text);
    let signal_norm;
    let primary = if folded {
        signal_norm = normalize_signal(text);
        signal_norm.as_str()
    } else {
        norm
    };
    let mut found = detect_normalized(primary);
    if text.contains('\n') || text.contains('\r') {
        let mut pending = String::new();
        for line in text.lines() {
            if pending.is_empty() {
                if line_starts_negation_continuation(lex, line) {
                    pending.push_str(line);
                } else {
                    found = found.union(scan_reading(line, include_l));
                }
            } else {
                pending.push('\n');
                pending.push_str(line);
                if !line_extends_negation_continuation(lex, line) {
                    found = found.union(scan_reading(&pending, include_l));
                    pending.clear();
                }
            }
        }
        if !pending.is_empty() {
            found = found.union(scan_reading(&pending, include_l));
        }
    }
    if include_l {
        let l_reading = if folded {
            normalize_signal_l(text)
        } else {
            normalize_l(text)
        };
        found = found.union(detect_normalized(&l_reading));
    }
    found
}

fn sentence_end(text: &str, start: usize) -> usize {
    let mut previous = text[..start].chars().next_back();
    for (index, c) in text.char_indices().skip_while(|(index, _)| *index < start) {
        if matches!(c, '.' | '!' | '?' | '।') {
            let next = text[index + c.len_utf8()..].chars().next();
            if c == '.'
                && previous.is_some_and(|p| p.is_ascii_digit())
                && next.is_some_and(|n| n.is_ascii_digit())
            {
                previous = Some(c);
                continue;
            }
            return index;
        }
        previous = Some(c);
    }
    text.len()
}

fn clauses<'a>(lex: &Lexicon, text: &'a str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut start = 0;
    for boundary in lex.clause_boundary.find_iter(text) {
        let matched = &text[boundary.start()..boundary.end()];
        if matched == "," {
            let previous = text[..boundary.start()].chars().next_back();
            let next = text[boundary.end()..].chars().next();
            if previous.is_some_and(|c| c.is_numeric()) && next.is_some_and(|c| c.is_numeric()) {
                continue;
            }
            if text[..boundary.start()].trim_end().ends_with("never mind")
                || lex
                    .rhetorical_negation
                    .is_match(&text[start..boundary.start()])
            {
                continue;
            }
        }
        if matched == "but" {
            let before = text[..boundary.start()].trim_end();
            if ["no one", "nobody", "none", "no-one"]
                .iter()
                .any(|negated| before.ends_with(negated))
            {
                continue;
            }
        }
        let clause = text[start..boundary.start()].trim();
        if !clause.is_empty() {
            out.push(clause);
        }
        start = boundary.end();
    }
    let clause = text[start..].trim();
    if !clause.is_empty() {
        out.push(clause);
    }
    out
}

fn secret_antecedent<'a>(lex: &Lexicon, text: &'a str) -> Option<&'a str> {
    lex.secret.find(text).map(|m| m.as_str())
}

fn with_antecedent(antecedent: &str, request: &str) -> String {
    if antecedent.is_empty() {
        request.to_string()
    } else {
        format!("{antecedent} {request}")
    }
}

/// A destination is sensitive when it names a channel through which a secret
/// can leave the reader (account, UPI, phone, chat, handle, ...). Any other
/// recipient is an ordinary person, role or institution, so the warning stays
/// a prohibition.
fn is_prohibited_destination(phrase: &str) -> bool {
    let words: Vec<&str> = phrase.split_whitespace().take(6).collect();
    if words.iter().any(|word| {
        matches!(
            *word,
            "anyone"
                | "anybody"
                | "stranger"
                | "strangers"
                | "everyone"
                | "everybody"
                | "others"
                | "someone"
                | "somebody"
                | "nobody"
                | "no"
                | "none"
                | "no-one"
                | "noone"
                | "any"
                | "some"
                | "another"
                | "other"
                | "random"
                | "unknown"
                | "wrong"
        )
    }) {
        return true;
    }
    let sensitive = words.iter().any(|word| {
        word.starts_with('@')
            || word.starts_with('+')
            || matches!(
                *word,
                "account"
                    | "upi"
                    | "number"
                    | "phone"
                    | "wallet"
                    | "card"
                    | "email"
                    | "app"
                    | "agent"
                    | "courier"
                    | "group"
                    | "chat"
                    | "me"
                    | "us"
                    | "myself"
                    | "ourselves"
            )
    });
    !sensitive
}

fn has_true_negation(lex: &Lexicon, text: &str) -> bool {
    let without_rhetoric = lex.rhetorical_negation.replace_all(text, " ");
    lex.negation_word.is_match(&without_rhetoric)
}

fn explicitly_negated_destination(phrase: &str) -> bool {
    let words: Vec<&str> = phrase.split_whitespace().collect();
    words
        .iter()
        .any(|word| matches!(*word, "nobody" | "none" | "no-one" | "noone"))
        || words
            .windows(2)
            .any(|pair| matches!(pair, ["no", "one"] | ["no", "person"] | ["no", "people"]))
}

fn destination_exception(phrase: &str) -> bool {
    let words: Vec<&str> = phrase.split_whitespace().collect();
    words.iter().any(|word| {
        matches!(
            *word,
            "but" | "except" | "besides" | "save" | "excluding" | "barring" | "exception"
        )
    }) || words
        .windows(2)
        .any(|pair| matches!(pair, ["apart", "from"] | ["other", "than"]))
}

fn marker_overrides(lex: &Lexicon, clause: &str, verb_start: usize, destination: usize) -> bool {
    let prefix = &clause[..destination];
    for marker in lex.new_request.find_iter(prefix) {
        if marker.start() >= verb_start {
            if !has_true_negation(lex, &clause[verb_start..destination]) {
                return true;
            }
        } else if !has_true_negation(lex, &clause[marker.end()..verb_start]) {
            return true;
        }
    }
    false
}

fn exfiltration_start(
    lex: &Lexicon,
    text: &str,
    minimum: usize,
) -> Option<(usize, usize, bool, bool)> {
    for verb in lex.exfiltration_verb.find_iter(text) {
        if verb.start() < minimum {
            continue;
        }
        let rest = &text[verb.end()..];
        if let Some(destination) = lex.destination.captures(rest) {
            let phrase = destination[1].trim();
            if phrase.split_whitespace().any(|word| {
                word.starts_with("accident")
                    || word.starts_with("mistake")
                    || word.starts_with("chance")
                    || word.starts_with("error")
                    || word.starts_with("oversight")
                    || word.starts_with("inadvertence")
                    || word.starts_with("carelessness")
                    || word.starts_with("lapse")
                    || word.starts_with("omission")
            }) {
                continue;
            }
            let destination_start =
                verb.end() + destination.get(0).map(|whole| whole.start()).unwrap_or(0);
            let explicit = explicitly_negated_destination(phrase);
            let exception = explicit && destination_exception(phrase);
            return Some((
                verb.start(),
                destination_start,
                !exception && is_prohibited_destination(phrase),
                explicit && !exception,
            ));
        }
    }
    None
}

fn is_prohibition_continuation(lex: &Lexicon, clause: &str, _antecedent: &str) -> bool {
    lex.prohibition_continuation.is_match(clause)
        || (lex.repeated_object.is_match(clause) && secret_antecedent(lex, clause).is_some())
}

fn coordinated_request(lex: &Lexicon, clause: &str, antecedent: &str) -> Option<String> {
    let clause = clause.trim();
    if clause.is_empty() {
        return None;
    }
    if let Some((start, destination, prohibited, explicitly_negated)) =
        exfiltration_start(lex, clause, 0)
        && (!prohibited
            || (!explicitly_negated && marker_overrides(lex, clause, start, destination)))
    {
        return Some(with_antecedent(antecedent, clause[start..].trim()));
    }
    if lex.money.is_match(clause) {
        return Some(clause.to_string());
    }
    if is_prohibition_continuation(lex, clause, antecedent) {
        return None;
    }
    if (lex.otp_term.is_match(clause) && lex.request.is_match(clause))
        || lex.credentials.is_match(clause)
        || lex.urgency.is_match(clause)
    {
        Some(clause.to_string())
    } else {
        None
    }
}

fn remainder_request(lex: &Lexicon, remainder: &str) -> Option<String> {
    let remainder = remainder.trim();
    if remainder.is_empty() || remainder.starts_with("or ") || remainder.starts_with("and ") {
        return None;
    }
    let signals = detect_normalized(remainder);
    if signals.money
        || signals.credentials
        || signals.otp
        || (signals.urgency
            && (lex.threat_context.is_match(remainder)
                || lex.imperative_urgency.is_match(remainder)))
    {
        Some(remainder.to_string())
    } else {
        None
    }
}

fn embedded_request(
    lex: &Lexicon,
    clause: &str,
    head_end: usize,
    antecedent: &str,
) -> Option<String> {
    if let Some(money) = lex
        .embedded_money
        .find_iter(clause)
        .find(|money| money.start() >= head_end)
    {
        let request = clause[money.start()..].trim();
        let currency_only = request.starts_with('₹')
            || request.starts_with("rs")
            || request.starts_with("inr")
            || request.starts_with("rupees")
            || request.chars().next().is_some_and(|c| c.is_numeric());
        if !currency_only {
            return Some(request.to_string());
        }
    }
    if let Some((pivot, destination, prohibited, explicitly_negated)) =
        exfiltration_start(lex, clause, head_end)
    {
        let request = &clause[pivot..];
        if !prohibited || (!explicitly_negated && marker_overrides(lex, clause, pivot, destination))
        {
            return Some(with_antecedent(antecedent, request.trim()));
        }
    }
    None
}

fn evaluate_negation_scope(lex: &Lexicon, scope: &str, head_end: usize) -> String {
    if lex.negation_pivot.is_match(scope) {
        return scope.to_string();
    }
    let clauses = clauses(lex, scope);
    let Some(first) = clauses.first() else {
        return " ".to_string();
    };
    let antecedent = secret_antecedent(lex, first).unwrap_or("");
    let mut kept = Vec::new();
    if let Some(request) = embedded_request(lex, first, head_end, antecedent) {
        kept.push(request);
    }
    let object_end = lex
        .warning_object
        .find(&first[head_end..])
        .map(|object| head_end + object.end())
        .unwrap_or(head_end);
    if let Some(request) = remainder_request(lex, &first[object_end..]) {
        kept.push(request);
    }
    for clause in clauses.iter().skip(1) {
        if let Some(request) = coordinated_request(lex, clause, antecedent) {
            kept.push(request);
        }
    }
    if kept.is_empty() {
        " ".to_string()
    } else {
        kept.join(" ")
    }
}

fn strip_negations(lex: &Lexicon, plain: &str) -> String {
    let mut out = String::with_capacity(plain.len());
    let mut cursor = 0;
    let mut search = 0;
    while let Some(head) = lex.negation_head.find_at(plain, search) {
        if head.start() < cursor {
            search = head.end();
            continue;
        }
        out.push_str(&plain[cursor..head.start()]);
        let sentence = sentence_end(plain, head.end());
        let next_head = lex.negation_head.find_at(plain, head.end());
        let end = if let Some(next) = next_head
            && next.start() < sentence
        {
            next.start()
        } else {
            sentence
        };
        let scope = &plain[head.start()..end];
        let head_text = &plain[head.start()..head.end()];
        if lex.negation_secret_head.is_match(head_text) && secret_antecedent(lex, scope).is_none() {
            out.push_str(head_text);
            cursor = head.end();
            search = head.end();
            continue;
        }
        out.push_str(&evaluate_negation_scope(
            lex,
            scope,
            head.end() - head.start(),
        ));
        cursor = end;
        search = end;
    }
    out.push_str(&plain[cursor..]);
    out
}

/// Detect risk signals in text already passed through [`normalize`].
pub fn detect_normalized(norm: &str) -> Signals {
    let lex = lexicon();
    let signal_norm;
    let norm = if needs_signal_fold(norm) {
        signal_norm = signal_forms(norm);
        signal_norm.as_str()
    } else {
        norm
    };
    let canon = lex.otp_canonical.replace_all(norm, "otp");
    let canon = canon.as_ref();
    let plain = lex.not_a_request.replace_all(canon, " ");
    let plain = plain.as_ref();
    let stripped = strip_negations(lex, plain);
    let stripped = stripped.as_str();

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
