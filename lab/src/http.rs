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
    /// POST and plain GET: the model call, the token exchange, the metadata
    /// server. Built with gzip off, so these requests carry no
    /// `Accept-Encoding` and their answers arrive exactly as before reqwest's
    /// `gzip` feature was enabled.
    client: reqwest::blocking::Client,
    /// [`Http::get_with_headers`] and [`Http::put`] (Remote Config). Built
    /// with gzip on: the request asks for gzip (reqwest adds
    /// `Accept-Encoding: gzip` unless the caller already set the header) and
    /// a gzip answer is decoded before it is returned. The live Remote
    /// Config API returns its `ETag` only to a request that asks for gzip
    /// (T6.4a).
    gzip_client: reqwest::blocking::Client,
}

impl ReqwestHttp {
    pub fn new() -> Result<Self> {
        Self::with_timeout(HTTP_TIMEOUT)
    }

    /// A client with its own total timeout, for short calls such as the
    /// metadata server's.
    pub fn with_timeout(timeout: Duration) -> Result<Self> {
        let build = |gzip: bool| {
            reqwest::blocking::Client::builder()
                .timeout(timeout)
                .connect_timeout(CONNECT_TIMEOUT)
                .gzip(gzip)
                .build()
                .context("could not build the HTTP client")
        };
        Ok(ReqwestHttp {
            client: build(false)?,
            gzip_client: build(true)?,
        })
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
        let mut rb = self.gzip_client.get(url);
        for (k, v) in headers {
            rb = rb.header(*k, *v);
        }
        read_response_with_headers(rb)
    }

    fn put(&self, req: &HttpRequest) -> Result<HttpResponse> {
        let mut rb = self.gzip_client.put(&req.url).body(req.body.clone());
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

#[cfg(test)]
mod tests {
    //! `ReqwestHttp` itself, against a server on the loopback interface: what
    //! each method really puts on the wire, and what it hands back (T6.4a).
    //! Nothing leaves the machine.

    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread::JoinHandle;

    use super::*;

    /// `{"ok":true}`, gzipped (gzip -9 -n).
    const GZIPPED: [u8; 31] = [
        0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x03, 0xab, 0x56, 0xca, 0xcf, 0x56,
        0xb2, 0x2a, 0x29, 0x2a, 0x4d, 0xad, 0x05, 0x00, 0x90, 0x5f, 0xd4, 0xa7, 0x0b, 0x00, 0x00,
        0x00,
    ];
    const PLAIN: &[u8] = br#"{"ok":true}"#;

    /// The whole request, lower-cased: the head, then exactly
    /// `Content-Length` bytes of body. Reading the body before answering
    /// keeps the socket from closing with unread data, which would reset
    /// the connection under the client's feet.
    fn read_head(stream: &mut TcpStream) -> String {
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            if stream.read(&mut byte).unwrap() == 0 {
                break;
            }
            head.push(byte[0]);
        }
        let text = String::from_utf8_lossy(&head).to_ascii_lowercase();
        let length = text
            .lines()
            .find_map(|l| l.strip_prefix("content-length:"))
            .map_or(0, |v| v.trim().parse::<usize>().unwrap());
        let mut body = vec![0u8; length];
        stream.read_exact(&mut body).unwrap();
        text + &String::from_utf8_lossy(&body).to_ascii_lowercase()
    }

    /// Serves one request the way the live Remote Config API does: a gzip
    /// body and an ETag to a request that asks for gzip, the plain body and
    /// no ETag to any other. Returns the request it saw, head then body.
    fn serve_once() -> (String, JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/template", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let head = read_head(&mut stream);
            let asked = head
                .lines()
                .any(|l| l.starts_with("accept-encoding:") && l.contains("gzip"));
            let (extra, body): (&str, &[u8]) = if asked {
                ("ETag: \"etag-7\"\r\nContent-Encoding: gzip\r\n", &GZIPPED)
            } else {
                ("", PLAIN)
            };
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
            head
        });
        (url, handle)
    }

    fn client() -> ReqwestHttp {
        ReqwestHttp::with_timeout(Duration::from_secs(20)).unwrap()
    }

    fn etag(headers: &[(String, String)]) -> Option<&str> {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("etag"))
            .map(|(_, v)| v.as_str())
    }

    #[test]
    fn a_get_with_headers_asks_for_gzip_and_returns_the_etag_and_the_decoded_body() {
        // With the caller's own Accept-Encoding, as the publisher sends it.
        let (url, server) = serve_once();
        let (resp, headers) = client()
            .get_with_headers(&url, &[("Accept-Encoding", "gzip")])
            .unwrap();
        let head = server.join().unwrap();
        assert_eq!(head.matches("accept-encoding:").count(), 1, "sent once");
        assert!(head.contains("accept-encoding: gzip\r\n"));
        assert_eq!(resp.status, 200);
        assert_eq!(etag(&headers), Some("\"etag-7\""));
        assert_eq!(resp.body, PLAIN, "the gzip answer is decoded");

        // Without it, the client asks on its own.
        let (url, server) = serve_once();
        let (resp, headers) = client().get_with_headers(&url, &[]).unwrap();
        let head = server.join().unwrap();
        assert!(head.contains("accept-encoding: gzip"));
        assert_eq!(etag(&headers), Some("\"etag-7\""));
        assert_eq!(resp.body, PLAIN);
    }

    #[test]
    fn a_put_asks_for_gzip_and_its_answer_is_decoded() {
        let (url, server) = serve_once();
        let resp = client()
            .put(&HttpRequest {
                url,
                headers: vec![
                    ("If-Match".to_string(), "\"etag-6\"".to_string()),
                    ("Accept-Encoding".to_string(), "gzip".to_string()),
                ],
                body: b"{}".to_vec(),
            })
            .unwrap();
        let head = server.join().unwrap();
        assert!(head.starts_with("put "));
        assert_eq!(head.matches("accept-encoding:").count(), 1, "sent once");
        assert!(head.contains("accept-encoding: gzip\r\n"));
        assert!(head.contains("if-match: \"etag-6\""));
        assert_eq!(resp.body, PLAIN);
    }

    #[test]
    fn a_post_and_a_plain_get_send_no_accept_encoding_and_are_left_alone() {
        // The model call and the token calls go through these two. With
        // reqwest's gzip feature on they must still send no Accept-Encoding,
        // so their answers arrive as they always did.
        let (url, server) = serve_once();
        let resp = client()
            .post(&HttpRequest {
                url,
                headers: vec![("Content-Type".to_string(), "application/json".to_string())],
                body: b"{}".to_vec(),
            })
            .unwrap();
        let head = server.join().unwrap();
        assert!(head.starts_with("post "));
        assert!(
            !head.contains("accept-encoding"),
            "a POST asks for no coding"
        );
        assert_eq!(resp.body, PLAIN);

        let (url, server) = serve_once();
        let resp = client()
            .get(&url, &[("Metadata-Flavor", "Google")])
            .unwrap();
        let head = server.join().unwrap();
        assert!(head.starts_with("get "));
        assert!(
            !head.contains("accept-encoding"),
            "a GET asks for no coding"
        );
        assert_eq!(resp.body, PLAIN);
    }
}
