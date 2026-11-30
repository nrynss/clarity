//! T6.2a: the Firestore submission store and the Cloud Storage run recorder,
//! offline against faked REST APIs. Every run here uses the repository's gate
//! inputs and a recorded model answer; the cloud fakes replace only the two
//! services this task adds. The directory backends run the same scenarios, and
//! the records are compared byte for byte.

mod support;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use clarity_brain::config::{Config, PROJECT as PROJECT_VAR, RemoteConfigTarget};
use clarity_brain::distiller::LabDistiller;
use clarity_brain::dry::{NoCredential, ReplayHttp};
use clarity_brain::publish::DirPublisher;
use clarity_brain::record::{
    CloudStorageRecorder, DirRecorder, RECORD_PREFIX, RecordFile, RunRecorder, STORAGE_BUCKET,
};
use clarity_brain::run::{RunReport, RunSettings, Services, run_once};
use clarity_brain::submission::{
    CONSUMED_COLLECTION as CONSUMED_VAR, DirSubmissionStore, FIRESTORE_COLLECTION as SUBS_VAR,
    FIRESTORE_PAGE_SIZE, FirestoreSubmissionStore, RawSubmission, SubmissionStore, accept,
};
use clarity_brain::triage::PassThroughTriage;
use serde_json::{Value, json};
use tempfile::TempDir;

use support::{BUCKET, CONSUMED, FakeCloud, FixedToken, PROJECT, SUBS, document, query, unescape};

const STARTED_AT: &str = "2026-11-15T09:00:00Z";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the brain sits in the workspace")
        .to_path_buf()
}

/// The published version these tests extend: v1 alone, copied into `dir`.
/// `definitions/` itself now also holds v2 (T6.6's loop), and a seed of the
/// whole directory would make every run extend v2 instead.
fn seed_v1(dir: &std::path::Path) -> std::path::PathBuf {
    let seed = dir.join("seed-v1");
    std::fs::create_dir_all(&seed).unwrap();
    std::fs::copy(repo().join("definitions/v1.json"), seed.join("v1.json")).unwrap();
    seed
}

fn brain_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn config(max_usd: f64) -> Config {
    let repo = repo();
    Config {
        project: PROJECT.to_string(),
        location: clarity_lab::request::LOCATION.to_string(),
        distiller_model: clarity_lab::request::MODEL.to_string(),
        triage_model: "test-triage-model".to_string(),
        remote_config: RemoteConfigTarget {
            pack_parameter: "definitions_pack".to_string(),
            version_parameter: "definitions_version".to_string(),
        },
        max_usd_per_run: max_usd,
        max_output_tokens: clarity_lab::request::DEFAULT_MAX_OUTPUT_TOKENS,
        max_submissions_per_run: 50,
        prompts: repo.join("lab/prompts"),
        submissions_prompt: brain_dir().join("prompts/submissions.md"),
        testset: repo.join("testset/messages.jsonl"),
        allowlist: repo.join("testset/allowlist.json"),
        removals: repo.join("lab/runs"),
    }
}

/// The five committed submission documents, as plain JSON with their ids.
fn fixtures() -> Vec<(String, Value)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(brain_dir().join("tests/fixtures/submissions")).unwrap() {
        let path = e.unwrap().path();
        let id = path.file_stem().unwrap().to_str().unwrap().to_string();
        let doc: Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).expect("a fixture is JSON");
        out.push((id, doc));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn answer() -> Vec<u8> {
    std::fs::read(brain_dir().join("tests/fixtures/answer-v2.sse")).expect("the fixture answer")
}

/// One set of cloud fakes with the fixture queue already loaded.
struct Scenario {
    tmp: TempDir,
    cloud: FakeCloud,
    tokens: FixedToken,
}

impl Scenario {
    fn new() -> Self {
        Self::with_documents(
            fixtures()
                .into_iter()
                .map(|(id, doc)| document(&id, &doc))
                .collect(),
        )
    }

    fn with_documents(docs: Vec<Value>) -> Self {
        Scenario {
            tmp: tempfile::tempdir().expect("a scratch directory"),
            cloud: FakeCloud::new(docs),
            tokens: FixedToken,
        }
    }

    fn published(&self) -> PathBuf {
        self.tmp.path().join("published")
    }

    fn run(&self, cfg: &Config, http: &ReplayHttp, run_id: &str) -> RunReport {
        let store =
            FirestoreSubmissionStore::new(PROJECT, SUBS, CONSUMED, &self.cloud, &self.tokens);
        let recorder = CloudStorageRecorder::new(BUCKET, "", &self.cloud, &self.tokens);
        let distiller = LabDistiller::new(cfg, http, &NoCredential).expect("the distiller builds");
        let publisher = DirPublisher {
            seed: Some(seed_v1(self.tmp.path())),
            dir: self.published(),
        };
        run_once(
            cfg,
            &Services {
                store: &store,
                triage: &PassThroughTriage,
                distiller: &distiller,
                publisher: &publisher,
                recorder: &recorder,
            },
            &RunSettings {
                run_id: run_id.to_string(),
                started_at: STARTED_AT.to_string(),
                dry_run: false,
            },
        )
        .expect("the cloud-backed run records")
    }
}

/// The same run over `DirSubmissionStore` and `DirRecorder`.
struct Directory {
    tmp: TempDir,
}

impl Directory {
    fn new() -> Self {
        let tmp = tempfile::tempdir().expect("a scratch directory");
        let subs = tmp.path().join("submissions");
        std::fs::create_dir_all(&subs).unwrap();
        for (id, doc) in fixtures() {
            std::fs::write(subs.join(format!("{id}.json")), doc.to_string()).unwrap();
        }
        Directory { tmp }
    }

    fn run(&self, cfg: &Config, http: &ReplayHttp, run_id: &str) -> RunReport {
        let store =
            clarity_brain::submission::DirSubmissionStore::new(self.tmp.path().join("submissions"));
        let recorder = DirRecorder {
            root: self.tmp.path().join("records"),
        };
        let distiller = LabDistiller::new(cfg, http, &NoCredential).expect("the distiller builds");
        let publisher = DirPublisher {
            seed: Some(seed_v1(self.tmp.path())),
            dir: self.tmp.path().join("published"),
        };
        run_once(
            cfg,
            &Services {
                store: &store,
                triage: &PassThroughTriage,
                distiller: &distiller,
                publisher: &publisher,
                recorder: &recorder,
            },
            &RunSettings {
                run_id: run_id.to_string(),
                started_at: STARTED_AT.to_string(),
                dry_run: false,
            },
        )
        .expect("the directory-backed run records")
    }

    fn consumed(&self) -> Vec<String> {
        let text = std::fs::read_to_string(self.tmp.path().join("submissions/consumed.jsonl"))
            .unwrap_or_default();
        let mut ids: Vec<String> = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| {
                serde_json::from_str::<Value>(l).unwrap()["id"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        ids.sort();
        ids
    }

    fn record_file(&self, run_id: &str, name: &str) -> Vec<u8> {
        std::fs::read(self.tmp.path().join("records").join(run_id).join(name)).unwrap()
    }
}

fn sorted(ids: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
    out.sort();
    out
}

#[test]
fn firestore_documents_and_directory_files_yield_the_same_pending_queue() {
    let scenario = Scenario::new();
    let store =
        FirestoreSubmissionStore::new(PROJECT, SUBS, CONSUMED, &scenario.cloud, &scenario.tokens);
    let from_cloud = store.pending().expect("the Firestore list works");
    let dir = Directory::new();
    let store =
        clarity_brain::submission::DirSubmissionStore::new(dir.tmp.path().join("submissions"));
    let from_dir = store.pending().expect("the directory list works");

    assert_eq!(
        from_cloud, from_dir,
        "typed values become the same plain JSON"
    );
    assert_eq!(from_cloud.len(), 5);
    assert!(scenario.cloud.every_call_uses_the_service_identity());
    // Both collections were read, and the project came from configuration.
    let gets = scenario.cloud.calls("GET");
    assert_eq!(gets.len(), 2);
    assert!(gets.iter().all(|g| g.url.contains(PROJECT)));
    assert!(gets.iter().any(|g| g.url.contains(SUBS)));
    assert!(gets.iter().any(|g| g.url.contains(CONSUMED)));
}

#[test]
fn a_paged_firestore_list_yields_every_document_once() {
    let mut scenario = Scenario::new();
    // Five submissions over three pages; the empty marker collection needs one.
    scenario.cloud.page_size = Some(2);
    let store =
        FirestoreSubmissionStore::new(PROJECT, SUBS, CONSUMED, &scenario.cloud, &scenario.tokens);
    let docs = store.pending().expect("the pages are followed");
    assert_eq!(docs.len(), 5, "every document is returned");
    let mut ids: Vec<&str> = docs.iter().map(|d| d.id.as_str()).collect();
    ids.sort();
    assert_eq!(
        ids,
        ["sub-0001", "sub-0002", "sub-0003", "sub-0004", "sub-0005"]
    );
    assert_eq!(
        ids.len(),
        ids.iter().collect::<std::collections::HashSet<_>>().len(),
        "no document is returned twice"
    );

    let gets = scenario.cloud.calls("GET");
    assert_eq!(
        gets.len(),
        4,
        "one page of markers and three of submissions"
    );
    // Every list asks for an explicit page size, and a next page carries its
    // token in the query string: the path still ends at the collection.
    let size = FIRESTORE_PAGE_SIZE.to_string();
    for get in &gets {
        assert_eq!(
            query(&get.url, "pageSize").as_deref(),
            Some(size.as_str()),
            "{url} names its page size in the query",
            url = get.url
        );
        assert!(
            get.url.split_once('?').is_some(),
            "{url} is a query, not a path suffix",
            url = get.url
        );
    }
    let submission_pages: Vec<String> = gets
        .iter()
        .filter(|g| g.url.contains(SUBS))
        .map(|g| query(&g.url, "pageToken").unwrap_or_default())
        .collect();
    assert_eq!(submission_pages, ["", "page-2", "page-3"]);
}

#[test]
fn a_consumed_document_on_a_later_marker_page_is_not_pending() {
    let mut scenario = Scenario::new();
    scenario.cloud.page_size = Some(2);
    let store =
        FirestoreSubmissionStore::new(PROJECT, SUBS, CONSUMED, &scenario.cloud, &scenario.tokens);
    store
        .mark_consumed(
            &[
                "sub-0001".to_string(),
                "sub-0003".to_string(),
                "sub-0005".to_string(),
            ],
            "run-marks",
        )
        .expect("the markers are written");

    let pending: Vec<String> = store.pending().unwrap().into_iter().map(|r| r.id).collect();
    assert_eq!(
        pending,
        sorted(&["sub-0002", "sub-0004"]),
        "a marker on page 2 hides its submission"
    );
    let gets = scenario.cloud.calls("GET");
    assert_eq!(gets.len(), 5, "three submission pages and two marker pages");
    let marker_pages: Vec<bool> = gets
        .iter()
        .filter(|g| g.url.contains(CONSUMED))
        .map(|g| query(&g.url, "pageToken").as_deref() == Some("page-2"))
        .collect();
    assert_eq!(marker_pages, [false, true]);
}

/// A fixture document with its `created_at` replaced, or with the field
/// removed when `None`, so a queue can be built in any order.
fn fixture_at(index: usize, created_at: Option<&str>) -> Value {
    let mut doc = fixtures()[index].1.clone();
    let fields = doc.as_object_mut().expect("a fixture is an object");
    match created_at {
        Some(value) => {
            fields.insert("created_at".to_string(), Value::String(value.to_string()));
        }
        None => {
            fields.remove("created_at");
        }
    }
    doc
}

fn firestore_queue(docs: &[(&str, Value)]) -> Vec<String> {
    let cloud = FakeCloud::new(
        docs.iter()
            .map(|(id, doc)| document(id, doc))
            .collect::<Vec<_>>(),
    );
    let store = FirestoreSubmissionStore::new(PROJECT, SUBS, CONSUMED, &cloud, &FixedToken);
    store
        .pending()
        .expect("the Firestore list works")
        .into_iter()
        .map(|r| r.id)
        .collect()
}

fn directory_queue(docs: &[(&str, Value)]) -> Vec<String> {
    let tmp = tempfile::tempdir().expect("a scratch directory");
    let dir = tmp.path().join("submissions");
    std::fs::create_dir_all(&dir).unwrap();
    for (id, doc) in docs {
        std::fs::write(dir.join(format!("{id}.json")), doc.to_string()).unwrap();
    }
    DirSubmissionStore::new(dir)
        .pending()
        .expect("the directory list works")
        .into_iter()
        .map(|r| r.id)
        .collect()
}

#[test]
fn the_pending_queue_orders_by_the_parsed_timestamp_not_its_text() {
    // These values are written in text order, which is the wrong order: as
    // strings, `.250000Z` sorts before `.250001Z` and both sort before `05Z`.
    // As instants, the whole second is oldest and the two `.25` forms are the
    // same moment, so their ids break the tie.
    let docs = [
        (
            "sub-equal-b",
            fixture_at(0, Some("2026-11-15T10:00:05.250000Z")),
        ),
        (
            "sub-fraction",
            fixture_at(1, Some("2026-11-15T10:00:05.250001Z")),
        ),
        (
            "sub-equal-a",
            fixture_at(2, Some("2026-11-15T10:00:05.25Z")),
        ),
        ("sub-whole", fixture_at(3, Some("2026-11-15T10:00:05Z"))),
        ("sub-later", fixture_at(4, Some("2026-11-15T10:00:06Z"))),
    ];
    let expected = [
        "sub-whole",
        "sub-equal-a",
        "sub-equal-b",
        "sub-fraction",
        "sub-later",
    ];
    assert_eq!(firestore_queue(&docs), expected);
    assert_eq!(
        directory_queue(&docs),
        expected,
        "both stores order the same way"
    );
}

#[test]
fn equal_timestamps_are_ordered_by_id() {
    let docs = [
        ("sub-c", fixture_at(0, Some("2026-11-15T10:00:05.250Z"))),
        ("sub-a", fixture_at(1, Some("2026-11-15T10:00:05Z"))),
        ("sub-b", fixture_at(2, Some("2026-11-15T10:00:05.250000Z"))),
        ("sub-d", fixture_at(3, Some("2026-11-15T10:00:05.25Z"))),
    ];
    let expected = ["sub-a", "sub-b", "sub-c", "sub-d"];
    assert_eq!(firestore_queue(&docs), expected);
    assert_eq!(
        directory_queue(&docs),
        expected,
        "both stores break a tie by id"
    );
}

#[test]
fn a_numeric_offset_is_ordered_as_the_instant_it_names() {
    let docs = [
        ("sub-z", fixture_at(0, Some("2026-11-15T10:00:05Z"))),
        (
            "sub-offset",
            fixture_at(1, Some("2026-11-15T12:00:05+02:00")),
        ),
        (
            "sub-nanos",
            fixture_at(2, Some("2026-11-15T10:00:05.000000001Z")),
        ),
    ];
    // The first two name the same instant; the id breaks the tie.
    let expected = ["sub-offset", "sub-z", "sub-nanos"];
    assert_eq!(firestore_queue(&docs), expected);
    assert_eq!(directory_queue(&docs), expected);
}

#[test]
fn a_missing_or_unparseable_timestamp_is_placed_first_explicitly() {
    // An unparseable value is not compared as text: it would sort last here
    // ("not a timestamp" > "2026-..."), taking the newest slot it does not
    // have. It is placed with the missing value, before every timed one and
    // in id order inside that group.
    let docs = [
        (
            "sub-valid-late",
            fixture_at(0, Some("2026-11-15T10:00:00Z")),
        ),
        ("sub-missing", fixture_at(1, None)),
        (
            "sub-valid-early",
            fixture_at(2, Some("2026-11-15T09:00:00Z")),
        ),
        ("sub-invalid", fixture_at(3, Some("not a timestamp"))),
    ];
    let expected = [
        "sub-invalid",
        "sub-missing",
        "sub-valid-early",
        "sub-valid-late",
    ];
    assert_eq!(firestore_queue(&docs), expected);
    assert_eq!(directory_queue(&docs), expected);

    // The contract is unchanged: a document with no created_at is rejected,
    // and the queue still hands it over (so the run records it) instead of
    // dropping or reordering it silently.
    let raw = RawSubmission {
        id: "sub-missing".to_string(),
        doc: docs[1].1.clone(),
    };
    assert!(
        accept(&raw).is_err(),
        "a missing created_at is not a document"
    );
}

#[test]
fn firestore_consumption_is_outside_the_documents_and_ids_are_marked_once() {
    let scenario = Scenario::new();
    let store =
        FirestoreSubmissionStore::new(PROJECT, SUBS, CONSUMED, &scenario.cloud, &scenario.tokens);
    store
        .mark_consumed(
            &["sub-0002".to_string(), "sub-0005".to_string()],
            "run-marks",
        )
        .expect("the markers are written");

    let pending: Vec<String> = store.pending().unwrap().into_iter().map(|r| r.id).collect();
    assert_eq!(pending, sorted(&["sub-0001", "sub-0003", "sub-0004"]));
    assert_eq!(scenario.cloud.consumed(), sorted(&["sub-0002", "sub-0005"]));
    let posts = scenario.cloud.calls("POST");
    assert_eq!(posts.len(), 2);
    assert!(
        posts
            .iter()
            .all(|p| String::from_utf8_lossy(&p.body).contains("run-marks"))
    );
    assert!(posts.iter().all(|p| p.url.contains(CONSUMED)));

    // Repeating a mark is harmless: the fake answers 409 and the run carries on.
    store
        .mark_consumed(&["sub-0002".to_string()], "run-again")
        .expect("an already-marked document is not an error");
}

#[test]
fn a_full_run_on_firestore_and_cloud_storage_matches_the_directory_backends() {
    let cloud = Scenario::new();
    let dir = Directory::new();
    let cfg = config(5.0);
    let cloud_http = ReplayHttp::new(200, answer());
    let dir_http = ReplayHttp::new(200, answer());

    let from_cloud = cloud.run(&cfg, &cloud_http, "run-test");
    let from_dir = dir.run(&cfg, &dir_http, "run-test");

    assert_eq!(cloud_http.calls(), 1);
    assert_eq!(dir_http.calls(), 1);
    assert_eq!(
        from_cloud.record, from_dir.record,
        "the whole record agrees"
    );
    assert!(from_cloud.record.outcome.published());
    assert_eq!(
        from_cloud.record.consumed,
        sorted(&["sub-0001", "sub-0002", "sub-0003", "sub-0004", "sub-0005",])
    );
    assert_eq!(cloud.cloud.consumed(), dir.consumed());
    assert_eq!(
        cloud.cloud.consumed(),
        sorted(&["sub-0001", "sub-0002", "sub-0003", "sub-0004", "sub-0005"])
    );
    assert!(cloud.cloud.every_call_uses_the_service_identity());

    // The same files are under the run id in the bucket as in the directory.
    for name in [
        "run.json",
        "gate.json",
        "request.json",
        "request.sha256",
        "response.sse",
        "response.json",
        "usage.json",
        "v2.json",
    ] {
        assert_eq!(
            cloud
                .cloud
                .objects
                .borrow()
                .get(&format!("run-test/{name}"))
                .unwrap(),
            &dir.record_file("run-test", name),
            "{name} is byte for byte the same record"
        );
    }
    assert!(from_cloud.location.contains(BUCKET));
}

#[test]
fn a_guard_stopped_batch_stays_pending_in_the_cloud_store() {
    let scenario = Scenario::new();

    let stopped = ReplayHttp::new(200, answer());
    let first = scenario.run(&config(0.50), &stopped, "run-stopped");
    assert!(matches!(
        first.record.outcome,
        clarity_brain::record::Outcome::OverBudget { .. }
    ));
    assert_eq!(stopped.calls(), 0);
    // A rejected document is settled even when the spend guard stops the
    // distil call; the accepted batch stays pending for the next run.
    assert_eq!(scenario.cloud.consumed(), sorted(&["sub-0004", "sub-0005"]));

    let sent = ReplayHttp::new(200, answer());
    let second = scenario.run(&config(5.0), &sent, "run-sent");
    assert!(second.record.outcome.published());
    assert_eq!(sent.calls(), 1, "the pending batch is sent once");
    assert_eq!(scenario.cloud.consumed().len(), 5);

    let third_http = ReplayHttp::new(200, answer());
    let third = scenario.run(&config(5.0), &third_http, "run-third");
    assert!(matches!(
        third.record.outcome,
        clarity_brain::record::Outcome::NothingNew { .. }
    ));
    assert_eq!(
        third_http.calls(),
        0,
        "a settled batch is not paid for again"
    );
}

#[test]
fn the_cloud_recorder_keeps_the_same_files_and_never_overwrites_a_record() {
    let cloud = FakeCloud::new(Vec::new());
    let tokens = FixedToken;
    let recorder = CloudStorageRecorder::new(BUCKET, "records/", &cloud, &tokens);
    let files = vec![
        RecordFile {
            name: "run.json".to_string(),
            bytes: br#"{"run_id":"r"}"#.to_vec(),
        },
        RecordFile {
            name: "gate.json".to_string(),
            bytes: br#"{"passed":true}"#.to_vec(),
        },
    ];
    let location = recorder
        .record("run-files", &files)
        .expect("a record is written");
    assert_eq!(location, format!("gs://{BUCKET}/records/run-files"));
    assert_eq!(cloud.objects.borrow().len(), 2);
    assert_eq!(
        cloud
            .objects
            .borrow()
            .get("records/run-files/run.json")
            .unwrap(),
        &files[0].bytes
    );
    assert_eq!(
        cloud
            .objects
            .borrow()
            .get("records/run-files/gate.json")
            .unwrap(),
        &files[1].bytes
    );

    // A second record for the same run id is refused, not overwritten. The
    // fake answers 412 (a precondition failure) to a create-only upload of an
    // object it already holds.
    let existing = PreconditionCloud(&cloud);
    let recorder = CloudStorageRecorder::new(BUCKET, "records/", &existing, &tokens);
    let err = recorder
        .record("run-files", &files)
        .unwrap_err()
        .to_string();
    assert!(err.contains("not overwriting"), "{err}");

    // Directory and cloud refusals agree: neither replaces an earlier record.
    let tmp = tempfile::tempdir().unwrap();
    let dir = DirRecorder {
        root: tmp.path().to_path_buf(),
    };
    dir.record("run-files", &files)
        .expect("the directory record");
    let err = dir.record("run-files", &files).unwrap_err().to_string();
    assert!(err.contains("not overwriting"), "{err}");

    // A plain file name is required by both.
    let bad = [RecordFile {
        name: "../escape".to_string(),
        bytes: Vec::new(),
    }];
    assert!(recorder.record("run-other", &bad).is_err());
    assert!(dir.record("run-other", &bad).is_err());
}

#[test]
fn a_412_after_a_lost_successful_answer_is_our_own_object() {
    // #28: the first attempt stored the object but its answer was lost. The
    // retry gets a create-only 412; because the lost attempt may have landed,
    // the bytes already there are this upload's own and the record is kept.
    let cloud = FakeCloud::new(Vec::new());
    let tokens = FixedToken;
    let lost = LostAnswerCloud {
        inner: &cloud,
        lost: std::cell::Cell::new(true),
        attempts: std::cell::Cell::new(0),
    };
    let mut recorder = CloudStorageRecorder::new(BUCKET, "", &lost, &tokens);
    recorder.attempts = 2;
    let files = [RecordFile {
        name: "run.json".to_string(),
        bytes: b"x".to_vec(),
    }];
    recorder
        .record("run-lost", &files)
        .expect("a 412 after the lost answer accepts our own bytes");
    assert_eq!(lost.attempts.get(), 2, "the upload was retried once");
    assert_eq!(
        cloud.objects.borrow().get("run-lost/run.json").unwrap(),
        &b"x".to_vec(),
        "the object is the one the first attempt stored"
    );
}

/// A Cloud Storage fake whose first upload stores the object and then loses
/// the answer; every later attempt sees the object and answers 412, as
/// `ifGenerationMatch=0` does.
struct LostAnswerCloud<'a> {
    inner: &'a FakeCloud,
    lost: std::cell::Cell<bool>,
    attempts: std::cell::Cell<u32>,
}

impl clarity_lab::http::Http for LostAnswerCloud<'_> {
    fn post(
        &self,
        req: &clarity_lab::http::HttpRequest,
    ) -> anyhow::Result<clarity_lab::http::HttpResponse> {
        if req.url.contains("/upload/storage/v1/b/") {
            self.attempts.set(self.attempts.get() + 1);
            if self.lost.replace(false) {
                self.inner.post(req)?;
                return Err(anyhow::anyhow!("the answer was lost after the write"));
            }
            let name = unescape(req.url.rsplit("name=").next().unwrap());
            if self.inner.objects.borrow().contains_key(&name) {
                return Ok(clarity_lab::http::HttpResponse {
                    status: 412,
                    body: Vec::new(),
                });
            }
        }
        self.inner.post(req)
    }

    fn get(
        &self,
        url: &str,
        h: &[(&str, &str)],
    ) -> anyhow::Result<clarity_lab::http::HttpResponse> {
        self.inner.get(url, h)
    }

    fn put(
        &self,
        req: &clarity_lab::http::HttpRequest,
    ) -> anyhow::Result<clarity_lab::http::HttpResponse> {
        self.inner.put(req)
    }
}

/// A Cloud Storage fake that returns 412 for an object that is already there,
/// as `ifGenerationMatch=0` does on the live API.
struct PreconditionCloud<'a>(&'a FakeCloud);

impl clarity_lab::http::Http for PreconditionCloud<'_> {
    fn post(
        &self,
        req: &clarity_lab::http::HttpRequest,
    ) -> anyhow::Result<clarity_lab::http::HttpResponse> {
        if req.url.contains("/upload/storage/v1/b/") {
            let name = req.url.rsplit("name=").next().unwrap();
            if self.0.objects.borrow().contains_key(&unescape(name)) {
                return Ok(clarity_lab::http::HttpResponse {
                    status: 412,
                    body: Vec::new(),
                });
            }
        }
        self.0.post(req)
    }

    fn get(
        &self,
        url: &str,
        h: &[(&str, &str)],
    ) -> anyhow::Result<clarity_lab::http::HttpResponse> {
        self.0.get(url, h)
    }

    fn put(
        &self,
        req: &clarity_lab::http::HttpRequest,
    ) -> anyhow::Result<clarity_lab::http::HttpResponse> {
        self.0.put(req)
    }
}

#[test]
fn the_cloud_recorder_retries_a_transient_upload_failure() {
    let cloud = FakeCloud::new(Vec::new());
    let tokens = FixedToken;
    let mut recorder = CloudStorageRecorder::new(BUCKET, "", &cloud, &tokens);
    cloud.fail_puts.set(2);
    recorder.attempts = 3;
    let files = [RecordFile {
        name: "run.json".to_string(),
        bytes: b"x".to_vec(),
    }];
    recorder
        .record("run-retry", &files)
        .expect("the third try succeeds");
    assert_eq!(cloud.uploads().len(), 3);
    assert!(cloud.calls("PUT").is_empty(), "an upload is a POST");
    assert_eq!(
        cloud.objects.borrow().get("run-retry/run.json").unwrap(),
        &b"x".to_vec()
    );

    // Give up after the configured attempts, as the record-failure path needs.
    let cloud = FakeCloud::new(Vec::new());
    let mut recorder = CloudStorageRecorder::new(BUCKET, "", &cloud, &tokens);
    cloud.fail_puts.set(5);
    recorder.attempts = 1;
    assert!(recorder.record("run-fails", &files).is_err());
    assert_eq!(cloud.uploads().len(), 1);
}

#[test]
fn the_cloud_backends_read_every_configuration_value_from_the_environment() {
    let cloud = FakeCloud::new(
        fixtures()
            .into_iter()
            .map(|(id, doc)| document(&id, &doc))
            .collect(),
    );
    let tokens = FixedToken;
    let env = HashMap::from([
        (PROJECT_VAR.to_string(), PROJECT.to_string()),
        (SUBS_VAR.to_string(), SUBS.to_string()),
        (CONSUMED_VAR.to_string(), CONSUMED.to_string()),
        (STORAGE_BUCKET.to_string(), BUCKET.to_string()),
        (RECORD_PREFIX.to_string(), "records/".to_string()),
    ]);
    let lookup = |k: &str| env.get(k).cloned();
    let store = FirestoreSubmissionStore::from_lookup(&lookup, &cloud, &tokens).expect("loads");
    assert_eq!(store.pending().unwrap().len(), 5);
    let recorder = CloudStorageRecorder::from_lookup(&lookup, &cloud, &tokens).expect("loads");
    assert_eq!(recorder.prefix, "records/");
    recorder
        .record(
            "run-env",
            &[RecordFile {
                name: "run.json".to_string(),
                bytes: b"{}".to_vec(),
            }],
        )
        .expect("writes to the configured bucket");
    assert_eq!(
        cloud
            .objects
            .borrow()
            .get("records/run-env/run.json")
            .unwrap(),
        &b"{}".to_vec()
    );

    // Each required value, when missing, is named and no value is echoed.
    for var in [PROJECT_VAR, SUBS_VAR, CONSUMED_VAR, STORAGE_BUCKET] {
        let mut env = env.clone();
        env.remove(var);
        let lookup = |k: &str| env.get(k).cloned();
        let missing_store = FirestoreSubmissionStore::from_lookup(&lookup, &cloud, &tokens);
        let missing_recorder = CloudStorageRecorder::from_lookup(&lookup, &cloud, &tokens);
        let named = |e: &anyhow::Error| e.to_string().contains(var);
        let store_err = missing_store.err();
        let recorder_err = missing_recorder.err();
        assert!(
            store_err.as_ref().is_none_or(named) && recorder_err.as_ref().is_none_or(named),
            "{var} is named by whichever backend reads it"
        );
        for e in [&store_err, &recorder_err].into_iter().flatten() {
            for value in env.values() {
                assert!(!e.to_string().contains(value), "no value is echoed");
            }
        }
    }
}

#[test]
fn a_rejected_document_with_a_caller_chosen_id_is_recorded_safely() {
    // A Firestore document id is caller-chosen. `accept` rejects this one, so
    // the record must show `<invalid id>` in both lists while the store still
    // marks the real id consumed.
    let raw_id = "bad.id~x";
    let mut docs: Vec<Value> = fixtures()
        .into_iter()
        .map(|(id, doc)| document(&id, &doc))
        .collect();
    let mut bad = fixtures()[1].1.clone();
    bad["consent"]["accepted"] = Value::Bool(false);
    docs.push(document(raw_id, &bad));
    let scenario = Scenario::with_documents(docs);

    let http = ReplayHttp::new(200, answer());
    let report = scenario.run(&config(5.0), &http, "run-invalid-id");
    assert!(report.record.outcome.published());
    let run = String::from_utf8(
        scenario
            .cloud
            .objects
            .borrow()
            .get("run-invalid-id/run.json")
            .unwrap()
            .clone(),
    )
    .unwrap();
    let run: Value = serde_json::from_str(&run).unwrap();
    assert!(
        run["inputs"]["rejected"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "<invalid id>")
    );
    assert!(
        run["consumed"]
            .as_array()
            .unwrap()
            .contains(&json!("<invalid id>"))
    );
    assert!(
        !run.to_string().contains(raw_id),
        "the raw id never reaches run.json"
    );
    assert!(scenario.cloud.consumed().contains(&raw_id.to_string()));
}

#[test]
fn a_failed_record_write_after_a_publish_consumes_the_batch() {
    let scenario = Scenario::new();
    let cfg = config(5.0);
    let http = ReplayHttp::new(200, answer());
    let store =
        FirestoreSubmissionStore::new(PROJECT, SUBS, CONSUMED, &scenario.cloud, &scenario.tokens);
    let distiller = LabDistiller::new(&cfg, &http, &NoCredential).unwrap();
    let publisher = DirPublisher {
        seed: Some(seed_v1(scenario.tmp.path())),
        dir: scenario.published(),
    };
    let failing = FailingRecorder;
    let result = run_once(
        &cfg,
        &Services {
            store: &store,
            triage: &PassThroughTriage,
            distiller: &distiller,
            publisher: &publisher,
            recorder: &failing,
        },
        &RunSettings {
            run_id: "run-no-record".to_string(),
            started_at: STARTED_AT.to_string(),
            dry_run: false,
        },
    );
    assert!(
        result.is_err(),
        "the missing record is reported as an error"
    );
    assert!(
        result.unwrap_err().to_string().contains("run record"),
        "the error names the record"
    );
    assert_eq!(
        scenario.cloud.consumed().len(),
        5,
        "a live version consumes the batch"
    );

    // The next run finds nothing pending, pays nothing and publishes no v3.
    let http2 = ReplayHttp::new(200, answer());
    let next = scenario.run(&cfg, &http2, "run-after-failure");
    assert!(matches!(
        next.record.outcome,
        clarity_brain::record::Outcome::NothingNew { .. }
    ));
    assert_eq!(http2.calls(), 0);
    assert!(!scenario.published().join("v3.json").exists());
}

/// A recorder whose write always fails, whatever the backend.
struct FailingRecorder;

impl RunRecorder for FailingRecorder {
    fn preflight(&self, _run_id: &str) -> anyhow::Result<()> {
        // The destination looks writable; the store fails only at the write.
        Ok(())
    }

    fn record(&self, _run_id: &str, _files: &[RecordFile]) -> anyhow::Result<String> {
        anyhow::bail!("the record store is unavailable")
    }
}
