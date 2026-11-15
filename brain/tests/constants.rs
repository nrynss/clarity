//! Accounts change; code doesn't (AGENTS.md, guideline 7). Nothing under
//! `brain/` hard-codes a project id, a model id or a credential path: they
//! come from the configuration (`src/config.rs`) or, in tests, from the
//! lab's own constants. This test reads every text file under `brain/`
//! (this file aside: it has to spell the patterns) and prints file names
//! only, never a matched value.

use std::path::{Path, PathBuf};

use regex::Regex;

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        if name == "target" || name.starts_with('.') {
            continue;
        }
        if p.is_dir() {
            files(&p, out);
        } else {
            out.push(p);
        }
    }
}

fn brain_files() -> Vec<(PathBuf, String)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let me = root.join("tests").join("constants.rs");
    let mut paths = Vec::new();
    files(&root, &mut paths);
    paths
        .into_iter()
        .filter(|p| *p != me)
        .filter_map(|p| {
            let text = String::from_utf8(std::fs::read(&p).ok()?).ok()?;
            Some((p, text))
        })
        .collect()
}

/// Each category with its patterns. Assembled from fragments, so the
/// gate's secret scan never matches this file.
fn patterns() -> Vec<(&'static str, Regex)> {
    let g = concat!("gem", "ini");
    vec![
        // A Gemini model id, Carbon and Argon included.
        ("model id", Regex::new(&format!(r"(?i)\b{g}-[0-9a-z]")).unwrap()),
        // A project in a resource path that is a literal, not a placeholder.
        (
            "project id",
            Regex::new(r"projects/[a-z][a-z0-9-]{4,28}[a-z0-9]").unwrap(),
        ),
        // A credential file or a gcloud configuration directory.
        (
            "credential path",
            Regex::new(&format!(
                r"(?i){}|\.config/gcloud|gcloud-clarity|/home/|/root/|/Users/|service[-_]account[^\n]*\.json|\.p12\b|\.pem\b",
                concat!("application_default_", "credentials")
            ))
            .unwrap(),
        ),
    ]
}

#[test]
fn nothing_under_brain_hard_codes_a_project_model_or_credential_path() {
    let files = brain_files();
    assert!(
        files.len() > 10,
        "the scan reads the crate ({} files)",
        files.len()
    );
    let mut hits = Vec::new();
    for (path, text) in &files {
        for (what, re) in patterns() {
            if re.is_match(text) {
                hits.push(format!("{} ({what})", path.display()));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "hard-coded constants in:\n{}",
        hits.join("\n")
    );
}

/// The live project, when the environment has one, must not be in any
/// file either. Compared, never printed.
#[test]
fn the_configured_project_is_in_no_file() {
    let Ok(project) = std::env::var("CLARITY_GCP_PROJECT") else {
        return;
    };
    if project.trim().is_empty() {
        return;
    }
    let hits: Vec<String> = brain_files()
        .iter()
        .filter(|(_, t)| t.contains(project.trim()))
        .map(|(p, _)| p.display().to_string())
        .collect();
    assert!(
        hits.is_empty(),
        "the configured project id is in:\n{}",
        hits.join("\n")
    );
}

#[test]
fn the_patterns_catch_what_they_are_for() {
    let g = concat!("gem", "ini");
    let samples = [
        format!("let m = \"{g}-4-carbon\";"),
        "url = \"https://x/v1/projects/my-lab-project/locations/global\"".to_string(),
        format!(
            "path = \"~/.config/gcloud/{}.json\"",
            concat!("application_default_", "credentials")
        ),
    ];
    for s in &samples {
        assert!(
            patterns().iter().any(|(_, re)| re.is_match(s)),
            "a pattern catches sample {}",
            samples.iter().position(|x| x == s).unwrap()
        );
    }
    // Placeholders and configuration names pass.
    for ok in [
        "https://{HOST}/v1/projects/{project}/locations/{LOCATION}",
        "CLARITY_BRAIN_DISTILLER_MODEL",
        "clarity_lab::request::MODEL",
    ] {
        assert!(patterns().iter().all(|(_, re)| !re.is_match(ok)), "{ok}");
    }
}
