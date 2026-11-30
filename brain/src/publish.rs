//! Where gated versions go.
//!
//! [`DirPublisher`] is the dry-run and test backend: versions as `vN.json`
//! files. [`RemoteConfigPublisher`] is the live one (T6.4): the pack and its
//! version go to the two parameters the app reads, in one full template write
//! guarded by the ETag the read returned, with the version it replaced kept
//! beside it as `_previous` parameters. [`RemoteConfigPublisher::rollback`]
//! puts that pair back in one request, and a rollback leaves its own record.
//!
//! Nothing here prints a token or a project id. Error text from the API is
//! scrubbed of both before it can reach a record.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use clarity_lab::auth::TokenSource;
use clarity_lab::http::{Http, HttpRequest};
use clarity_lab::secret::{Secret, scrub_remote};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::config::RemoteConfigTarget;
use crate::record::RecordFile;

/// The target name a Remote Config publish's receipt carries.
pub const REMOTE_CONFIG_TARGET: &str = "remote-config";
/// The target name a directory publish's receipt carries.
pub const DIRECTORY_TARGET: &str = "directory";

/// The Remote Config REST API. The project is configuration; it is never in a
/// record, and an error naming it is scrubbed.
pub const REMOTE_CONFIG_URL: &str =
    "https://firebaseremoteconfig.googleapis.com/v1/projects/{project}/remoteConfig";

/// Sent on the template read and the write. The live API returns the `ETag`
/// only to a request that asks for gzip: without this header it answers 200
/// with the template and no `ETag`, and nothing could ever be written
/// (T6.4a). The lab's `ReqwestHttp` decodes the gzip answer.
pub const ASK_FOR_GZIP: (&str, &str) = ("Accept-Encoding", "gzip");

/// The suffix of the two parameters that keep the previous published version.
pub const PREVIOUS_SUFFIX: &str = "_previous";

/// Longest API error body kept in an error message, in characters.
const ERROR_DETAIL_CHARS: usize = 400;

/// A published definitions version: its number and its file text.
#[derive(Debug, Clone, PartialEq)]
pub struct Published {
    pub version: u32,
    pub text: String,
}

/// What a publish reports for the record.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Receipt {
    /// The target's name (a Remote Config deployment, a directory), never a
    /// filesystem path: a receipt can enter a committed record.
    pub target: String,
    pub version: u32,
}

pub trait Publisher {
    /// The version phones are given now, if any.
    fn current(&self) -> Result<Option<Published>>;
    /// The highest version number this publisher knows of: the published
    /// version or the one kept for rollback, whichever is higher. A rollback
    /// must not free a number for a new, different pack (issue #25).
    fn highest_known(&self) -> Result<Option<u32>>;
    /// Publish a gated version over `base`, the version this run read and
    /// merged over. The write is refused if the live version is no longer
    /// that one, so a rollback during the run is not silently undone
    /// (issue #23). Only ever called after the gate passed.
    fn publish(&self, base: Option<&Published>, version: u32, text: &str) -> Result<Receipt>;
}

/// Versions as `vN.json` files. `current` is the highest version found in
/// `seed` (read only, such as the repository's `definitions/`) and `dir`;
/// `publish` writes `dir/vN.json` and never overwrites.
pub struct DirPublisher {
    pub seed: Option<PathBuf>,
    pub dir: PathBuf,
}

fn version_of(path: &Path) -> Option<u32> {
    let name = path.file_name()?.to_str()?;
    name.strip_prefix('v')?.strip_suffix(".json")?.parse().ok()
}

fn highest(dir: &Path) -> Result<Option<(u32, PathBuf)>> {
    if !dir.exists() {
        return Ok(None);
    }
    let mut best: Option<(u32, PathBuf)> = None;
    for entry in std::fs::read_dir(dir).with_context(|| format!("cannot read {}", dir.display()))? {
        let p = entry?.path();
        if let Some(v) = version_of(&p)
            && best.as_ref().is_none_or(|(b, _)| v > *b)
        {
            best = Some((v, p));
        }
    }
    Ok(best)
}

impl Publisher for DirPublisher {
    fn current(&self) -> Result<Option<Published>> {
        let mut found = highest(&self.dir)?;
        if let Some(seed) = &self.seed
            && let Some((v, p)) = highest(seed)?
            && found.as_ref().is_none_or(|(b, _)| v > *b)
        {
            found = Some((v, p));
        }
        match found {
            Some((version, path)) => Ok(Some(Published {
                version,
                text: std::fs::read_to_string(&path)
                    .with_context(|| format!("cannot read {}", path.display()))?,
            })),
            None => Ok(None),
        }
    }

    fn highest_known(&self) -> Result<Option<u32>> {
        // A directory publisher keeps no previous slot: the highest file it
        // can see is both the current and the highest known version.
        Ok(self.current()?.map(|p| p.version))
    }

    fn publish(&self, base: Option<&Published>, version: u32, text: &str) -> Result<Receipt> {
        let current = self.current()?;
        // The version this run merged over must still be the live one: a
        // rollback or another publish in between is a refusal, never an
        // overwrite (issue #23).
        let unchanged = match (base, &current) {
            (None, None) => true,
            (Some(base), Some(cur)) => cur.version == base.version && cur.text == base.text,
            _ => false,
        };
        if !unchanged {
            let now = current.as_ref().map_or_else(
                || "nothing".to_string(),
                |c| format!("version {}", c.version),
            );
            bail!(
                "the published version changed since this run read it (it is now {now}); \
                 nothing was written"
            );
        }
        if let Some(cur) = &current
            && version <= cur.version
        {
            bail!(
                "version {version} is not above the published version {}",
                cur.version
            );
        }
        std::fs::create_dir_all(&self.dir)
            .with_context(|| format!("cannot create {}", self.dir.display()))?;
        let path = self.dir.join(format!("v{version}.json"));
        if path.exists() {
            bail!("{} already exists; not overwriting", path.display());
        }
        std::fs::write(&path, text).with_context(|| format!("cannot write {}", path.display()))?;
        Ok(Receipt {
            target: DIRECTORY_TARGET.to_string(),
            version,
        })
    }
}

/// Firebase Remote Config, over the lab's [`Http`] and [`TokenSource`].
///
/// A read returns the full template and its `ETag`; a write sends the full
/// writable template back with that exact `If-Match`, so a template changed by
/// someone else is a conflict, not a silent overwrite. Only the parameters
/// this publisher owns are touched: everything else in `parameters`,
/// `conditions` and `parameterGroups` is passed through unchanged. The
/// version list is not used: it does not carry parameter values.
pub struct RemoteConfigPublisher<'a> {
    project: String,
    target: RemoteConfigTarget,
    http: &'a dyn Http,
    tokens: &'a dyn TokenSource,
}

/// The writable part of a template, plus the ETag the read returned.
struct Template {
    parameters: Map<String, Value>,
    conditions: Option<Value>,
    parameter_groups: Option<Value>,
    etag: String,
}

impl Template {
    /// The writable template: `parameters`, `conditions` and
    /// `parameterGroups`, and nothing the API returned read-only.
    fn body(&self) -> Value {
        let mut out = Map::new();
        out.insert(
            "parameters".to_string(),
            Value::Object(self.parameters.clone()),
        );
        if let Some(c) = &self.conditions {
            out.insert("conditions".to_string(), c.clone());
        }
        if let Some(g) = &self.parameter_groups {
            out.insert("parameterGroups".to_string(), g.clone());
        }
        Value::Object(out)
    }
}

/// What one operation needs after the read: the bearer header for the write,
/// and every value an API error must be scrubbed of.
struct Head {
    authorization: String,
    secrets: Vec<String>,
}

/// What a rollback moved between, for the caller's record.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RollbackReceipt {
    /// The target's name, never a filesystem path.
    pub target: String,
    /// The version phones are being moved away from.
    pub from: u32,
    /// The version restored.
    pub to: u32,
    /// The restored pack's size in bytes.
    pub restored_bytes: usize,
    /// The restored pack itself. The caller writes it into the record as
    /// `v<N>.json`; it is not part of the receipt's JSON.
    #[serde(skip)]
    pub text: String,
}

/// The `rollback.json` of a rollback record.
pub const ROLLBACK_FILE: &str = "rollback.json";

/// What a rollback leaves in the run record: who, why, and which version moved
/// where. The restored pack sits beside it as `v<N>.json`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RollbackRecord {
    pub record_format: u32,
    /// When the rollback was applied: RFC 3339 UTC.
    pub at: String,
    /// The account or role that rolled back. Never an e-mail.
    pub by: String,
    pub why: String,
    pub from: u32,
    pub to: u32,
    /// The target's name, never a filesystem path.
    pub target: String,
    pub restored_bytes: usize,
}

impl RollbackRecord {
    pub fn new(
        at: impl Into<String>,
        by: impl Into<String>,
        why: impl Into<String>,
        receipt: &RollbackReceipt,
    ) -> Self {
        RollbackRecord {
            record_format: crate::record::RECORD_FORMAT,
            at: at.into(),
            by: by.into(),
            why: why.into(),
            from: receipt.from,
            to: receipt.to,
            target: receipt.target.clone(),
            restored_bytes: receipt.restored_bytes,
        }
    }

    /// The record's files: this summary and the restored pack as `v<N>.json`,
    /// byte for byte what the rollback put back.
    pub fn files(&self, restored: &str) -> Result<Vec<RecordFile>> {
        let mut json = serde_json::to_string_pretty(self)?;
        json.push('\n');
        Ok(vec![
            RecordFile {
                name: ROLLBACK_FILE.to_string(),
                bytes: json.into_bytes(),
            },
            RecordFile {
                name: format!("v{}.json", self.to),
                bytes: restored.as_bytes().to_vec(),
            },
        ])
    }
}

/// A rollback id from its time: `rollback-YYYYMMDDThhmmssZ`.
pub fn rollback_id(at: &str) -> String {
    let compact: String = at.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    format!("rollback-{compact}")
}

fn previous_name(name: &str) -> String {
    format!("{name}{PREVIOUS_SUFFIX}")
}

/// A parameter's default value, if it is set and not empty. Empty counts as
/// absent, so a parameter created in the console with no value is no version.
fn value_of(parameters: &Map<String, Value>, key: &str) -> Option<String> {
    parameters
        .get(key)?
        .get("defaultValue")?
        .get("value")?
        .as_str()
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

/// Set one parameter's default value, leaving any other field of that
/// parameter (a description, a conditional value) as it was.
fn set_value(parameters: &mut Map<String, Value>, key: &str, value: &str) -> Result<()> {
    let entry = parameters
        .entry(key.to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    let parameter = entry
        .as_object_mut()
        .with_context(|| format!("the Remote Config parameter {key} is not an object"))?;
    let default = parameter
        .entry("defaultValue".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    let default = default.as_object_mut().with_context(|| {
        format!("the Remote Config parameter {key} has a defaultValue that is not an object")
    })?;
    default.insert("value".to_string(), Value::String(value.to_string()));
    Ok(())
}

/// A version parameter: ASCII digits only, and it must fit a `u32`.
fn parse_version(key: &str, value: &str) -> Result<u32> {
    if !value.is_empty()
        && value.chars().all(|c| c.is_ascii_digit())
        && let Ok(v) = value.parse::<u32>()
    {
        return Ok(v);
    }
    bail!("the Remote Config parameter {key} is not a whole version number")
}

/// A scrubbed API error: the status and a bounded part of the body, with the
/// token and the project id replaced.
fn api_error(status: u16, body: &[u8], secrets: &[&str]) -> anyhow::Error {
    let text = String::from_utf8_lossy(body);
    let mut detail = scrub_remote(text.trim(), secrets);
    if detail.chars().count() > ERROR_DETAIL_CHARS {
        let cut: String = detail.chars().take(ERROR_DETAIL_CHARS).collect();
        detail = format!("{cut}...");
    }
    if detail.is_empty() {
        anyhow!("the Remote Config API answered HTTP {status}")
    } else {
        anyhow!("the Remote Config API answered HTTP {status}: {detail}")
    }
}

fn refs(values: &[String]) -> Vec<&str> {
    values.iter().map(String::as_str).collect()
}

impl<'a> RemoteConfigPublisher<'a> {
    pub fn new(
        project: &str,
        target: &RemoteConfigTarget,
        http: &'a dyn Http,
        tokens: &'a dyn TokenSource,
    ) -> Self {
        RemoteConfigPublisher {
            project: project.to_string(),
            target: target.clone(),
            http,
            tokens,
        }
    }

    fn url(&self) -> String {
        REMOTE_CONFIG_URL.replace("{project}", &self.project)
    }

    fn pack_parameter(&self) -> &str {
        &self.target.pack_parameter
    }

    fn version_parameter(&self) -> &str {
        &self.target.version_parameter
    }

    fn previous_pack_parameter(&self) -> String {
        previous_name(self.pack_parameter())
    }

    fn previous_version_parameter(&self) -> String {
        previous_name(self.version_parameter())
    }

    /// Read the template and its ETag. A missing ETag is an error: without it
    /// a write cannot be guarded.
    fn fetch(&self) -> Result<(Template, Head)> {
        let token: Secret = self
            .tokens
            .token()
            .context("cannot read the service identity's token")?;
        let mut secrets = self.tokens.scrub_values();
        secrets.push(token.expose().to_string());
        secrets.push(self.project.clone());
        let authorization = format!("Bearer {}", token.expose());
        let (resp, headers) = self
            .http
            .get_with_headers(
                &self.url(),
                &[("Authorization", authorization.as_str()), ASK_FOR_GZIP],
            )
            .map_err(|e| anyhow!("{}", scrub_remote(&e.to_string(), &refs(&secrets))))?;
        if resp.status != 200 {
            return Err(api_error(resp.status, &resp.body, &refs(&secrets)));
        }
        let etag = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("etag"))
            .map(|(_, v)| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                anyhow!("the Remote Config API answered without an ETag header; refusing to write")
            })?;
        let json: Value = serde_json::from_slice(&resp.body)
            .map_err(|_| anyhow!("the Remote Config template is not a JSON object"))?;
        let object = json
            .as_object()
            .ok_or_else(|| anyhow!("the Remote Config template is not a JSON object"))?;
        let parameters = match object.get("parameters") {
            None => Map::new(),
            Some(Value::Object(m)) => m.clone(),
            Some(_) => bail!("the Remote Config template's parameters are not an object"),
        };
        Ok((
            Template {
                parameters,
                conditions: object.get("conditions").cloned(),
                parameter_groups: object.get("parameterGroups").cloned(),
                etag,
            },
            Head {
                authorization,
                secrets,
            },
        ))
    }

    /// One guarded write of the full writable template.
    fn put(&self, head: &Head, template: &Template) -> Result<()> {
        let body = serde_json::to_vec(&template.body())
            .context("cannot render the Remote Config template")?;
        let resp = self
            .http
            .put(&HttpRequest {
                url: self.url(),
                headers: vec![
                    ("Authorization".to_string(), head.authorization.clone()),
                    (ASK_FOR_GZIP.0.to_string(), ASK_FOR_GZIP.1.to_string()),
                    ("Content-Type".to_string(), "application/json".to_string()),
                    ("If-Match".to_string(), template.etag.clone()),
                ],
                body,
            })
            .map_err(|e| anyhow!("{}", scrub_remote(&e.to_string(), &refs(&head.secrets))))?;
        if resp.status == 200 {
            return Ok(());
        }
        if resp.status == 409 || resp.status == 412 {
            bail!(
                "the Remote Config template changed while we held its ETag \
                 (HTTP {} etag conflict); nothing was written",
                resp.status
            );
        }
        Err(api_error(resp.status, &resp.body, &refs(&head.secrets)))
    }

    /// One pair of parameters, as a version. Both absent is `None`; half a
    /// pair or a version that is not a number is an error, never a silent
    /// `None`.
    fn pair(
        &self,
        parameters: &Map<String, Value>,
        pack_key: &str,
        version_key: &str,
        which: &str,
    ) -> Result<Option<Published>> {
        let pack = value_of(parameters, pack_key);
        let version = value_of(parameters, version_key);
        match (pack, version) {
            (None, None) => Ok(None),
            (Some(_), None) => bail!(
                "the {which} pack parameter {pack_key} is set but its version \
                 parameter {version_key} is empty"
            ),
            (None, Some(_)) => bail!(
                "the {which} version parameter {version_key} is set but its pack \
                 parameter {pack_key} is empty"
            ),
            (Some(text), Some(v)) => Ok(Some(Published {
                version: parse_version(version_key, &v)?,
                text,
            })),
        }
    }

    fn current_of(&self, parameters: &Map<String, Value>) -> Result<Option<Published>> {
        self.pair(
            parameters,
            self.pack_parameter(),
            self.version_parameter(),
            "published",
        )
    }

    fn previous_of(&self, parameters: &Map<String, Value>) -> Result<Option<Published>> {
        let pack = self.previous_pack_parameter();
        let version = self.previous_version_parameter();
        self.pair(parameters, &pack, &version, "previous")
    }

    /// The version kept for rollback, if there is one.
    pub fn previous(&self) -> Result<Option<Published>> {
        let (template, _head) = self.fetch()?;
        self.previous_of(&template.parameters)
    }

    /// Put the previous version back in one request, and keep the current one
    /// as the new previous. Refuses before any write when there is nothing to
    /// restore.
    pub fn rollback(&self) -> Result<RollbackReceipt> {
        let (mut template, head) = self.fetch()?;
        let current = self
            .current_of(&template.parameters)?
            .ok_or_else(|| anyhow!("there is no published version to roll back from"))?;
        let previous = self.previous_of(&template.parameters)?.ok_or_else(|| {
            anyhow!("there is no previous version to roll back to; nothing was written")
        })?;
        set_value(
            &mut template.parameters,
            self.pack_parameter(),
            &previous.text,
        )?;
        set_value(
            &mut template.parameters,
            self.version_parameter(),
            &previous.version.to_string(),
        )?;
        let previous_pack = self.previous_pack_parameter();
        let previous_version = self.previous_version_parameter();
        set_value(&mut template.parameters, &previous_pack, &current.text)?;
        set_value(
            &mut template.parameters,
            &previous_version,
            &current.version.to_string(),
        )?;
        self.put(&head, &template)?;
        Ok(RollbackReceipt {
            target: REMOTE_CONFIG_TARGET.to_string(),
            from: current.version,
            to: previous.version,
            restored_bytes: previous.text.len(),
            text: previous.text,
        })
    }
}

impl Publisher for RemoteConfigPublisher<'_> {
    fn current(&self) -> Result<Option<Published>> {
        let (template, _head) = self.fetch()?;
        self.current_of(&template.parameters)
    }

    fn highest_known(&self) -> Result<Option<u32>> {
        let (template, _head) = self.fetch()?;
        let current = self.current_of(&template.parameters)?.map(|p| p.version);
        let previous = self.previous_of(&template.parameters)?.map(|p| p.version);
        // `None` sorts below every `Some`: one rollback slot covers a single
        // rollback, and two rollbacks swap the same pair without lowering the
        // highest number it has held.
        Ok(current.max(previous))
    }

    fn publish(&self, base: Option<&Published>, version: u32, text: &str) -> Result<Receipt> {
        let (mut template, head) = self.fetch()?;
        let current = self.current_of(&template.parameters)?;
        // The fresh read must still be the version the run merged over. The
        // ETag below guards this read-to-write window only; this check covers
        // the whole run, so a rollback while the model calls were in flight
        // is not undone (issue #23).
        let unchanged = match (base, &current) {
            (None, None) => true,
            (Some(base), Some(cur)) => cur.version == base.version && cur.text == base.text,
            _ => false,
        };
        if !unchanged {
            let now = current.as_ref().map_or_else(
                || "nothing".to_string(),
                |c| format!("version {}", c.version),
            );
            bail!(
                "the published version changed since this run read it (it is now {now}); \
                 nothing was written"
            );
        }
        if let Some(cur) = &current
            && version <= cur.version
        {
            bail!(
                "version {version} is not above the published version {}",
                cur.version
            );
        }
        match &current {
            Some(cur) => {
                let previous_pack = self.previous_pack_parameter();
                let previous_version = self.previous_version_parameter();
                set_value(&mut template.parameters, &previous_pack, &cur.text)?;
                set_value(
                    &mut template.parameters,
                    &previous_version,
                    &cur.version.to_string(),
                )?;
            }
            None => {
                // A first publish has nothing to go back to: no stale pair.
                let previous_pack = self.previous_pack_parameter();
                let previous_version = self.previous_version_parameter();
                template.parameters.remove(&previous_pack);
                template.parameters.remove(&previous_version);
            }
        }
        let pack = self.pack_parameter().to_string();
        let version_key = self.version_parameter().to_string();
        set_value(&mut template.parameters, &pack, text)?;
        set_value(&mut template.parameters, &version_key, &version.to_string())?;
        if let Err(e) = self.put(&head, &template) {
            // The write may have landed before its answer was lost. Read the
            // template once more: if it holds exactly what was sent, it did,
            // and the run records a publish rather than a failure (issue #35).
            return match self.current() {
                Ok(Some(cur)) if cur.version == version && cur.text == text => Ok(Receipt {
                    target: REMOTE_CONFIG_TARGET.to_string(),
                    version,
                }),
                Ok(_) => Err(e),
                Err(reread) => Err(e.context(format!(
                    "the template could not be re-read after the publish failed ({reread:#}); \
                     the write may have been applied"
                ))),
            };
        }
        Ok(Receipt {
            target: REMOTE_CONFIG_TARGET.to_string(),
            version,
        })
    }
}
