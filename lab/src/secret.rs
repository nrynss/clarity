//! A wrapper that never prints its content, and a scrubber for remote text.

use std::fmt;

/// A credential value. `Debug` never shows it; there is no `Display`.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Secret(value.into())
    }

    /// The raw value, for the one place that has to put it on the wire.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

/// Replace every occurrence of every non-empty `secrets` entry in `text`.
/// Text that came from a remote service goes through this before it reaches
/// an error message, a log line or a file.
///
/// The longest values are replaced first: a shorter value that is the prefix
/// of a longer one (a project id that starts a token, say) would otherwise
/// consume the prefix and leave the rest of the longer value in the text.
pub fn scrub(text: &str, secrets: &[&str]) -> String {
    let mut ordered: Vec<&str> = secrets.iter().copied().filter(|s| !s.is_empty()).collect();
    ordered.sort_by_key(|s| std::cmp::Reverse(s.len()));
    let mut out = text.to_string();
    for s in ordered {
        out = out.replace(s, "[redacted]");
    }
    out
}

/// Scrub text that came back from the network: every secret value is
/// replaced, and so is a project number in the only form it is ever known to
/// the client — `projects/123456789…`, the way Google's error messages echo
/// it. The number itself is not in the environment (only the project id is),
/// so it cannot be scrubbed by value.
pub fn scrub_remote(text: &str, secrets: &[&str]) -> String {
    redact_project_numbers(&scrub(text, secrets))
}

/// `projects/<digits>` becomes `projects/[redacted]` (no regex dependency
/// here; the lab's dependencies stay as they are).
fn redact_project_numbers(text: &str) -> String {
    const KEY: &str = "projects/";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find(KEY) {
        let after = pos + KEY.len();
        out.push_str(&rest[..after]);
        let digits = rest[after..]
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len() - after);
        if digits > 0 {
            out.push_str("[redacted]");
        }
        rest = &rest[after + digits..];
    }
    out.push_str(rest);
    out
}
