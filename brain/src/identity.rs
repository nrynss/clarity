//! Application Default Credentials for the brain, in ADC's own order:
//!
//! 1. `GOOGLE_APPLICATION_CREDENTIALS` set: the lab's [`AdcTokens`] over the
//!    user credential it names (a desktop run, after `source tools/env.sh`).
//! 2. Otherwise the runtime's service identity, from the metadata server
//!    (Cloud Run). No key file exists anywhere in this path.
//!
//! The metadata server is one GET, made through the lab's [`Http::get`], so
//! the lab's fakes serve it too.

use std::time::Duration;

use anyhow::{Result, bail};
use clarity_lab::auth::{AdcTokens, Credentials, TokenSource};
use clarity_lab::http::{Http, ReqwestHttp};
use clarity_lab::secret::Secret;
use serde_json::Value;

/// The metadata server's token for the default service account. Fixed by
/// the platform; never read from configuration.
pub const METADATA_TOKEN_URL: &str =
    "http://metadata.google.internal/computeMetadata/v1/instance/service-accounts/default/token";

/// The metadata server is on the same host: a short answer, or none.
const METADATA_TIMEOUT: Duration = Duration::from_secs(30);

/// The runtime's service identity, over any [`Http`] that answers GET.
pub struct MetadataTokens<H: Http> {
    pub http: H,
}

impl<H: Http> TokenSource for MetadataTokens<H> {
    fn token(&self) -> Result<Secret> {
        let resp = self
            .http
            .get(METADATA_TOKEN_URL, &[("Metadata-Flavor", "Google")])?;
        if resp.status != 200 {
            // Nothing from the body: it is not needed to diagnose a status.
            bail!(
                "the metadata server answered HTTP {} for the service identity's token",
                resp.status
            );
        }
        let json: Option<Value> = serde_json::from_slice(&resp.body).ok();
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
            http: ReqwestHttp::with_timeout(METADATA_TIMEOUT)?,
        }))
    }
}
