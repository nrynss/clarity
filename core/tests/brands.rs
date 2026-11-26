//! The near-miss tripwire (T1.1c) against the real definitions files: the
//! published v1 and v2 and T6.6's held candidate still pass, and the answer
//! that carried Carbon's "cisef personnel buying" now fails on that phrase.

use std::path::PathBuf;

use clarity_core::definitions::{Definitions, Rule};

fn repo(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(path)
}

fn issues(path: &str) -> Vec<clarity_core::definitions::Issue> {
    let json = std::fs::read_to_string(repo(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
    Definitions::from_json(&json)
        .unwrap_or_else(|e| panic!("{path}: {e:?}"))
        .validate()
}

#[test]
fn published_and_held_definitions_still_pass() {
    for path in [
        "definitions/v1.json",
        "definitions/v2.json",
        "lab/runs/t6.6/v2-candidate/gemini-4-carbon/held/v2.json",
    ] {
        let found = issues(path);
        assert!(found.is_empty(), "{path}: {found:?}");
        Definitions::load(repo(path)).unwrap_or_else(|e| panic!("{path}: {e:?}"));
    }
}

#[test]
fn carbons_misspelt_cisf_now_fails_the_gate() {
    // T6.6's compare answer, before the removed-ids block dropped
    // `army-buyer-advance`: its only brand issue is the misspelt mark.
    let path = "lab/runs/t6.6/compare/gemini-4-carbon/held/v2.json";
    let brand: Vec<_> = issues(path)
        .into_iter()
        .filter(|i| i.rule == Rule::Brand)
        .collect();
    assert_eq!(brand.len(), 1, "{brand:?}");
    assert_eq!(brand[0].family.as_deref(), Some("army-buyer-advance"));
    assert!(
        brand[0].message.contains("cisef (near cisf)"),
        "{}",
        brand[0].message
    );
}
