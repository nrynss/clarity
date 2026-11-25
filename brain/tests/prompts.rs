//! The brain sends only the prompt files the user approved once, by hash
//! (dev-diary/ORCHESTRATOR.md, Secrets and spend). The table there is the
//! approval record; this test reads it, so a change to any fixed file fails
//! the gate until the user approves the new hash and the table records it.
//!
//! The brain checks the same hashes itself before any call
//! (`Config::approved_prompts`, landed with T6.5): the files its
//! configuration resolves to, wherever they point, with no model call on a
//! mismatch. This test covers the repository's copies, which the approval
//! table names.

use std::path::PathBuf;

use clarity_lab::request::sha256_hex;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

/// The `| `path` | `sha256` |` rows of the approval table.
fn approved() -> Vec<(String, String)> {
    let text = std::fs::read_to_string(repo().join("dev-diary/ORCHESTRATOR.md")).unwrap();
    let section = text
        .split("## Secrets and spend")
        .nth(1)
        .expect("ORCHESTRATOR.md has a Secrets and spend section");
    let mut rows = Vec::new();
    for line in section.lines() {
        let cells: Vec<&str> = line
            .trim()
            .trim_matches('|')
            .split('|')
            .map(|c| c.trim().trim_matches('`'))
            .collect();
        if let [path, hash] = cells.as_slice()
            && hash.len() == 64
            && hash.chars().all(|c| c.is_ascii_hexdigit())
        {
            rows.push((path.to_string(), hash.to_string()));
        }
    }
    rows
}

#[test]
fn the_fixed_prompt_files_match_their_approved_hashes() {
    let rows = approved();
    let mut paths: Vec<&str> = rows.iter().map(|(p, _)| p.as_str()).collect();
    paths.sort();
    assert_eq!(
        paths,
        [
            "brain/prompts/submissions.md",
            "lab/prompts/distill.md",
            "lab/prompts/families.schema.json",
            "lab/prompts/system.md",
            "lab/prompts/triage.md",
        ],
        "the approval table names the five fixed files"
    );
    for (path, hash) in &rows {
        let bytes = std::fs::read(repo().join(path)).unwrap();
        assert_eq!(
            &sha256_hex(&bytes),
            hash,
            "{path} differs from the hash the user approved"
        );
    }
}

/// The image carries every approved prompt file (T6.6). The deployed job's
/// start refused when the Dockerfile copied four of the five: `triage.md`,
/// added by T6.3, was missing, so the job exited 2 before any call.
#[test]
fn the_image_copies_every_approved_prompt_file() {
    let dockerfile = std::fs::read_to_string(repo().join("brain/deploy/Dockerfile")).unwrap();
    let copies: Vec<&str> = dockerfile
        .lines()
        .filter(|l| l.starts_with("COPY --from=build"))
        .collect();
    for p in clarity_brain::config::APPROVED_PROMPTS {
        let source = format!("/src/{}", p.approved_as);
        assert!(
            copies
                .iter()
                .any(|l| l.split_whitespace().any(|w| w == source)),
            "the image does not copy {}",
            p.approved_as
        );
    }
}
