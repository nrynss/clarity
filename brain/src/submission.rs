//! The brain's input contract: one consented, redacted submission, as T6.1
//! writes it to Firestore (`docs/brain.md`, Input contract), and the store the
//! brain reads it from.
//!
//! The document carries only what the brain needs to learn from: the
//! redacted text, the verdict and stage the phone reached, the definitions
//! version it ran, the language, the channel and the consent marker. No
//! sender, device id, account or other identity: a document with any other
//! field is rejected whole (`deny_unknown_fields`), not partly read.
//!
//! The text is redacted on the phone by `clarity_core::redact`. The brain runs
//! the same function again before the text goes anywhere (it is idempotent, so
//! a conforming document is unchanged) and records only whether it changed.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use clarity_core::redact;
use clarity_core::testset::Channel;
use clarity_core::{Lang, Verdict};
use clarity_lab::auth::TokenSource;
use clarity_lab::http::{Http, HttpRequest};
use clarity_lab::secret::{Secret, scrub_remote};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The document format version this brain reads.
pub const SCHEMA: u32 = 1;
/// The consent screen versions this brain accepts (T6.1 shows the redacted
/// text exactly as it will be sent; the marker says which screen it was).
pub const CONSENT_VERSIONS: [u32; 1] = [1];
/// Longest text accepted, in characters. The share sheet and the debrief are
/// one message each; a longer document is not a message.
pub const MAX_TEXT_CHARS: usize = 4000;
/// Longest submission id accepted (Firestore auto ids are 20 characters).
pub const MAX_ID_CHARS: usize = 64;

/// Where the phone's engine left the message (`clarity_core::engine::Stage`,
/// which is serialise-only, spelt the same way).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Settled,
    NeedsModel,
}

/// The Firestore document, field for field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubmissionDoc {
    pub schema: u32,
    /// `clarity_core::redact` output, exactly what the consent screen showed.
    pub text: String,
    /// The verdict the phone showed.
    pub verdict: Verdict,
    /// Whether the engine settled it or routed it to the model.
    pub stage: Stage,
    /// The definitions version the phone ran.
    pub definitions_version: u32,
    pub lang: Lang,
    pub channel: Channel,
    pub consent: Consent,
    /// When the document was written: RFC 3339, set by the server (the
    /// Firestore rules pin it to `request.time`). Orders the queue.
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Consent {
    /// Always `true`: a document is only written after the person agreed.
    pub accepted: bool,
    /// The consent screen's version.
    pub screen: u32,
}

/// One document as a store hands it over: its id and its fields as plain
/// JSON. A Firestore store converts Firestore's typed values first.
#[derive(Debug, Clone, PartialEq)]
pub struct RawSubmission {
    pub id: String,
    pub doc: Value,
}

/// A submission that passed the contract, text redacted again.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Submission {
    pub id: String,
    /// Redacted text. Goes to the model; never into `run.json`.
    #[serde(skip)]
    pub text: String,
    pub verdict: Verdict,
    pub stage: Stage,
    pub definitions_version: u32,
    pub lang: Lang,
    pub channel: Channel,
    pub created_at: String,
    /// The brain's redaction changed the text: the phone sent something its
    /// own redaction should have removed. The changed text is what is used.
    pub redaction_changed: bool,
}

/// Why a document was not used. Fixed strings only: a parse error can quote
/// the text, so it is never recorded.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rejected {
    pub id: String,
    pub reason: &'static str,
}

/// Check one document against the contract.
pub fn accept(raw: &RawSubmission) -> Result<Submission, Rejected> {
    let reject = |reason| Rejected {
        id: safe_id(&raw.id),
        reason,
    };
    if !valid_id(&raw.id) {
        return Err(reject(
            "the id is not 1 to 64 ASCII letters, digits, - or _",
        ));
    }
    let doc: SubmissionDoc = serde_json::from_value(raw.doc.clone())
        .map_err(|_| reject("the document does not match the submission contract"))?;
    if doc.schema != SCHEMA {
        return Err(reject("unknown schema version"));
    }
    if !doc.consent.accepted || !CONSENT_VERSIONS.contains(&doc.consent.screen) {
        return Err(reject("no accepted consent from a known consent screen"));
    }
    if doc.text.trim().is_empty() {
        return Err(reject("the text is empty"));
    }
    if doc.text.chars().count() > MAX_TEXT_CHARS {
        return Err(reject("the text is longer than the contract allows"));
    }
    if doc.verdict == Verdict::Real {
        // Only an ASK or unrecognised verdict offers submission (T6.1).
        return Err(reject("a REAL verdict is never submitted"));
    }
    let text = redact(&doc.text);
    Ok(Submission {
        id: raw.id.clone(),
        redaction_changed: text != doc.text,
        text,
        verdict: doc.verdict,
        stage: doc.stage,
        definitions_version: doc.definitions_version,
        lang: doc.lang,
        channel: doc.channel,
        created_at: doc.created_at,
    })
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_CHARS
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// An id fit for the record even when it is not a valid one. A Firestore
/// document id is caller-chosen, so a rejected document's raw id must never
/// reach `run.json`: the record uses this form, as `Rejected` does. The store
/// still receives the real id when it marks the document consumed.
pub fn safe_id(id: &str) -> String {
    if valid_id(id) {
        id.to_string()
    } else {
        "<invalid id>".to_string()
    }
}

/// Where submissions come from. T6.1 writes them to Firestore; the brain's
/// Firestore store implements this trait.
pub trait SubmissionStore {
    /// Documents no finished run has consumed, oldest first.
    fn pending(&self) -> Result<Vec<RawSubmission>>;
    /// Mark documents as consumed by `run_id`, so the next run skips them.
    fn mark_consumed(&self, ids: &[String], run_id: &str) -> Result<()>;
}

/// A directory of `<id>.json` documents, with the consumed ids kept in
/// `consumed.jsonl` beside them. Sorted by parsed `created_at`, then id; a
/// document with a missing or unparseable value sorts first, in id order.
pub struct DirSubmissionStore {
    pub dir: PathBuf,
}

pub const CONSUMED_FILE: &str = "consumed.jsonl";

impl DirSubmissionStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        DirSubmissionStore { dir: dir.into() }
    }

    fn consumed(&self) -> Result<Vec<String>> {
        let path = self.dir.join(CONSUMED_FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
        };
        let mut ids = Vec::new();
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let v: Value = serde_json::from_str(line)
                .with_context(|| format!("{} holds a line that is not JSON", path.display()))?;
            if let Some(id) = v.get("id").and_then(Value::as_str) {
                ids.push(id.to_string());
            }
        }
        Ok(ids)
    }
}

/// Queue order: parsed `created_at` ascending, then id. The Firestore REST
/// API returns `timestampValue` as RFC 3339 with anywhere from zero to nine
/// fractional digits, so text order is not time order for values in the same
/// second. A document whose `created_at` is missing or not RFC 3339 is placed
/// before every timed one, in id order among its own: an explicit place, never
/// a text comparison against real timestamps.
fn queue_order(a: &RawSubmission, b: &RawSubmission) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (timestamp_key(&a.doc), timestamp_key(&b.doc)) {
        (Some(a_at), Some(b_at)) => a_at.cmp(&b_at).then_with(|| a.id.cmp(&b.id)),
        (Some(_), None) => Ordering::Greater,
        (None, Some(_)) => Ordering::Less,
        (None, None) => a.id.cmp(&b.id),
    }
}

/// The document's `created_at` as whole seconds since the Unix epoch and
/// nanoseconds within the second.
fn timestamp_key(doc: &Value) -> Option<(i64, u32)> {
    doc.get("created_at")
        .and_then(Value::as_str)
        .and_then(parse_timestamp)
}

/// Parse an RFC 3339 timestamp: `YYYY-MM-DDTHH:MM:SS[.fraction]` followed by
/// `Z` or a numeric offset. Firestore writes UTC with zero to nine fractional
/// digits. Anything else is not a timestamp here.
fn parse_timestamp(text: &str) -> Option<(i64, u32)> {
    let year = i64::from(digits(text.get(0..4)?)?);
    if text.get(4..5)? != "-" {
        return None;
    }
    let month = digits(text.get(5..7)?)?;
    if text.get(7..8)? != "-" {
        return None;
    }
    let day = digits(text.get(8..10)?)?;
    if !matches!(text.get(10..11)?, "T" | "t") {
        return None;
    }
    let hour = digits(text.get(11..13)?)?;
    if text.get(13..14)? != ":" {
        return None;
    }
    let minute = digits(text.get(14..16)?)?;
    if text.get(16..17)? != ":" {
        return None;
    }
    let second = digits(text.get(17..19)?)?;
    if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return None;
    }
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }

    let rest = text.get(19..)?;
    let (fraction, offset) = match rest.strip_prefix('.') {
        Some(after_dot) => {
            let end = after_dot
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(after_dot.len());
            let (fraction, offset) = after_dot.split_at(end);
            if fraction.is_empty() || fraction.len() > 9 {
                return None;
            }
            (fraction, offset)
        }
        None => ("", rest),
    };
    let nanos = if fraction.is_empty() {
        0
    } else {
        digits(fraction)? * 10u32.pow(9 - fraction.len() as u32)
    };
    let offset_secs = match offset {
        "Z" | "z" => 0,
        _ => {
            let sign = match offset.get(0..1)? {
                "+" => 1,
                "-" => -1,
                _ => return None,
            };
            let offset_hours = digits(offset.get(1..3)?)?;
            if offset.get(3..4)? != ":" {
                return None;
            }
            let offset_minutes = digits(offset.get(4..6)?)?;
            if offset.len() != 6 || offset_hours > 23 || offset_minutes > 59 {
                return None;
            }
            sign * (i64::from(offset_hours) * 3600 + i64::from(offset_minutes) * 60)
        }
    };

    let seconds = days_from_civil(year, month, day) * 86_400
        + i64::from(hour) * 3600
        + i64::from(minute) * 60
        + i64::from(second)
        - offset_secs;
    Some((seconds, nanos))
}

/// An all-ASCII-digit field, parsed.
fn digits(value: &str) -> Option<u32> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 0,
    }
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm), so a
/// timestamp needs no calendar crate and the lock file gains nothing.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_from_march = i64::from((month + 9) % 12);
    let day_of_year = (153 * month_from_march + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

impl SubmissionStore for DirSubmissionStore {
    fn pending(&self) -> Result<Vec<RawSubmission>> {
        let consumed = self.consumed()?;
        let mut out = Vec::new();
        let entries = std::fs::read_dir(&self.dir)
            .with_context(|| format!("cannot read {}", self.dir.display()))?;
        for entry in entries {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if consumed.iter().any(|c| c == id) {
                continue;
            }
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("cannot read {}", path.display()))?;
            // A file that is not JSON is still handed over, as a document the
            // contract will reject: the run records it instead of failing.
            let doc = serde_json::from_str(&text).unwrap_or(Value::Null);
            out.push(RawSubmission {
                id: id.to_string(),
                doc,
            });
        }
        out.sort_by(queue_order);
        Ok(out)
    }

    fn mark_consumed(&self, ids: &[String], run_id: &str) -> Result<()> {
        use std::io::Write;
        if ids.is_empty() {
            return Ok(());
        }
        let path = self.dir.join(CONSUMED_FILE);
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .with_context(|| format!("cannot open {}", path.display()))?;
        for id in ids {
            let line = serde_json::json!({"id": id, "run_id": run_id});
            writeln!(f, "{line}").with_context(|| format!("cannot write {}", path.display()))?;
        }
        Ok(())
    }
}

/// Read one directory of documents without ever marking them (`--dry-run`).
pub struct ReadOnlyStore<S>(pub S);

impl<S: SubmissionStore> SubmissionStore for ReadOnlyStore<S> {
    fn pending(&self) -> Result<Vec<RawSubmission>> {
        self.0.pending()
    }

    fn mark_consumed(&self, _ids: &[String], _run_id: &str) -> Result<()> {
        Ok(())
    }
}

/// A directory must exist to be a store.
pub fn dir_store(dir: &Path) -> Result<DirSubmissionStore> {
    if !dir.is_dir() {
        bail!("{} is not a directory of submissions", dir.display());
    }
    Ok(DirSubmissionStore::new(dir))
}

// --- Firestore (T6.2a) ------------------------------------------------------

/// The Firestore collection T6.1 writes submissions to.
pub const FIRESTORE_COLLECTION: &str = "CLARITY_BRAIN_FIRESTORE_COLLECTION";
/// The collection that holds one consumed marker per submission id. It is
/// outside `submissions`, so a document stays exactly what the phone wrote.
pub const CONSUMED_COLLECTION: &str = "CLARITY_BRAIN_CONSUMED_COLLECTION";

/// Firestore's global REST endpoint. There is no region to configure here.
const FIRESTORE_URL: &str = "https://firestore.googleapis.com/v1";

/// Documents asked for per list request, so paging does not depend on the
/// API's default page size. Firestore's maximum is 1,000.
pub const FIRESTORE_PAGE_SIZE: usize = 300;

/// Escape one query-string value (a document id or a page token).
fn query_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn env_lookup(var: &str) -> Option<String> {
    std::env::var(var).ok()
}

fn refs(values: &[String]) -> Vec<&str> {
    values.iter().map(String::as_str).collect()
}

/// Turn one Firestore typed value into the plain JSON the contract reads.
/// Unknown types become `null`, so `accept` rejects the whole document rather
/// than reading a field the phone never wrote.
pub fn firestore_value(field: &Value) -> Value {
    if let Some(v) = field
        .get("stringValue")
        .or_else(|| field.get("referenceValue"))
        .or_else(|| field.get("timestampValue"))
        .or_else(|| field.get("bytesValue"))
    {
        return v.clone();
    }
    if let Some(v) = field.get("integerValue") {
        return v
            .as_str()
            .and_then(|s| s.parse::<i64>().ok())
            .map_or_else(|| Value::from(v.as_f64().unwrap_or(0.0)), Value::from);
    }
    if let Some(v) = field.get("doubleValue") {
        return Value::from(v.as_f64().unwrap_or(0.0));
    }
    if let Some(v) = field.get("booleanValue") {
        return v.clone();
    }
    if field.get("nullValue").is_some() {
        return Value::Null;
    }
    if let Some(fields) = field.get("mapValue").and_then(|m| m.get("fields")) {
        return firestore_fields(fields);
    }
    if let Some(values) = field.get("arrayValue").and_then(|a| a.get("values")) {
        return Value::Array(
            values
                .as_array()
                .map(|a| a.iter().map(firestore_value).collect())
                .unwrap_or_default(),
        );
    }
    Value::Null
}

fn firestore_fields(fields: &Value) -> Value {
    let mut out = serde_json::Map::new();
    if let Some(map) = fields.as_object() {
        for (name, field) in map {
            out.insert(name.clone(), firestore_value(field));
        }
    }
    Value::Object(out)
}

/// The id is the last segment of the document's resource name; its typed
/// fields become the plain JSON document `accept` checks.
fn firestore_document(doc: &Value) -> Option<RawSubmission> {
    let name = doc.get("name")?.as_str()?;
    let id = name.rsplit('/').next()?;
    if id.is_empty() {
        return None;
    }
    let fields = doc.get("fields").cloned().unwrap_or(Value::Null);
    Some(RawSubmission {
        id: id.to_string(),
        doc: firestore_fields(&fields),
    })
}

/// The brain's Firestore-backed input queue. Every call uses the runtime's
/// service identity (ADC, through `tokens`); no key is held by this type.
/// Project and collection names are arguments, never constants.
pub struct FirestoreSubmissionStore<'a> {
    pub project: String,
    pub collection: String,
    pub consumed_collection: String,
    http: &'a dyn Http,
    tokens: &'a dyn TokenSource,
}

impl<'a> FirestoreSubmissionStore<'a> {
    /// Construct a store from its configuration values.
    pub fn new(
        project: &str,
        collection: &str,
        consumed_collection: &str,
        http: &'a dyn Http,
        tokens: &'a dyn TokenSource,
    ) -> Self {
        FirestoreSubmissionStore {
            project: project.to_string(),
            collection: collection.to_string(),
            consumed_collection: consumed_collection.to_string(),
            http,
            tokens,
        }
    }

    /// The same values from the environment. `CLARITY_GCP_PROJECT` is the
    /// loader's existing variable; the two collection names are new. Nothing
    /// here has a default: every missing value is named in the error.
    pub fn from_env(http: &'a dyn Http, tokens: &'a dyn TokenSource) -> Result<Self> {
        Self::from_lookup(&env_lookup, http, tokens)
    }

    /// [`FirestoreSubmissionStore::from_env`] over any lookup, for tests.
    pub fn from_lookup(
        lookup: &dyn Fn(&str) -> Option<String>,
        http: &'a dyn Http,
        tokens: &'a dyn TokenSource,
    ) -> Result<Self> {
        let required = |var: &'static str| -> Result<String> {
            lookup(var)
                .filter(|v| !v.trim().is_empty())
                .with_context(|| format!("{var} is not set"))
        };
        Ok(Self::new(
            &required(crate::config::PROJECT)?,
            &required(FIRESTORE_COLLECTION)?,
            &required(CONSUMED_COLLECTION)?,
            http,
            tokens,
        ))
    }

    fn documents_url(&self, collection: &str) -> String {
        format!(
            "{FIRESTORE_URL}/projects/{}/databases/(default)/documents/{collection}",
            self.project
        )
    }

    /// A bearer header and the values an API error may echo. The token is
    /// never kept, logged or compared; it exists only on the wire.
    fn head(&self) -> Result<(String, Vec<String>)> {
        let token: Secret = self
            .tokens
            .token()
            .context("cannot read the service identity's token")?;
        let mut secrets = self.tokens.scrub_values();
        secrets.push(token.expose().to_string());
        secrets.push(self.project.clone());
        Ok((format!("Bearer {}", token.expose()), secrets))
    }

    /// List a whole collection, following page tokens. Documents that are not
    /// shaped like Firestore documents are skipped: the contract rejects them.
    fn list(&self, collection: &str) -> Result<Vec<RawSubmission>> {
        let (authorization, secrets) = self.head()?;
        let mut out = Vec::new();
        let mut page: Option<String> = None;
        let mut seen = HashSet::new();
        loop {
            // The collection URL has no query string, so the first parameter
            // opens it with `?`: appending `&pageToken` to the bare URL would
            // make the token part of the path and read a different collection
            // (issue #22).
            let mut url = format!(
                "{}?pageSize={FIRESTORE_PAGE_SIZE}",
                self.documents_url(collection)
            );
            if let Some(token) = &page {
                url.push_str(&format!("&pageToken={}", query_escape(token)));
            }
            let resp = self
                .http
                .get(
                    &url,
                    &[
                        ("Authorization", authorization.as_str()),
                        ("Content-Type", "application/json"),
                    ],
                )
                .map_err(|e| anyhow!("{}", scrub_remote(&e.to_string(), &refs(&secrets))))?;
            if resp.status != 200 {
                bail!("the Firestore list answered HTTP {}", resp.status);
            }
            let body: Value = serde_json::from_slice(&resp.body)
                .map_err(|_| anyhow!("the Firestore list was not JSON"))?;
            if let Some(docs) = body.get("documents").and_then(Value::as_array) {
                out.extend(docs.iter().filter_map(firestore_document));
            }
            match body
                .get("nextPageToken")
                .and_then(Value::as_str)
                .map(str::to_owned)
            {
                Some(token) if seen.insert(token.clone()) => page = Some(token),
                _ => break,
            }
        }
        Ok(out)
    }
}

impl SubmissionStore for FirestoreSubmissionStore<'_> {
    fn pending(&self) -> Result<Vec<RawSubmission>> {
        let consumed: HashSet<String> = self
            .list(&self.consumed_collection)?
            .into_iter()
            .map(|r| r.id)
            .collect();
        let mut out: Vec<RawSubmission> = self
            .list(&self.collection)?
            .into_iter()
            .filter(|r| !consumed.contains(&r.id))
            .collect();
        out.sort_by(queue_order);
        Ok(out)
    }

    fn mark_consumed(&self, ids: &[String], run_id: &str) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let (authorization, secrets) = self.head()?;
        let url = format!(
            "{}?documentId=",
            self.documents_url(&self.consumed_collection)
        );
        for id in ids {
            let body = serde_json::json!({
                "fields": {
                    "id": {"stringValue": id},
                    "run_id": {"stringValue": run_id},
                }
            });
            let bytes = serde_json::to_vec(&body).context("cannot render a consume marker")?;
            let resp = self
                .http
                .post(&HttpRequest {
                    url: format!("{url}{}", query_escape(id)),
                    headers: vec![
                        ("Authorization".to_string(), authorization.clone()),
                        ("Content-Type".to_string(), "application/json".to_string()),
                    ],
                    body: bytes,
                })
                .map_err(|e| anyhow!("{}", scrub_remote(&e.to_string(), &refs(&secrets))))?;
            match resp.status {
                // Created, or already marked: a repeated run consumes once.
                200 | 201 | 409 => {}
                _ => bail!("the Firestore consume mark answered HTTP {}", resp.status),
            }
        }
        Ok(())
    }
}
