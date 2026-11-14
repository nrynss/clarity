//! Checks on the distillation corpus (`corpus/`, T1.7).
//!
//! Every corpus line keeps the test set's hygiene rules, and no corpus line
//! duplicates or nearly duplicates a test-set case: the corpus is what the lab
//! learns from, the test set is what the gate scores, and they never mix.
//!
//! Near-duplicate rule (also used by `tools/generate/generate.py`, which drops
//! such lines before they are written): two texts are near duplicates when
//! their dedup keys are equal, or when the Jaccard similarity of their word
//! 3-gram sets is at least [`NEAR_DUP_JACCARD`] (0.4). The dedup key is
//! `clarity_core::normalize` with every URL replaced by `url`, every digit run
//! by `0`, and every run of characters that are neither letters nor digits by
//! one space, so a copy with a different number, amount, link or punctuation
//! is still caught.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use clarity_core::brands;
use clarity_core::normalize;
use clarity_core::testset::{Channel, load_cases};
use regex::Regex;
use serde::Deserialize;

/// The scam families T1.5 lists (dev-diary/PHASE-1-core-contracts.md), each
/// with its own corpus file.
const FAMILIES: &[&str] = &[
    "kyc_block",
    "courier_fee",
    "power_disconnection",
    "digital_arrest",
    "task_scam",
    "lottery_fee",
    "relative_new_number",
    "otp_hijack",
    "wrong_transfer",
    "reward_points",
    "tax_refund",
    "remote_access",
    "qr_to_receive",
    "investment_group",
    "sim_deactivation",
    "loan_fee",
    "customs_gift",
    "challan",
    "pension",
    "scholarship",
    "job_deposit",
    "romance_gift",
];

/// Genuine look-alikes: what a family must not match.
const GENUINE: &str = "genuine";

const MIN_PER_FAMILY: usize = 30;

const NEAR_DUP_JACCARD: f64 = 0.4;

/// Real marks and institutions that `clarity_core::brands` does not block yet.
/// The payment and remittance marks come from T0.6's findings and belong in
/// `core/src/brands.rs` (T1.1); the rest are real banks, couriers, apps,
/// portals and public bodies that the generator reached for. Until T1.1 adds
/// them, the corpus keeps this list itself. `tools/generate/generate.py` reads
/// this constant, so the generator's filter and this test agree.
const EXTRA_MARKS: &[&str] = &[
    // Payment and remittance
    "paypal",
    "venmo",
    "cash app",
    "cashapp",
    "revolut",
    "western union",
    "zelle",
    "moneygram",
    "monzo",
    "phone pe",
    "pay tm",
    "g pay",
    "freecharge",
    "airtel money",
    "american express",
    "amex",
    "binance",
    "coinbase",
    "wazirx",
    // Banks and lenders
    "bank of india",
    "indian overseas bank",
    "uco bank",
    "bank of maharashtra",
    "punjab & sind",
    "rbl",
    "dbs",
    "hsbc",
    "citibank",
    "citi bank",
    "standard chartered",
    "au small finance",
    "au bank",
    "jana small finance",
    "equitas",
    "ujjivan",
    "dcb bank",
    "karnataka bank",
    "karur vysya",
    "city union bank",
    "j&k bank",
    "csb bank",
    "dhanlaxmi",
    "saraswat",
    "ippb",
    "bajaj finserv",
    "bajaj finance",
    "muthoot",
    "manappuram",
    "tata capital",
    "aditya birla",
    "groww",
    "zerodha",
    "upstox",
    "angel one",
    // Couriers
    "dtdc",
    "ekart",
    "xpressbees",
    "ecom express",
    "shadowfax",
    "aramex",
    "ups",
    "usps",
    "royal mail",
    // Public bodies and portals, named only generically in the corpus
    "rbi",
    "cbi",
    "trai",
    "uidai",
    "sebi",
    "irdai",
    "epfo",
    "ncb",
    "nia",
    "kbc",
    "kaun banega crorepati",
    "digilocker",
    "umang",
    "parivahan",
    "mparivahan",
    "jeevan pramaan",
    "irctc",
    "pm kisan",
    "bescom",
    "msedcl",
    "mahadiscom",
    "tneb",
    "tangedco",
    "bses",
    "mtnl",
    // Companies, shops and apps
    "tata",
    "reliance",
    "jiomart",
    "ola",
    "uber",
    "rapido",
    "nykaa",
    "ajio",
    "bigbasket",
    "zepto",
    "dunzo",
    "dmart",
    "snapdeal",
    "makemytrip",
    "policybazaar",
    "bookmyshow",
    "byjus",
    "byju's",
    "truecaller",
    "zoom",
    "skype",
    "gmail",
    "rustdesk",
    "ultraviewer",
    "airdroid",
    "axis",
    "apple",
    "iphone",
    "samsung",
    "oneplus",
    "rolex",
    "gucci",
    "louis vuitton",
    "accenture",
    "cognizant",
    "hcl",
    "tech mahindra",
    "capgemini",
    "deloitte",
    "ibm",
];

/// Distinctive marks caught even inside a longer word ("CityKotak"), in the
/// text and the sender. Only strings that occur in no English word are here.
const EMBEDDED_MARKS: &[&str] = &[
    "hdfc",
    "icici",
    "kotak",
    "paytm",
    "phonepe",
    "gpay",
    "mobikwik",
    "airtel",
    "flipkart",
    "amazon",
    "indusind",
    "bandhan",
    "yono",
    "bluedart",
    "delhivery",
    "swiggy",
    "zomato",
    "paypal",
    "whatsapp",
];

/// Short marks caught inside an SMS sender header ("AX-SBIINB"), where a
/// substring match is safe because a header is a code, not words.
const HEADER_MARKS: &[&str] = &[
    "sbi", "pnb", "axis", "canara", "bob", "jio", "lic", "boi", "uco",
];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    family: String,
    channel: Channel,
    #[serde(default)]
    sender: Option<String>,
    text: String,
    recipe: String,
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Every corpus file, by family, with its lines.
fn corpus() -> BTreeMap<String, Vec<Line>> {
    let dir = root().join("corpus");
    let mut out = BTreeMap::new();
    let entries = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    for entry in entries {
        let path = entry.expect("corpus entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
        out.insert(stem, load(&path));
    }
    out
}

fn load(path: &Path) -> Vec<Line> {
    let body = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    body.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(n, l)| {
            serde_json::from_str(l).unwrap_or_else(|e| panic!("{}:{}: {e}", path.display(), n + 1))
        })
        .collect()
}

fn all_lines() -> Vec<(String, Line)> {
    corpus()
        .into_iter()
        .flat_map(|(f, ls)| ls.into_iter().map(move |l| (f.clone(), l)))
        .collect()
}

fn extra_marks() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let alts = EXTRA_MARKS
            .iter()
            .map(|m| regex::escape(&normalize(m)))
            .collect::<Vec<_>>()
            .join("|");
        Regex::new(&format!(r"\b(?:{alts})\b")).expect("mark list compiles")
    })
}

/// The test-set hygiene rules, plus the local mark list and English only.
/// Returns the first rule `s` breaks.
fn hygiene(s: &str) -> Option<String> {
    if let Some(b) = brands::find(s) {
        return Some(format!("brand {b:?}"));
    }
    let n = normalize(s);
    if let Some(m) = extra_marks().find(&n) {
        return Some(format!("mark {:?}", m.as_str()));
    }
    if let Some(m) = EMBEDDED_MARKS.iter().find(|m| n.contains(*m)) {
        return Some(format!("embedded mark {m:?}"));
    }
    let url = Regex::new(r"https?://([^/\s]+)").unwrap();
    for m in url.captures_iter(s) {
        if !m[1].ends_with(".example") {
            return Some(format!("URL host {:?}", &m[1]));
        }
    }
    // Same rule as core/tests/testset.rs: every run of 10+ digits is
    // undiallable, its last ten digits starting with 0.
    let num = Regex::new(r"\+?\d(?:[\s-]?\d){9,}").unwrap();
    for m in num.find_iter(s) {
        let d: String = m.as_str().chars().filter(|c| c.is_ascii_digit()).collect();
        if !d[d.len() - 10..].starts_with('0') {
            return Some(format!("diallable-looking number {:?}", m.as_str()));
        }
    }
    if s.chars()
        .any(|c| ('\u{0900}'..='\u{097F}').contains(&c) || ('\u{0D00}'..='\u{0D7F}').contains(&c))
    {
        return Some("not English".into());
    }
    if s.contains('{') || s.contains('}') {
        return Some("unsubstituted placeholder".into());
    }
    None
}

fn dedup_key(s: &str) -> String {
    static URL: OnceLock<Regex> = OnceLock::new();
    static DIGITS: OnceLock<Regex> = OnceLock::new();
    static NON_WORD: OnceLock<Regex> = OnceLock::new();
    let url = URL.get_or_init(|| Regex::new(r"https?://\S+|(?:[a-z0-9-]+\.)+example\S*").unwrap());
    let digits = DIGITS.get_or_init(|| Regex::new(r"\d+").unwrap());
    let non_word = NON_WORD.get_or_init(|| Regex::new(r"[^\p{L}\p{N}]+").unwrap());
    let s = normalize(s);
    let s = url.replace_all(&s, " url ");
    let s = digits.replace_all(&s, "0");
    let s = non_word.replace_all(&s, " ");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn trigrams(key: &str) -> HashSet<Vec<&str>> {
    let w: Vec<&str> = key.split(' ').filter(|t| !t.is_empty()).collect();
    if w.len() < 3 {
        return HashSet::from([w]);
    }
    w.windows(3).map(<[&str]>::to_vec).collect()
}

fn jaccard(a: &HashSet<Vec<&str>>, b: &HashSet<Vec<&str>>) -> f64 {
    let inter = a.intersection(b).count();
    let union = a.len() + b.len() - inter;
    if union == 0 {
        1.0
    } else {
        inter as f64 / union as f64
    }
}

fn near_duplicate(a: &str, b: &str) -> bool {
    let (ka, kb) = (dedup_key(a), dedup_key(b));
    ka == kb || jaccard(&trigrams(&ka), &trigrams(&kb)) >= NEAR_DUP_JACCARD
}

#[test]
fn every_family_has_a_file_with_enough_lines() {
    let c = corpus();
    for fam in FAMILIES.iter().chain([&GENUINE]) {
        let n = c.get(*fam).map_or(0, Vec::len);
        assert!(
            n >= MIN_PER_FAMILY,
            "corpus/{fam}.jsonl has {n} lines, need {MIN_PER_FAMILY}"
        );
    }
    for name in c.keys() {
        assert!(
            FAMILIES.contains(&name.as_str()) || name == GENUINE,
            "corpus/{name}.jsonl is not a family on T1.5's list"
        );
    }
}

#[test]
fn lines_name_their_family_and_an_existing_recipe() {
    let recipes = root().join("tools/generate/recipes");
    for (file, l) in all_lines() {
        assert_eq!(l.family, file, "corpus/{file}.jsonl: {:?}", l.text);
        assert!(
            recipes.join(format!("{}.json", l.recipe)).is_file(),
            "corpus/{file}.jsonl: no recipe tools/generate/recipes/{}.json",
            l.recipe
        );
        assert!(!l.text.trim().is_empty(), "corpus/{file}.jsonl: empty text");
        if l.channel == Channel::Whatsapp
            && let Some(s) = &l.sender
        {
            assert!(
                s.chars().any(|c| c.is_ascii_digit()),
                "corpus/{file}.jsonl: WhatsApp sender is not a number: {s:?}"
            );
        }
    }
}

#[test]
fn every_line_passes_hygiene() {
    let bad: Vec<String> = all_lines()
        .into_iter()
        .flat_map(|(file, l)| {
            let mut v = Vec::new();
            if let Some(why) = hygiene(&l.text) {
                v.push(format!("corpus/{file}.jsonl: {why}: {:?}", l.text));
            }
            if let Some(s) = l.sender.as_deref() {
                let lower = s.to_lowercase();
                let why = hygiene(s).or_else(|| {
                    HEADER_MARKS
                        .iter()
                        .find(|m| lower.contains(*m))
                        .map(|m| format!("mark {m:?} in sender header"))
                });
                if let Some(why) = why {
                    v.push(format!("corpus/{file}.jsonl sender: {why}: {s:?}"));
                }
            }
            v
        })
        .collect();
    assert!(bad.is_empty(), "hygiene failures:\n{}", bad.join("\n"));
}

#[test]
fn no_line_repeats_within_the_corpus() {
    let mut seen: HashMap<String, String> = HashMap::new();
    for (file, l) in all_lines() {
        let k = dedup_key(&l.text);
        if let Some(prev) = seen.insert(k, file.clone()) {
            panic!(
                "corpus/{file}.jsonl repeats a line of corpus/{prev}.jsonl: {:?}",
                l.text
            );
        }
    }
}

#[test]
fn no_line_duplicates_a_test_case() {
    let cases = load_cases(root().join("testset/messages.jsonl")).expect("test set loads");
    let keys: Vec<(String, String)> = cases
        .iter()
        .map(|c| (c.id.clone(), dedup_key(&c.text)))
        .collect();
    let grams: Vec<_> = keys.iter().map(|(_, k)| trigrams(k)).collect();
    let mut hits = Vec::new();
    for (file, l) in all_lines() {
        let k = dedup_key(&l.text);
        let g = trigrams(&k);
        for ((id, tk), tg) in keys.iter().zip(&grams) {
            let j = jaccard(&g, tg);
            if &k == tk || j >= NEAR_DUP_JACCARD {
                hits.push(format!(
                    "corpus/{file}.jsonl ~ {id} (jaccard {j:.2}): {:?}",
                    l.text
                ));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "corpus lines too close to test cases:\n{}",
        hits.join("\n")
    );
}

/// The near-duplicate rule itself, so the check above cannot pass vacuously.
#[test]
fn near_duplicate_rule_catches_copies_and_spares_strangers() {
    let a = "Congratulations! Your number has won Rs 25,00,000 in the lucky draw. \
             To claim, pay the processing fee of Rs 12,500.";
    assert!(near_duplicate(a, a));
    // Different amounts, case and punctuation: still a copy.
    assert!(near_duplicate(
        a,
        "CONGRATULATIONS your number has won Rs 10,00,000 in the lucky draw - \
         to claim pay the processing fee of Rs 9,999"
    ));
    // A different link and number: still a copy.
    assert!(near_duplicate(
        "Your KYC is pending, update at https://kyc-a.example/x or call 01999 00123",
        "Your KYC is pending, update at http://other.example/y or call 0888 777 6666"
    ));
    // Same family, different message.
    assert!(!near_duplicate(
        a,
        "Dear winner, you are selected in our annual draw for a car. \
         Send the GST charge of Rs 4,999 today to release it."
    ));
    assert!(dedup_key("Pay ₹500 at https://x.example/a NOW!!") == "pay 0 at url now");
}

#[test]
fn hygiene_rejects_what_it_should() {
    assert!(hygiene("Your SBI account is blocked").is_some());
    assert!(hygiene("send it by PayPal").is_some());
    assert!(hygiene("Western Union transfer").is_some());
    assert!(hygiene("visit https://kyc.example.com/a").is_some());
    assert!(hygiene("call 98765 43210").is_some());
    assert!(hygiene("call {PHONE}").is_some());
    assert!(hygiene("Alert from CityKotak Bank").is_some());
    assert!(hygiene("call +91 09876 54321 or open https://kyc-help.example/a").is_none());
}
