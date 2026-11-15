//! Application Default Credentials for the brain, in ADC's own order:
//!
//! 1. `GOOGLE_APPLICATION_CREDENTIALS` set: the lab's [`AdcTokens`] over the
//!    user credential it names (a desktop run, after `source tools/env.sh`).
//! 2. Otherwise the runtime's service identity, from the metadata server
//!    (Cloud Run). No key file exists anywhere in this path.
//!
//! The metadata server is the one GET the brain makes; the lab's [`Http`]
//! trait is POST-only, so it has its own small trait and fake.

use anyhow::{Result, bail};
use clarity_lab::auth::{AdcTokens, Credentials, TokenSource};
use clarity_lab::http::Http;
use clarity_lab::secret::Secret;
use serde_json::Value;

/// The metadata server's token for the default service account. Fixed by
/// the platform; never read from configuration.
pub const METADATA_TOKEN_URL: &str =
    "http://metadata.google.internal/computeMetadata/v1/instance/service-accounts/default/token";

/// One GET to the metadata server: status and body.
pub trait MetadataGet {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<(u16, Vec<u8>)>;
}

pub struct ReqwestMetadata {
    client: reqwest::blocking::Client,
}

impl ReqwestMetadata {
    pub fn new() -> Result<Self> {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|e| anyhow::anyhow!("could not build the metadata client: {e}"))?;
        Ok(ReqwestMetadata { client })
    }
}

impl MetadataGet for ReqwestMetadata {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<(u16, Vec<u8>)> {
        let mut rb = self.client.get(url);
        for (k, v) in headers {
            rb = rb.header(*k, *v);
        }
        let resp = rb
            .send()
            .map_err(|e| anyhow::anyhow!("metadata request failed: {}", e.without_url()))?;
        let status = resp.status().as_u16();
        let body = resp
            .bytes()
            .map_err(|e| {
                anyhow::anyhow!("reading the metadata answer failed: {}", e.without_url())
            })?
            .to_vec();
        Ok((status, body))
    }
}

/// The runtime's service identity.
pub struct MetadataTokens<G: MetadataGet> {
    pub get: G,
}

impl<G: MetadataGet> TokenSource for MetadataTokens<G> {
    fn token(&self) -> Result<Secret> {
        let (status, body) = self
            .get
            .get(METADATA_TOKEN_URL, &[("Metadata-Flavor", "Google")])?;
        if status != 200 {
            // Nothing from the body: it is not needed to diagnose a status.
            bail!("the metadata server answered HTTP {status} for the service identity's token");
        }
        let json: Option<Value> = serde_json::from_slice(&body).ok();
        match json
            .as_ref()
            .and_then(|j| j.get("access_token"))
            .and_then(Value::as_str)
        {
            Some(t) if !t.is_empty() => Ok(Secret::new(t)),
            _ => bail!("the metadata server answered without an access token"),
        }
    }
}

/// ADC's choice of source, as above.
pub fn adc<'a>(http: &'a dyn Http) -> Result<Box<dyn TokenSource + 'a>> {
    if std::env::var_os("GOOGLE_APPLICATION_CREDENTIALS").is_some() {
        Ok(Box::new(AdcTokens {
            http,
            creds: Credentials::from_env()?,
        }))
    } else {
        Ok(Box::new(MetadataTokens {
            get: ReqwestMetadata::new()?,
        }))
    }
}
