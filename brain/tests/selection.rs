//! T6.2b: the live run's backend selection, pinned offline through the
//! loader's `from_lookup` twins. A live run uses the cloud backends
//! (Firestore submissions, Cloud Storage records) when the cloud
//! configuration is complete, else the directory pair, and refuses — naming
//! what is missing from both — when neither is. No test here needs a
//! network, a credential or an environment variable, and every value is
//! invented.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;

use clarity_brain::config::{
    CLOUD_VARS, CONSUMED_COLLECTION, CloudBackends, FIRESTORE_COLLECTION, LOCAL_VARS, LiveBackends,
    PROJECT, RECORD_DIR, RECORD_PREFIX, STORAGE_BUCKET, SUBMISSIONS_DIR, VARS,
    live_backends_from_lookup,
};
use clarity_brain::record::CloudStorageRecorder;
use clarity_brain::submission::FirestoreSubmissionStore;
use clarity_lab::auth::TokenSource;
use clarity_lab::http::{Http, HttpRequest, HttpResponse};
use clarity_lab::secret::Secret;

/// An Http that refuses everything: these tests construct backends, they
/// never speak to one.
struct OfflineHttp;

impl Http for OfflineHttp {
    fn post(&self, _req: &HttpRequest) -> anyhow::Result<HttpResponse> {
        anyhow::bail!("the selection tests never speak to anything")
    }
}

/// A token source that refuses: no credential exists in these tests.
struct NoToken;

impl TokenSource for NoToken {
    fn token(&self) -> anyhow::Result<Secret> {
        anyhow::bail!("the selection tests read no token")
    }
}

type Env = HashMap<&'static str, String>;

fn lookup_of(env: &Env) -> impl Fn(&str) -> Option<String> + '_ {
    |k: &str| env.get(k).cloned()
}

/// A complete cloud configuration; every value is invented.
fn cloud_env() -> Env {
    HashMap::from([
        (PROJECT, "selection-test-project".to_string()),
        (FIRESTORE_COLLECTION, "selection_subs".to_string()),
        (CONSUMED_COLLECTION, "selection_consumed".to_string()),
        (STORAGE_BUCKET, "selection-test-records".to_string()),
    ])
}

/// A complete directory configuration: the submissions directory must
/// exist, the record directory need not.
fn local_env(submissions: &std::path::Path) -> Env {
    HashMap::from([
        (SUBMISSIONS_DIR, submissions.display().to_string()),
        (RECORD_DIR, "selection-records".to_string()),
    ])
}

fn make_submissions_dir() -> (tempfile::TempDir, std::path::PathBuf) {
    let tmp = tempfile::tempdir().expect("a scratch directory");
    let dir = tmp.path().join("submissions");
    std::fs::create_dir_all(&dir).unwrap();
    (tmp, dir)
}

#[test]
fn the_cloud_backends_are_selected_when_the_cloud_configuration_is_complete() {
    let env = cloud_env();
    let backends =
        live_backends_from_lookup(&lookup_of(&env)).expect("a complete cloud configuration");
    match backends {
        LiveBackends::Cloud(cloud) => {
            // Every value came from the lookup, none is defaulted.
            assert_eq!(cloud.project, "selection-test-project");
            assert_eq!(cloud.firestore_collection, "selection_subs");
            assert_eq!(cloud.consumed_collection, "selection_consumed");
            assert_eq!(cloud.storage_bucket, "selection-test-records");
            assert_eq!(cloud.record_prefix, "", "the prefix is empty by default");
        }
        LiveBackends::Local(_) => panic!("the cloud configuration was complete"),
    }
}

#[test]
fn cloud_takes_precedence_when_both_configurations_are_complete() {
    let (_tmp, submissions) = make_submissions_dir();
    let mut env = cloud_env();
    for (k, v) in local_env(&submissions) {
        env.insert(k, v);
    }
    let backends = live_backends_from_lookup(&lookup_of(&env)).expect("one of the two is complete");
    assert!(
        matches!(backends, LiveBackends::Cloud(_)),
        "cloud takes precedence when both are complete"
    );
}

#[test]
fn the_directory_backends_are_selected_when_only_the_local_pair_is_set() {
    let (_tmp, submissions) = make_submissions_dir();
    let env = local_env(&submissions);
    let backends = live_backends_from_lookup(&lookup_of(&env)).expect("the local pair is complete");
    match backends {
        LiveBackends::Local(local) => {
            assert_eq!(local.submissions_dir, submissions);
            assert_eq!(local.record_dir, PathBuf::from("selection-records"));
        }
        LiveBackends::Cloud(_) => panic!("no cloud variable was set"),
    }
}

#[test]
fn a_half_configured_cloud_queue_is_never_selected_over_a_complete_local_pair() {
    // Three of the four cloud variables are set, but the bucket (a required
    // one) is missing: the cloud configuration is not complete, so the
    // selection fails closed on the cloud side and uses the directory pair,
    // exactly as documented.
    let (_tmp, submissions) = make_submissions_dir();
    let mut env = cloud_env();
    env.remove(STORAGE_BUCKET);
    for (k, v) in local_env(&submissions) {
        env.insert(k, v);
    }
    let backends = live_backends_from_lookup(&lookup_of(&env)).expect("the local pair is complete");
    assert!(
        matches!(backends, LiveBackends::Local(_)),
        "a half-configured cloud queue is never selected"
    );
}

#[test]
fn neither_configuration_complete_is_a_refusal_that_names_both() {
    let err = live_backends_from_lookup(&|_| None).expect_err("nothing is configured");
    // Not a harness error: the refusal names every missing variable from
    // both configurations, each with what it is for.
    assert_eq!(err.cloud.len(), 4, "{err}");
    assert_eq!(err.local.len(), 2, "{err}");
    let text = err.to_string();
    assert!(
        text.contains("the brain's configuration is incomplete:"),
        "{text}"
    );
    assert!(text.contains("the cloud backends need:"), "{text}");
    assert!(text.contains("the directory backends need:"), "{text}");
    // The project, plus the three required cloud variables.
    let required_cloud: Vec<(&str, &str)> = CLOUD_VARS
        .iter()
        .copied()
        .filter(|(v, _)| *v != RECORD_PREFIX)
        .collect();
    assert_eq!(required_cloud.len(), 3, "only the prefix is optional");
    assert!(text.contains(PROJECT), "the project is named: {text}");
    for (var, what) in required_cloud {
        assert!(text.contains(var), "{var} is named: {text}");
        assert!(text.contains(what), "{var} says what it is for: {text}");
    }
    assert!(
        !text.contains(RECORD_PREFIX),
        "the optional prefix is not a required variable: {text}"
    );
    for (var, what) in LOCAL_VARS {
        assert!(text.contains(var), "{var} is named: {text}");
        assert!(text.contains(what), "{var} says what it is for: {text}");
    }
    assert!(text.ends_with("see docs/brain.md, Configuration"), "{text}");
}

#[test]
fn each_required_cloud_variable_is_named_when_missing() {
    for var in [FIRESTORE_COLLECTION, CONSUMED_COLLECTION, STORAGE_BUCKET] {
        let mut env = cloud_env();
        env.remove(var);
        let err = CloudBackends::from_lookup(&lookup_of(&env))
            .expect_err("one missing variable fails the cloud configuration");
        assert_eq!(err.problems.len(), 1, "{var}");
        assert_eq!(err.problems[0].var, var);
        assert!(
            err.to_string().contains(what_of(var)),
            "{var} says what it is for"
        );
        // With no local pair either, the selection refuses and names it in
        // the cloud group.
        let refusal = live_backends_from_lookup(&lookup_of(&env))
            .expect_err("neither configuration is complete");
        assert!(
            refusal.cloud.iter().any(|p| p.var == var),
            "{var} is named in the refusal"
        );
    }
}

/// `what_of` without reaching into the crate's private reader.
fn what_of(var: &str) -> &'static str {
    CLOUD_VARS
        .iter()
        .find(|(v, _)| *v == var)
        .map_or("", |(_, w)| w)
}

#[test]
fn the_record_prefix_is_optional_and_flows_through_when_set() {
    let mut env = cloud_env();
    env.insert(RECORD_PREFIX, "records/".to_string());
    let backends =
        live_backends_from_lookup(&lookup_of(&env)).expect("the cloud configuration is complete");
    match backends {
        LiveBackends::Cloud(cloud) => assert_eq!(cloud.record_prefix, "records/"),
        LiveBackends::Local(_) => panic!("the cloud configuration was complete"),
    }
}

#[test]
fn a_malformed_cloud_value_is_named_without_being_echoed() {
    let mut env = cloud_env();
    env.insert(STORAGE_BUCKET, "not a bucket/id".to_string());
    let err = CloudBackends::from_lookup(&lookup_of(&env))
        .expect_err("a malformed bucket name fails the cloud configuration");
    let text = err.to_string();
    assert!(text.contains(STORAGE_BUCKET), "{text}");
    assert!(
        !text.contains("not a bucket/id"),
        "the value is echoed: {text}"
    );
}

#[test]
fn the_loaded_values_feed_the_cloud_backends_constructors() {
    // CloudBackends holds exactly what FirestoreSubmissionStore::new and
    // CloudStorageRecorder::new take (T6.2a), so the wiring in main.rs is
    // a construction, never a re-reading of the environment.
    let env = cloud_env();
    let cloud = CloudBackends::from_lookup(&lookup_of(&env)).expect("loads");
    let http = OfflineHttp;
    let tokens = NoToken;
    let store = FirestoreSubmissionStore::new(
        &cloud.project,
        &cloud.firestore_collection,
        &cloud.consumed_collection,
        &http,
        &tokens,
    );
    assert_eq!(store.project, "selection-test-project");
    assert_eq!(store.collection, "selection_subs");
    assert_eq!(store.consumed_collection, "selection_consumed");
    let recorder =
        CloudStorageRecorder::new(&cloud.storage_bucket, &cloud.record_prefix, &http, &tokens);
    assert_eq!(recorder.bucket, "selection-test-records");
    assert_eq!(recorder.prefix, "");
}

#[test]
fn the_deployed_job_sets_the_cloud_variables_and_mounts_nothing() {
    let brain = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let job = std::fs::read_to_string(brain.join("deploy/job.yaml")).unwrap();
    let names: Vec<&str> = job
        .lines()
        .filter_map(|l| l.trim().strip_prefix("- name: "))
        .collect();
    // Every variable the deployed job's live run reads, and nothing else:
    // the job runs cloud, so the directory variables are absent.
    for (var, _) in VARS.iter().chain(CLOUD_VARS.iter()) {
        assert!(names.contains(var), "the deployed job sets {var}");
    }
    for (var, _) in LOCAL_VARS.iter() {
        assert!(!names.contains(var), "the deployed job sets no {var}");
    }
    assert!(
        !job.contains("volumeMounts"),
        "no volume is mounted into the job"
    );
    assert!(
        !job.contains("gcsfuse"),
        "no gcsfuse volume in the template"
    );
}

#[test]
fn the_binary_refuses_a_live_run_when_neither_backend_is_configured() {
    // Process level: the 13 always-required variables load, no cloud and no
    // directory variable is set, and the live run refuses before any
    // network or credential is touched. The refusal names both
    // configurations, not a harness error.
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the brain sits in the workspace")
        .to_path_buf();
    let p = |rel: &str| repo.join(rel).display().to_string();
    let out = Command::new(env!("CARGO_BIN_EXE_clarity-brain"))
        .args(["run"])
        .env_clear()
        .env(PROJECT, "selection-test-project")
        .env("CLARITY_BRAIN_LOCATION", clarity_lab::request::LOCATION)
        .env("CLARITY_BRAIN_DISTILLER_MODEL", clarity_lab::request::MODEL)
        .env("CLARITY_BRAIN_TRIAGE_MODEL", "selection-test-triage")
        .env("CLARITY_BRAIN_RC_PACK_PARAMETER", "definitions_pack")
        .env("CLARITY_BRAIN_RC_VERSION_PARAMETER", "definitions_version")
        .env("CLARITY_BRAIN_MAX_USD_PER_RUN", "2")
        .env("CLARITY_BRAIN_MAX_OUTPUT_TOKENS", "65536")
        .env("CLARITY_BRAIN_MAX_SUBMISSIONS_PER_RUN", "50")
        .env("CLARITY_BRAIN_PROMPTS", p("lab/prompts"))
        .env(
            "CLARITY_BRAIN_SUBMISSIONS_PROMPT",
            p("brain/prompts/submissions.md"),
        )
        .env("CLARITY_BRAIN_TESTSET", p("testset/messages.jsonl"))
        .env("CLARITY_BRAIN_ALLOWLIST", p("testset/allowlist.json"))
        .env("CLARITY_BRAIN_REMOVALS", p("lab/runs"))
        .output()
        .expect("the binary runs");
    assert_eq!(out.status.code(), Some(2), "a live run cannot start");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("neither is complete"),
        "the refusal names both configurations: {stderr}"
    );
    assert!(stderr.contains(FIRESTORE_COLLECTION), "{stderr}");
    assert!(stderr.contains(STORAGE_BUCKET), "{stderr}");
    assert!(stderr.contains(SUBMISSIONS_DIR), "{stderr}");
    assert!(out.stdout.is_empty(), "no summary was printed");
}

#[test]
fn env_example_lists_the_cloud_settings_and_keeps_no_state_bucket_setting() {
    let brain = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let env = std::fs::read_to_string(brain.join("deploy/env.example")).unwrap();
    for (var, _) in CLOUD_VARS {
        assert!(env.contains(var), "env.example lists {var}");
    }
    assert!(
        !env.contains("export CLARITY_BRAIN_DEPLOY_BUCKET="),
        "the state-bucket setting left with the mount"
    );
}
