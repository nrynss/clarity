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

    /// One GET that also returns the response headers (Remote Config's ETag
    /// is one). The default is [`Http::get`] with no headers, so a fake built
    /// for GET alone still compiles and cannot write by accident.
    fn get_with_headers(
        &self,
        url: &str,
        headers: &[(&str, &str)],
    ) -> Result<(HttpResponse, Vec<(String, String)>)> {
        Ok((self.get(url, headers)?, Vec::new()))
    }

    /// One PUT, with the request's own headers and body. An implementation
    /// that does not override this refuses.
    fn put(&self, _req: &HttpRequest) -> Result<HttpResponse> {
        anyhow::bail!("this Http implementation does not support PUT")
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

    fn get_with_headers(
        &self,
        url: &str,
        headers: &[(&str, &str)],
    ) -> Result<(HttpResponse, Vec<(String, String)>)> {
        let mut rb = self.client.get(url);
        for (k, v) in headers {
            rb = rb.header(*k, *v);
        }
        read_response_with_headers(rb)
    }

    fn put(&self, req: &HttpRequest) -> Result<HttpResponse> {
        let mut rb = self.client.put(&req.url).body(req.body.clone());
        for (k, v) in &req.headers {
            rb = rb.header(k.as_str(), v.as_str());
        }
        read_response(rb)
    }
}

fn read_response(rb: reqwest::blocking::RequestBuilder) -> Result<HttpResponse> {
    Ok(read_response_with_headers(rb)?.0)
}

fn read_response_with_headers(
    rb: reqwest::blocking::RequestBuilder,
) -> Result<(HttpResponse, Vec<(String, String)>)> {
    let resp = rb
        .send()
        .map_err(|e| anyhow::anyhow!("request failed: {}", e.without_url()))?;
    let status = resp.status().as_u16();
    // Only headers that are valid ASCII text are kept; the ETag is quoted
    // ASCII. A header that is not is dropped rather than lossily changed.
    let headers = resp
        .headers()
        .iter()
        .filter_map(|(k, v)| {
            v.to_str()
                .ok()
                .map(|v| (k.as_str().to_string(), v.to_string()))
        })
        .collect();
    let body = resp
        .bytes()
        .map_err(|e| anyhow::anyhow!("reading the response failed: {}", e.without_url()))?
        .to_vec();
    Ok((HttpResponse { status, body }, headers))
}
