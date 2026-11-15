//! Where gated versions go. T6.4 owns this file and adds the Remote Config
//! publisher (one JSON parameter holding the pack, research/firebase.md §6),
//! keeping the previous version and a `rollback` command. The run only needs
//! the two calls below.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Serialize;

/// A published definitions version: its number and its file text.
#[derive(Debug, Clone, PartialEq)]
pub struct Published {
    pub version: u32,
    pub text: String,
}

/// What a publish reports for the record.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Receipt {
    /// Where the version went (a Remote Config parameter, a directory).
    pub target: String,
    pub version: u32,
}

pub trait Publisher {
    /// The version phones are given now, if any.
    fn current(&self) -> Result<Option<Published>>;
    /// Publish a gated version. Only ever called after the gate passed.
    fn publish(&self, version: u32, text: &str) -> Result<Receipt>;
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

    fn publish(&self, version: u32, text: &str) -> Result<Receipt> {
        if let Some(cur) = self.current()?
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
            target: format!("directory {}", self.dir.display()),
            version,
        })
    }
}
