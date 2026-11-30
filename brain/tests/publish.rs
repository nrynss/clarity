//! T6.4, offline: the Remote Config publisher and rollback against a faked
//! Remote Config API (a template, an ETag and a PUT check, never the network),
//! and the rollback record through the directory recorder.
//!
//! The fake behaves like the REST API in the one way that matters: a write
//! must carry the exact `If-Match` of the read or it is a conflict and the
//! template is unchanged.

use std::cell::{Cell, RefCell};

use clarity_brain::config::{Config, RemoteConfigTarget};
use clarity_brain::distiller::LabDistiller;
use clarity_brain::dry::{NoCredential, ReplayHttp};
use clarity_brain::publish::{
    DIRECTORY_TARGET, DirPublisher, PREVIOUS_SUFFIX, Published, Publisher, REMOTE_CONFIG_TARGET,
    Receipt, RemoteConfigPublisher, RollbackRecord, rollback_id,
};
use clarity_brain::record::{DirRecorder, Outcome, RunRecorder};
use clarity_brain::run::{RunSettings, Services, run_once};
use clarity_brain::submission::DirSubmissionStore;
use clarity_brain::triage::PassThroughTriage;
use clarity_lab::auth::TokenSource;
use clarity_lab::http::{Http, HttpRequest, HttpResponse};
use clarity_lab::secret::Secret;
use serde_json::{Map, Value, json};

const PROJECT: &str = "publish-test-project";
const PACK: &str = "definitions_pack";
const VERSION: &str = "definitions_version";
const TOKEN: &str = "publish-test-token";
const ETAG: &str = "\"etag-1\"";

fn api_url() -> String {
    format!("https://firebaseremoteconfig.googleapis.com/v1/projects/{PROJECT}/remoteConfig")
}

fn repo() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the brain sits in the workspace")
        .to_path_buf()
}

/// The service identity's token: not a credential, and never printed.
struct FixedToken;

impl TokenSource for FixedToken {
    fn token(&self) -> anyhow::Result<Secret> {
        Ok(Secret::new(TOKEN))
    }
}

fn target() -> RemoteConfigTarget {
    RemoteConfigTarget {
        pack_parameter: PACK.to_string(),
        version_parameter: VERSION.to_string(),
    }
}

#[derive(Clone, Debug)]
struct Seen {
    method: &'static str,
    url: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// A Remote Config template and its ETag, with the API's guarded write.
struct FakeRemoteConfig {
    template: RefCell<Value>,
    /// The ETag the next read reports; `None` is a response without one.
    etag: RefCell<Option<String>>,
    /// When set, the read reports this stale ETag while the write still
    /// expects the current one: a template changed by someone else.
    serve_stale_etag: RefCell<Option<String>>,
    put_status: Cell<u16>,
    put_body: RefCell<Vec<u8>>,
    /// Apply the next PUT, then report a transport error instead of its
    /// answer: a response lost after a successful write.
    lose_next_put: Cell<bool>,
    /// Fail the read with this 1-based number at the transport level.
    fail_get_on: Cell<Option<u32>>,
    /// Reads seen so far.
    gets: Cell<u32>,
    writes: Cell<u32>,
    seen: RefCell<Vec<Seen>>,
}

impl FakeRemoteConfig {
    fn new(template: Value) -> Self {
        FakeRemoteConfig {
            template: RefCell::new(template),
            etag: RefCell::new(Some(ETAG.to_string())),
            serve_stale_etag: RefCell::new(None),
            put_status: Cell::new(200),
            put_body: RefCell::new(Vec::new()),
            lose_next_put: Cell::new(false),
            fail_get_on: Cell::new(None),
            gets: Cell::new(0),
            writes: Cell::new(0),
            seen: RefCell::new(Vec::new()),
        }
    }

    fn requests(&self) -> Vec<Seen> {
        self.seen.borrow().clone()
    }

    fn puts(&self) -> Vec<Seen> {
        self.requests()
            .into_iter()
            .filter(|r| r.method == "PUT")
            .collect()
    }

    /// A parameter's default value, as the API would now return it.
    fn parameter(&self, key: &str) -> Option<String> {
        self.template
            .borrow()
            .pointer(&format!("/parameters/{key}/defaultValue/value"))
            .and_then(Value::as_str)
            .map(str::to_owned)
    }

    fn template(&self) -> Value {
        self.template.borrow().clone()
    }

    fn no_etag(&self) {
        *self.etag.borrow_mut() = None;
    }

    fn fail_puts(&self, status: u16, body: impl Into<Vec<u8>>) {
        self.put_status.set(status);
        *self.put_body.borrow_mut() = body.into();
    }

    fn lose_next_put(&self) {
        self.lose_next_put.set(true);
    }

    fn fail_get_number(&self, n: u32) {
        self.fail_get_on.set(Some(n));
    }
}

fn record(seen: &RefCell<Vec<Seen>>, method: &'static str, req: &HttpRequest) {
    seen.borrow_mut().push(Seen {
        method,
        url: req.url.clone(),
        headers: req.headers.clone(),
        body: req.body.clone(),
    });
}

/// Whether a request names gzip in `Accept-Encoding`, alone or in a list,
/// with or without a q-value.
fn asks_for_gzip(req: &HttpRequest) -> bool {
    req.headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("accept-encoding"))
        .flat_map(|(_, v)| v.split(','))
        .any(|coding| {
            coding
                .split(';')
                .next()
                .is_some_and(|c| c.trim().eq_ignore_ascii_case("gzip"))
        })
}

impl Http for FakeRemoteConfig {
    fn post(&self, _req: &HttpRequest) -> anyhow::Result<HttpResponse> {
        panic!("Remote Config is read and written, never POSTed")
    }

    fn get_with_headers(
        &self,
        url: &str,
        headers: &[(&str, &str)],
    ) -> anyhow::Result<(HttpResponse, Vec<(String, String)>)> {
        let req = HttpRequest {
            url: url.to_string(),
            headers: headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            body: Vec::new(),
        };
        record(&self.seen, "GET", &req);
        let n = self.gets.get() + 1;
        self.gets.set(n);
        if self.fail_get_on.get() == Some(n) {
            return Err(anyhow::anyhow!("the read failed at the transport level"));
        }
        let body = serde_json::to_vec(&*self.template.borrow()).unwrap();
        // Like the live API (T6.4a): the ETag is returned only to a request
        // that asks for gzip. Any other request gets the template, status
        // 200, and no ETag.
        let served = self
            .serve_stale_etag
            .borrow()
            .clone()
            .or_else(|| self.etag.borrow().clone())
            .filter(|_| asks_for_gzip(&req));
        let out = served
            .map(|e| vec![("ETag".to_string(), e)])
            .unwrap_or_default();
        Ok((HttpResponse { status: 200, body }, out))
    }

    fn put(&self, req: &HttpRequest) -> anyhow::Result<HttpResponse> {
        record(&self.seen, "PUT", req);
        let status = self.put_status.get();
        if status != 200 {
            return Ok(HttpResponse {
                status,
                body: self.put_body.borrow().clone(),
            });
        }
        // The API's guard: the write must carry the ETag the read returned.
        let if_match = req
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("if-match"))
            .map(|(_, v)| v.clone());
        if if_match.as_deref() != self.etag.borrow().as_deref() {
            return Ok(HttpResponse {
                status: 409,
                body: br#"{"error":{"status":"ABORTED","message":"etag mismatch"}}"#.to_vec(),
            });
        }
        let parsed: Value = serde_json::from_slice(&req.body).expect("the publisher sends JSON");
        *self.template.borrow_mut() = parsed;
        self.writes.set(self.writes.get() + 1);
        *self.etag.borrow_mut() = Some(format!("\"etag-{}\"", self.writes.get() + 1));
        if self.lose_next_put.take() {
            // Applied, but the answer never arrives.
            return Err(anyhow::anyhow!(
                "the connection reset while reading the answer"
            ));
        }
        Ok(HttpResponse {
            status: 200,
            body: Vec::new(),
        })
    }
}

fn conditions() -> Value {
    json!([{"name": "is_android", "expression": "app.platform == 'android'", "tagColor": "BLUE"}])
}

/// A `parameters` object from default values only.
fn parameters(pairs: &[(&str, &str)]) -> Value {
    let mut m = Map::new();
    for (key, value) in pairs {
        m.insert(
            (*key).to_string(),
            json!({"defaultValue": {"value": value}}),
        );
    }
    Value::Object(m)
}

/// A template with just these parameters.
fn bare(parameters: Value) -> Value {
    json!({"parameters": parameters})
}

/// A template with the two parameters this publisher owns, the previous pair,
/// one unrelated parameter and read-only fields the write must not echo.
fn template(current: Option<(&str, u32)>, previous: Option<(&str, u32)>) -> Value {
    let mut parameters = Map::new();
    parameters.insert(
        "welcome_message".to_string(),
        json!({"defaultValue": {"value": "hello"}}),
    );
    if let Some((text, v)) = current {
        parameters.insert(PACK.to_string(), json!({"defaultValue": {"value": text}}));
        parameters.insert(
            VERSION.to_string(),
            json!({"defaultValue": {"value": v.to_string()}}),
        );
    }
    if let Some((text, v)) = previous {
        parameters.insert(
            format!("{PACK}{PREVIOUS_SUFFIX}"),
            json!({"defaultValue": {"value": text}}),
        );
        parameters.insert(
            format!("{VERSION}{PREVIOUS_SUFFIX}"),
            json!({"defaultValue": {"value": v.to_string()}}),
        );
    }
    json!({
        "parameters": Value::Object(parameters),
        "conditions": conditions(),
        "parameterGroups": {},
        "version": {"versionNumber": "7", "updateTime": "2026-11-15T00:00:00Z"},
    })
}

fn publisher<'a>(fake: &'a FakeRemoteConfig, tokens: &'a FixedToken) -> RemoteConfigPublisher<'a> {
    RemoteConfigPublisher::new(PROJECT, &target(), fake, tokens)
}

/// The version a run read and merged over.
fn base(version: u32, text: &str) -> Published {
    Published {
        version,
        text: text.to_string(),
    }
}

#[test]
fn a_publish_writes_the_pack_and_version_and_keeps_the_previous_pair() {
    let fake = FakeRemoteConfig::new(template(Some(("v1-pack", 1)), None));
    let tokens = FixedToken;
    let receipt = publisher(&fake, &tokens)
        .publish(Some(&base(1, "v1-pack")), 2, "v2-pack")
        .expect("published");

    assert_eq!(
        receipt,
        Receipt {
            target: REMOTE_CONFIG_TARGET.to_string(),
            version: 2,
        }
    );
    assert_eq!(fake.parameter(PACK).as_deref(), Some("v2-pack"));
    assert_eq!(fake.parameter(VERSION).as_deref(), Some("2"));
    assert_eq!(
        fake.parameter(&format!("{PACK}{PREVIOUS_SUFFIX}"))
            .as_deref(),
        Some("v1-pack"),
        "the replaced version is kept for rollback"
    );
    assert_eq!(
        fake.parameter(&format!("{VERSION}{PREVIOUS_SUFFIX}"))
            .as_deref(),
        Some("1")
    );

    // Everything this publisher does not own is passed through unchanged,
    // and the read-only fields of the read are not written back.
    let written = fake.template();
    assert_eq!(fake.parameter("welcome_message").as_deref(), Some("hello"));
    assert_eq!(written["conditions"], conditions());
    assert_eq!(written["parameterGroups"], json!({}));
    assert!(
        written.get("version").is_none(),
        "the read-only version field is not part of the writable template"
    );

    // One read, one guarded write, with the token never in a record and the
    // exact ETag the read returned.
    let requests = fake.requests();
    assert_eq!(
        requests.iter().map(|r| r.method).collect::<Vec<_>>(),
        ["GET", "PUT"]
    );
    assert_eq!(requests[0].url, api_url());
    let auth = format!("Bearer {TOKEN}");
    assert_eq!(requests[0].header("Authorization"), Some(auth.as_str()));
    let put = &requests[1];
    assert_eq!(put.url, api_url());
    assert_eq!(put.header("If-Match"), Some(ETAG));
    assert_eq!(put.header("Content-Type"), Some("application/json"));
    assert_eq!(put.header("Authorization"), Some(auth.as_str()));
    let sent: Value = serde_json::from_slice(&put.body).expect("the write body is JSON");
    assert_eq!(sent, written, "the write carries the writable template");
    assert_eq!(sent["parameters"][PACK]["defaultValue"]["value"], "v2-pack");
}

#[test]
fn a_first_publish_leaves_no_previous_pair() {
    // No current version: there is nothing to roll back to, so any stale pair
    // is removed rather than left to promise a rollback.
    let stale_pack = format!("{PACK}{PREVIOUS_SUFFIX}");
    let stale_version = format!("{VERSION}{PREVIOUS_SUFFIX}");
    let fake = FakeRemoteConfig::new(bare(parameters(&[
        (&stale_pack, "stale-pack"),
        (&stale_version, "4"),
    ])));
    let tokens = FixedToken;
    let receipt = publisher(&fake, &tokens)
        .publish(None, 1, "v1-pack")
        .expect("published");
    assert_eq!(receipt.version, 1);
    assert_eq!(fake.parameter(PACK).as_deref(), Some("v1-pack"));
    assert_eq!(fake.parameter(VERSION).as_deref(), Some("1"));
    assert_eq!(fake.parameter(&format!("{PACK}{PREVIOUS_SUFFIX}")), None);
    assert_eq!(fake.parameter(&format!("{VERSION}{PREVIOUS_SUFFIX}")), None);
    assert_eq!(fake.puts().len(), 1);
}

#[test]
fn the_previous_parameters_follow_the_configured_names() {
    let fake = FakeRemoteConfig::new(bare(parameters(&[
        ("my_pack", "old-pack"),
        ("my_version", "3"),
    ])));
    let tokens = FixedToken;
    let custom = RemoteConfigTarget {
        pack_parameter: "my_pack".to_string(),
        version_parameter: "my_version".to_string(),
    };
    RemoteConfigPublisher::new(PROJECT, &custom, &fake, &tokens)
        .publish(Some(&base(3, "old-pack")), 4, "new-pack")
        .expect("published");
    assert_eq!(fake.parameter("my_pack").as_deref(), Some("new-pack"));
    assert_eq!(fake.parameter("my_version").as_deref(), Some("4"));
    assert_eq!(
        fake.parameter("my_pack_previous").as_deref(),
        Some("old-pack")
    );
    assert_eq!(fake.parameter("my_version_previous").as_deref(), Some("3"));
}

#[test]
fn a_rollback_restores_the_previous_version_byte_for_byte() {
    let previous = "{\n  \"version\": 1,\n  \"families\": [\"one\"]\n}\n";
    let current = "{\n  \"version\": 2,\n  \"families\": [\"one\", \"two\"]\n}\n";
    let fake = FakeRemoteConfig::new(template(Some((current, 2)), Some((previous, 1))));
    let tokens = FixedToken;
    let receipt = publisher(&fake, &tokens).rollback().expect("rolled back");

    assert_eq!(receipt.target, REMOTE_CONFIG_TARGET);
    assert_eq!(receipt.from, 2);
    assert_eq!(receipt.to, 1);
    assert_eq!(receipt.restored_bytes, previous.len());
    assert_eq!(
        receipt.text, previous,
        "the exact bytes that were published"
    );
    assert_eq!(fake.parameter(PACK).as_deref(), Some(previous));
    assert_eq!(fake.parameter(VERSION).as_deref(), Some("1"));
    assert_eq!(
        fake.parameter(&format!("{PACK}{PREVIOUS_SUFFIX}"))
            .as_deref(),
        Some(current),
        "the version rolled away from becomes the new previous"
    );
    assert_eq!(
        fake.parameter(&format!("{VERSION}{PREVIOUS_SUFFIX}"))
            .as_deref(),
        Some("2")
    );
    // One read, one write, and everything else is preserved.
    assert_eq!(fake.puts().len(), 1, "a rollback is one request");
    assert_eq!(fake.template()["conditions"], conditions());
    assert_eq!(fake.parameter("welcome_message").as_deref(), Some("hello"));
}

#[test]
fn a_publish_refuses_a_version_not_above_the_current_one() {
    for claimed in [1, 2] {
        let fake = FakeRemoteConfig::new(template(Some(("v2-pack", 2)), None));
        let tokens = FixedToken;
        let err = publisher(&fake, &tokens)
            .publish(Some(&base(2, "v2-pack")), claimed, "some-pack")
            .expect_err("refused");
        assert!(err.to_string().contains("not above"), "{err}");
        assert!(fake.puts().is_empty(), "nothing was written");
        assert_eq!(
            fake.parameter(VERSION).as_deref(),
            Some("2"),
            "the template is untouched"
        );
    }
}

#[test]
fn a_publish_refuses_when_the_live_version_is_not_the_base_it_read() {
    // #23: a run reads the published version, merges over it, and publishes
    // after its model calls. A rollback in that window must not be undone by
    // the run's write.
    let fake = FakeRemoteConfig::new(template(Some(("v2-pack", 2)), None));
    let tokens = FixedToken;
    let publisher = publisher(&fake, &tokens);
    let base = publisher.current().unwrap().unwrap();
    assert_eq!(base.version, 2);

    // The operator rolls back while the run's calls are in flight: current is
    // v1, and the v2 the candidate was merged over is the previous slot.
    *fake.template.borrow_mut() = template(Some(("v1-pack", 1)), Some(("v2-pack", 2)));
    let err = publisher
        .publish(Some(&base), 3, "v3-pack")
        .expect_err("refused");
    assert!(
        err.to_string().contains("changed since this run read it"),
        "{err}"
    );
    assert!(fake.puts().is_empty(), "nothing was written");
    assert_eq!(fake.parameter(PACK).as_deref(), Some("v1-pack"));
    assert_eq!(fake.parameter(VERSION).as_deref(), Some("1"));
}

#[test]
fn a_lost_answer_after_a_successful_write_is_a_publish_not_a_failure() {
    // #35: the PUT was applied but its answer was lost. A re-read shows the
    // exact version and pack that were sent, so the publish is reported done.
    let fake = FakeRemoteConfig::new(template(Some(("v1-pack", 1)), None));
    fake.lose_next_put();
    let tokens = FixedToken;
    let receipt = publisher(&fake, &tokens)
        .publish(Some(&base(1, "v1-pack")), 2, "v2-pack")
        .expect("the re-read proves the write landed");
    assert_eq!(receipt.version, 2);
    assert_eq!(fake.parameter(PACK).as_deref(), Some("v2-pack"));
    assert_eq!(fake.parameter(VERSION).as_deref(), Some("2"));
    assert_eq!(fake.puts().len(), 1, "the write was sent once");
    assert!(
        fake.requests().iter().filter(|r| r.method == "GET").count() >= 2,
        "the template was read again after the lost answer"
    );
}

#[test]
fn a_lost_publish_answer_records_the_version_and_consumes_the_batch() {
    // #35 end to end: the write lands and its answer is lost, but the run
    // records `published` and settles the batch rather than leaving it to be
    // paid for again.
    let tmp = tempfile::tempdir().unwrap();
    let subs = tmp.path().join("submissions");
    std::fs::create_dir_all(&subs).unwrap();
    let brain = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for entry in std::fs::read_dir(brain.join("tests/fixtures/submissions")).unwrap() {
        let p = entry.unwrap().path();
        std::fs::copy(&p, subs.join(p.file_name().unwrap())).unwrap();
    }
    let v1_text = std::fs::read_to_string(repo().join("definitions/v1.json")).unwrap();
    let fake = FakeRemoteConfig::new(template(Some((&v1_text, 1)), None));
    fake.lose_next_put();
    let tokens = FixedToken;
    let publisher = publisher(&fake, &tokens);
    let http = ReplayHttp::new(
        200,
        std::fs::read(brain.join("tests/fixtures/answer-v2.sse")).unwrap(),
    );
    let cfg = Config {
        project: PROJECT.to_string(),
        location: "global".to_string(),
        distiller_model: clarity_lab::request::MODEL.to_string(),
        triage_model: "test-triage-model".to_string(),
        remote_config: target(),
        max_usd_per_run: 5.0,
        max_output_tokens: clarity_lab::request::DEFAULT_MAX_OUTPUT_TOKENS,
        max_submissions_per_run: 50,
        prompts: repo().join("lab/prompts"),
        submissions_prompt: repo().join("brain/prompts/submissions.md"),
        testset: repo().join("testset/messages.jsonl"),
        allowlist: repo().join("testset/allowlist.json"),
        removals: repo().join("lab/runs"),
    };
    let distiller = LabDistiller::new(&cfg, &http, &NoCredential).unwrap();
    let store = DirSubmissionStore::new(subs.clone());
    let recorder = DirRecorder {
        root: tmp.path().join("records"),
    };
    let report = run_once(
        &cfg,
        &Services {
            store: &store,
            triage: &PassThroughTriage,
            distiller: &distiller,
            publisher: &publisher,
            recorder: &recorder,
        },
        &RunSettings {
            run_id: "run-lost".to_string(),
            started_at: "2026-11-15T09:00:00Z".to_string(),
            dry_run: false,
        },
    )
    .expect("the run records");
    assert_eq!(
        report.record.outcome,
        Outcome::Published {
            version: 2,
            target: REMOTE_CONFIG_TARGET.to_string(),
        }
    );
    assert_eq!(fake.parameter(VERSION).as_deref(), Some("2"));
    let consumed = std::fs::read_to_string(subs.join("consumed.jsonl")).unwrap();
    for id in ["sub-0001", "sub-0002", "sub-0003", "sub-0004", "sub-0005"] {
        assert!(consumed.contains(id), "{id} was not settled:\n{consumed}");
    }
}

#[test]
fn a_lost_answer_with_an_unreadable_template_says_the_write_may_have_landed() {
    // #35: if the re-read also fails, the record must not claim more than is
    // known: the write may have been applied.
    let fake = FakeRemoteConfig::new(template(Some(("v1-pack", 1)), None));
    fake.lose_next_put();
    fake.fail_get_number(2); // the initial read succeeds, the re-read fails
    let tokens = FixedToken;
    let err = publisher(&fake, &tokens)
        .publish(Some(&base(1, "v1-pack")), 2, "v2-pack")
        .expect_err("the publish cannot be confirmed");
    let text = format!("{err:#}");
    assert!(text.contains("may have been applied"), "{text}");
    assert!(
        fake.requests().iter().filter(|r| r.method == "GET").count() >= 2,
        "a re-read was attempted"
    );
}

#[test]
fn highest_known_counts_the_version_kept_for_rollback() {
    // #25: after a rollback v3 sits in the previous slot with the number a
    // new pack would otherwise reuse.
    let fake = FakeRemoteConfig::new(template(Some(("v2-pack", 2)), Some(("v3-pack", 3))));
    let tokens = FixedToken;
    assert_eq!(publisher(&fake, &tokens).highest_known().unwrap(), Some(3));

    // The directory publisher has no previous slot: its highest is current.
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("v2.json"), "{}").unwrap();
    let dir = DirPublisher {
        seed: None,
        dir: tmp.path().to_path_buf(),
    };
    assert_eq!(dir.highest_known().unwrap(), Some(2));
}

#[test]
fn a_template_without_an_etag_is_refused() {
    let fake = FakeRemoteConfig::new(template(Some(("v1-pack", 1)), None));
    fake.no_etag();
    let tokens = FixedToken;
    let err = publisher(&fake, &tokens)
        .publish(Some(&base(1, "v1-pack")), 2, "v2-pack")
        .expect_err("refused without an ETag");
    assert!(err.to_string().contains("ETag"), "{err}");
    assert!(
        fake.puts().is_empty(),
        "nothing was written without If-Match"
    );
}

#[test]
fn the_read_and_the_write_ask_for_gzip_as_the_live_api_requires() {
    // The live API answers 200 without an ETag unless the request sends
    // `Accept-Encoding: gzip` (T6.5's first deployed run found it). The fake
    // does the same, so a publisher that does not ask can never write.
    let fake = FakeRemoteConfig::new(template(Some(("v1-pack", 1)), None));
    let tokens = FixedToken;
    let publisher = publisher(&fake, &tokens);
    let current = publisher
        .current()
        .expect("the read gets its ETag")
        .expect("a version is published");
    assert_eq!(current.version, 1);
    publisher
        .publish(Some(&base(1, "v1-pack")), 2, "v2-pack")
        .expect("publishes");
    publisher.rollback().expect("rolls back");

    let requests = fake.requests();
    assert!(requests.iter().any(|r| r.method == "GET"));
    assert_eq!(fake.puts().len(), 2);
    for r in &requests {
        assert_eq!(
            r.header("Accept-Encoding"),
            Some("gzip"),
            "every {} asks for gzip",
            r.method
        );
    }

    // The fake itself: a read that does not ask gets the template and no
    // ETag, exactly what the live API returned.
    let (resp, headers) = fake
        .get_with_headers(&api_url(), &[("Authorization", "Bearer x")])
        .unwrap();
    assert_eq!(resp.status, 200);
    assert!(headers.is_empty(), "no ETag without gzip");
    let (_, headers) = fake
        .get_with_headers(
            &api_url(),
            &[
                ("Authorization", "Bearer x"),
                ("Accept-Encoding", "gzip;q=1.0, identity;q=0.5"),
            ],
        )
        .unwrap();
    assert_eq!(headers.len(), 1, "an ETag with gzip in a list");
}

#[test]
fn an_etag_conflict_is_an_error_and_writes_nothing() {
    // The read reports one ETag and the template carries another: someone
    // else wrote between the two. A 409 is a conflict, not an overwrite.
    let fake = FakeRemoteConfig::new(template(Some(("v1-pack", 1)), None));
    *fake.serve_stale_etag.borrow_mut() = Some("\"etag-stale\"".to_string());
    let tokens = FixedToken;
    let err = publisher(&fake, &tokens)
        .publish(Some(&base(1, "v1-pack")), 2, "v2-pack")
        .expect_err("refused");
    assert!(err.to_string().contains("etag conflict"), "{err}");
    assert_eq!(fake.puts().len(), 1, "the write was attempted and refused");
    assert_eq!(fake.parameter(PACK).as_deref(), Some("v1-pack"));
}

#[test]
fn a_rollback_without_a_previous_version_refuses_and_writes_nothing() {
    let fake = FakeRemoteConfig::new(template(Some(("v1-pack", 1)), None));
    let tokens = FixedToken;
    let err = publisher(&fake, &tokens).rollback().expect_err("refused");
    assert!(err.to_string().contains("no previous version"), "{err}");
    assert!(fake.puts().is_empty(), "nothing was written");
    assert_eq!(fake.requests().len(), 1, "only the read happened");

    // And with neither pair, the error names the missing current version.
    let empty = FakeRemoteConfig::new(json!({"parameters": {}}));
    let err = publisher(&empty, &tokens).rollback().expect_err("refused");
    assert!(err.to_string().contains("no published version"), "{err}");
    assert!(empty.puts().is_empty());
}

#[test]
fn a_half_written_template_is_an_error_never_an_empty_publisher() {
    let half = [
        (parameters(&[(PACK, "v1-pack")]), "a pack without a version"),
        (parameters(&[(VERSION, "1")]), "a version without a pack"),
        (
            parameters(&[(PACK, "v1-pack"), (VERSION, "two")]),
            "a version that is not a number",
        ),
    ];
    for (parameters, what) in half {
        let fake = FakeRemoteConfig::new(bare(parameters));
        let tokens = FixedToken;
        let err = publisher(&fake, &tokens).current().expect_err(what);
        assert!(!err.to_string().is_empty(), "{what} is reported");
        assert!(fake.puts().is_empty());
    }

    // A half previous pair does not break `current`, but it does break
    // rollback: it promises a version it cannot restore.
    let half_previous = format!("{PACK}{PREVIOUS_SUFFIX}");
    let fake = FakeRemoteConfig::new(bare(parameters(&[
        (PACK, "v2-pack"),
        (VERSION, "2"),
        (&half_previous, "v1-pack"),
    ])));
    let tokens = FixedToken;
    let p = publisher(&fake, &tokens);
    assert_eq!(p.current().unwrap().unwrap().version, 2);
    let err = p.rollback().expect_err("refused");
    assert!(err.to_string().contains("previous pack parameter"), "{err}");
    assert!(fake.puts().is_empty());

    // An empty current pair with an empty previous pair is no version at all.
    let fake = FakeRemoteConfig::new(bare(parameters(&[])));
    assert_eq!(publisher(&fake, &tokens).current().unwrap(), None);
}

#[test]
fn an_api_error_is_reported_without_the_token_or_the_project_id() {
    let fake = FakeRemoteConfig::new(template(Some(("v1-pack", 1)), None));
    fake.fail_puts(
        403,
        format!(
            r#"{{"error":{{"code":403,"message":"forbidden for {PROJECT} with {TOKEN} at projects/{PROJECT}"}}}}"#
        ),
    );
    let tokens = FixedToken;
    let err = publisher(&fake, &tokens)
        .publish(Some(&base(1, "v1-pack")), 2, "v2-pack")
        .expect_err("refused");
    let text = format!("{err:#}");
    assert!(text.contains("403"), "{text}");
    assert!(!text.contains(TOKEN), "the token is scrubbed: {text}");
    assert!(
        !text.contains(PROJECT),
        "the project id is scrubbed: {text}"
    );
    assert_eq!(
        fake.parameter(PACK).as_deref(),
        Some("v1-pack"),
        "the template is unchanged"
    );
}

#[test]
fn a_receipt_names_the_target_never_a_path() {
    let fake = FakeRemoteConfig::new(template(Some(("v1-pack", 1)), None));
    let tokens = FixedToken;
    let remote = publisher(&fake, &tokens)
        .publish(Some(&base(1, "v1-pack")), 2, "v2-pack")
        .expect("published");
    assert_eq!(remote.target, REMOTE_CONFIG_TARGET);
    assert!(!remote.target.contains('/'), "{}", remote.target);

    let tmp = tempfile::tempdir().unwrap();
    let dir = DirPublisher {
        seed: None,
        dir: tmp.path().join("published"),
    };
    let receipt = dir.publish(None, 1, "v1-pack").expect("written");
    assert_eq!(receipt.target, DIRECTORY_TARGET);
    assert!(
        !receipt.target.contains(tmp.path().to_str().unwrap()),
        "the receipt holds no path: {}",
        receipt.target
    );
}

#[test]
fn a_rollback_writes_the_record_and_the_restored_pack() {
    let previous = "{\n  \"version\": 1,\n  \"families\": []\n}\n";
    let current = "{\n  \"version\": 2,\n  \"families\": []\n}\n";
    let fake = FakeRemoteConfig::new(template(Some((current, 2)), Some((previous, 1))));
    let tokens = FixedToken;
    let receipt = publisher(&fake, &tokens).rollback().expect("rolled back");

    let at = "2026-11-15T10:00:00Z";
    let record = RollbackRecord::new(
        at,
        "release-owner",
        "the new family fired on genuine messages",
        &receipt,
    );
    let id = rollback_id(at);
    assert_eq!(id, "rollback-20261115T100000Z");

    let tmp = tempfile::tempdir().unwrap();
    let recorder = DirRecorder {
        root: tmp.path().join("records"),
    };
    let files = record.files(&receipt.text).expect("the record renders");
    let location = recorder.record(&id, &files).expect("the record is written");
    assert_eq!(
        location,
        tmp.path().join("records").join(&id).display().to_string()
    );

    let json: Value = serde_json::from_slice(
        &std::fs::read(tmp.path().join("records").join(&id).join("rollback.json")).unwrap(),
    )
    .expect("rollback.json is JSON");
    assert_eq!(json["record_format"], 1);
    assert_eq!(json["at"], at);
    assert_eq!(json["by"], "release-owner");
    assert_eq!(json["why"], "the new family fired on genuine messages");
    assert_eq!(json["from"], 2);
    assert_eq!(json["to"], 1);
    assert_eq!(json["target"], REMOTE_CONFIG_TARGET);
    assert_eq!(json["restored_bytes"], previous.len());
    assert_eq!(
        std::fs::read(tmp.path().join("records").join(&id).join("v1.json")).unwrap(),
        previous.as_bytes(),
        "the restored pack is kept byte for byte beside the record"
    );
}
