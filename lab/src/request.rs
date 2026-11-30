//! The request to Carbon and the parsing of its answer.
//!
//! The prompt and the response schema are T2.2's, in a directory
//! (`lab/prompts` by default) holding:
//!
//! * `distill.md`: the user turn. `{{version}}` is replaced by the version
//!   being written.
//! * `families.schema.json`: the response schema, standard JSON Schema, sent
//!   as `responseJsonSchema` (T0.3: both forms work and this one can carry an
//!   id `pattern`). Its root is either an object with a `families` array or
//!   the array itself; the parser accepts both.
//! * `system.md` (optional): the system instruction.
//!
//! With a previous definitions file, its families are appended to the user
//! turn so Carbon extends rather than restarts.

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const MODEL: &str = "gemini-4-carbon";
/// Carbon answers at `global` only (research/carbon.md, question 1).
pub const LOCATION: &str = "global";
pub const HOST: &str = "aiplatform.googleapis.com";
/// The streaming ceiling for one segment (research/carbon.md, question 4; a
/// non-streaming one stops at 32,768). Thinking counts against it, and the
/// cost guard's worst case assumes all of it is used.
pub const DEFAULT_MAX_OUTPUT_TOKENS: u32 = 65_536;
/// The thinking level of a distill or repair body, sent as
/// `generationConfig.thinkingConfig.thinkingLevel` (T2.1d). The levels are
/// `LOW`, `MEDIUM` and `HIGH`; a token budget or `MINIMAL` is a 400
/// (research/carbon.md, question 4). Default `MEDIUM` thinking spent 32,467
/// tokens on T2.3's second attempt and then closed with an empty answer.
/// `send` sends prepared bodies unchanged and never adds this.
pub const THINKING_LEVEL: &str = "LOW";

pub const PROMPT_FILE: &str = "distill.md";
pub const SCHEMA_FILE: &str = "families.schema.json";
pub const SYSTEM_FILE: &str = "system.md";

/// The lab's default endpoint: [`MODEL`] at [`LOCATION`].
pub fn endpoint(project: &str) -> String {
    endpoint_for(project, LOCATION, MODEL)
}

/// The streaming endpoint of `model` at `location`. `global` is served by
/// the bare host; a region by its own `{location}-` host.
pub fn endpoint_for(project: &str, location: &str, model: &str) -> String {
    let host = if location == "global" {
        HOST.to_string()
    } else {
        format!("{location}-{HOST}")
    };
    format!(
        "https://{host}/v1/projects/{project}/locations/{location}/publishers/google/models/{model}:streamGenerateContent?alt=sse"
    )
}

/// Whether `s` is safe to put in the endpoint path: letters, digits, `.`, `_`
/// and `-` only, and not the two dot-only values. A value that is not is
/// refused, never sent. `.` and `..` pass the character test but a URL parser
/// resolves them as a path step, which would change which path the request
/// goes to.
pub fn is_path_segment(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

pub struct PromptFiles {
    pub system: Option<String>,
    pub user_template: String,
    pub schema: Value,
}

pub fn load_prompt_files(dir: &Path) -> Result<PromptFiles> {
    let read = |name: &str| -> Result<String> {
        std::fs::read_to_string(dir.join(name))
            .with_context(|| format!("cannot read {} in {}", name, dir.display()))
    };
    let schema_text = read(SCHEMA_FILE)?;
    let schema: Value = serde_json::from_str(&schema_text)
        .with_context(|| format!("{SCHEMA_FILE} is not valid JSON"))?;
    let system = match std::fs::read_to_string(dir.join(SYSTEM_FILE)) {
        Ok(s) => Some(s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).with_context(|| format!("cannot read {SYSTEM_FILE}")),
    };
    Ok(PromptFiles {
        system,
        user_template: read(PROMPT_FILE)?,
        schema,
    })
}

/// Set `generationConfig.thinkingConfig.thinkingLevel` to [`THINKING_LEVEL`].
fn set_thinking(body: &mut Value) {
    body["generationConfig"]["thinkingConfig"] = json!({"thinkingLevel": THINKING_LEVEL});
}

/// The exact bytes `distill` sends and `prompt` prints: the plain body plus
/// the thinking level.
pub fn render_body(
    files: &PromptFiles,
    version: u32,
    previous: Option<&Value>,
    max_output_tokens: u32,
) -> Result<Vec<u8>> {
    let mut body = build_body(files, version, previous, max_output_tokens)?;
    set_thinking(&mut body);
    Ok(serde_json::to_vec_pretty(&body)?)
}

/// The body without any thinking setting, as the v1-400 probes were sent
/// (T2.1b, T2.1c): those files are history and the renderer must keep
/// reproducing them byte for byte.
pub fn render_body_plain(
    files: &PromptFiles,
    version: u32,
    previous: Option<&Value>,
    max_output_tokens: u32,
) -> Result<Vec<u8>> {
    let body = build_body(files, version, previous, max_output_tokens)?;
    Ok(serde_json::to_vec_pretty(&body)?)
}

fn build_body(
    files: &PromptFiles,
    version: u32,
    previous: Option<&Value>,
    max_output_tokens: u32,
) -> Result<Value> {
    let mut user = files
        .user_template
        .replace("{{version}}", &version.to_string());
    if let Some(prev) = previous {
        let pv = prev
            .get("version")
            .and_then(Value::as_u64)
            .map_or_else(|| "?".to_string(), |v| v.to_string());
        let fams = prev.get("families").unwrap_or(&Value::Null);
        user.push_str(&format!(
            "\n\n## Previous definitions (version {pv})\n\nExtend and improve these; keep what works.\n\n```json\n{}\n```\n",
            serde_json::to_string(fams)?
        ));
    }
    let mut body = json!({
        "contents": [{"role": "user", "parts": [{"text": user}]}],
        "generationConfig": {
            "maxOutputTokens": max_output_tokens,
            "responseMimeType": "application/json",
            "responseJsonSchema": files.schema,
        },
    });
    if let Some(sys) = &files.system {
        body["systemInstruction"] = json!({"parts": [{"text": sys}]});
    }
    Ok(body)
}

/// The body of the single repair call: the original request (with the
/// thinking level set, T2.1d), the model's own
/// answer as its turn, and the gate's failures as the next user turn.
pub fn render_repair_body(
    original: &Value,
    output_text: &str,
    failures: &[String],
) -> Result<Vec<u8>> {
    let mut body = original.clone();
    let contents = body
        .get_mut("contents")
        .and_then(Value::as_array_mut)
        .context("the saved request has no contents")?;
    contents.push(json!({"role": "model", "parts": [{"text": output_text}]}));
    let mut msg = String::from(
        "The lab gate rejected your answer for the reasons below. Return the corrected, complete answer in the same schema, fixing every failure and changing nothing else.\n",
    );
    for f in failures {
        msg.push_str("\n- ");
        msg.push_str(f);
    }
    contents.push(json!({"role": "user", "parts": [{"text": msg}]}));
    set_thinking(&mut body);
    Ok(serde_json::to_vec_pretty(&body)?)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The model's answer text (thought parts excluded) from a `generateContent`
/// response. Anything but a clean `STOP` is an error: a cut-off answer is
/// never parsed.
pub fn extract_output(response: &Value) -> Result<String> {
    if let Some(reason) = response
        .pointer("/promptFeedback/blockReason")
        .and_then(Value::as_str)
    {
        bail!("the prompt was blocked: {reason}");
    }
    let cand = response
        .pointer("/candidates/0")
        .context("the response has no candidates")?;
    let finish = cand
        .get("finishReason")
        .and_then(Value::as_str)
        .unwrap_or("missing");
    if finish != "STOP" {
        bail!("finishReason is {finish}, not STOP: the answer is incomplete or withheld");
    }
    let parts = cand
        .pointer("/content/parts")
        .and_then(Value::as_array)
        .context("the candidate has no content parts")?;
    let text: String = parts
        .iter()
        .filter(|p| p.get("thought").and_then(Value::as_bool) != Some(true))
        .filter_map(|p| p.get("text").and_then(Value::as_str))
        .collect();
    if text.is_empty() {
        bail!("the candidate has no text");
    }
    Ok(text)
}

/// The families array from the answer text: `{"families": [...]}` or a bare
/// array.
pub fn parse_families(text: &str) -> Result<Vec<Value>> {
    let v: Value =
        serde_json::from_str(text).map_err(|e| anyhow::anyhow!("the answer is not JSON: {e}"))?;
    match v {
        Value::Array(a) => Ok(a),
        Value::Object(mut o) => match o.remove("families") {
            Some(Value::Array(a)) => Ok(a),
            _ => bail!("the answer has no `families` array"),
        },
        _ => bail!("the answer is neither an array nor an object with `families`"),
    }
}
