//! The one place bytes leave the machine. A trait, so every test runs against
//! a fake and no test can reach the network.

use std::fmt;
use std::time::Duration;

use anyhow::{Context, Result};

/// Carbon answered one small structured response after about 13.6 minutes in
/// T0.3's probe (research/carbon.md); a full 65,536-token stream takes longer.
/// The total timeout, body read included, is at least 60 minutes.
pub const HTTP_TIMEOUT: Duration = Duration::from_secs(90 * 60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

pub struct HttpRequest {
    pub url: String,
    /// Header name and value. May hold a bearer token: never printed.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpRequest")
            .field("url", &self.url)
            .field(
                "headers",
                &format_args!("<{} redacted>", self.headers.len()),
            )
            .field("body", &format_args!("<{} bytes>", self.body.len()))
            .finish()
    }
}

#[derive(Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

pub trait Http {
    fn post(&self, req: &HttpRequest) -> Result<HttpResponse>;

    /// One GET (the metadata server's token is one). An implementation that
    /// does not override this refuses, so a fake built for POST alone cannot
    /// reach anything by accident.
    fn get(&self, _url: &str, _headers: &[(&str, &str)]) -> Result<HttpResponse> {
        anyhow::bail!("this Http implementation does not support GET")
    }
}

pub struct ReqwestHttp {
    client: reqwest::blocking::Client,
}

impl ReqwestHttp {
    pub fn new() -> Result<Self> {
        Self::with_timeout(HTTP_TIMEOUT)
    }

    /// A client with its own total timeout, for short calls such as the
    /// metadata server's.
    pub fn with_timeout(timeout: Duration) -> Result<Self> {
        let client = reqwest::blocking::Client::builder()
            .timeout(timeout)
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .context("could not build the HTTP client")?;
        Ok(ReqwestHttp { client })
    }
}

impl Http for ReqwestHttp {
    fn post(&self, req: &HttpRequest) -> Result<HttpResponse> {
        let mut rb = self.client.post(&req.url).body(req.body.clone());
        for (k, v) in &req.headers {
            rb = rb.header(k.as_str(), v.as_str());
        }
        read_response(rb)
    }

    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse> {
        let mut rb = self.client.get(url);
        for (k, v) in headers {
            rb = rb.header(*k, *v);
        }
        read_response(rb)
    }
}

fn read_response(rb: reqwest::blocking::RequestBuilder) -> Result<HttpResponse> {
    let resp = rb
        .send()
        .map_err(|e| anyhow::anyhow!("request failed: {}", e.without_url()))?;
    let status = resp.status().as_u16();
    let body = resp
        .bytes()
        .map_err(|e| anyhow::anyhow!("reading the response failed: {}", e.without_url()))?
        .to_vec();
    Ok(HttpResponse { status, body })
}
