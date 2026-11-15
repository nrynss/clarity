//! The fakes `--dry-run` runs on: an [`Http`] that answers every request
//! with one recorded response and never touches the network, and a token
//! source that holds no credential.

use std::cell::{Cell, RefCell};

use anyhow::Result;
use clarity_lab::auth::TokenSource;
use clarity_lab::http::{Http, HttpRequest, HttpResponse};
use clarity_lab::secret::Secret;

/// Answers every POST with `status` and `body`, and remembers the URLs.
pub struct ReplayHttp {
    pub status: u16,
    pub body: Vec<u8>,
    calls: Cell<usize>,
    urls: RefCell<Vec<String>>,
}

impl ReplayHttp {
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        ReplayHttp {
            status,
            body: body.into(),
            calls: Cell::new(0),
            urls: RefCell::new(Vec::new()),
        }
    }

    pub fn calls(&self) -> usize {
        self.calls.get()
    }

    pub fn urls(&self) -> Vec<String> {
        self.urls.borrow().clone()
    }
}

impl Http for ReplayHttp {
    fn post(&self, req: &HttpRequest) -> Result<HttpResponse> {
        self.calls.set(self.calls.get() + 1);
        self.urls.borrow_mut().push(req.url.clone());
        Ok(HttpResponse {
            status: self.status,
            body: self.body.clone(),
        })
    }
}

/// A token that is not a credential.
pub struct NoCredential;

impl TokenSource for NoCredential {
    fn token(&self) -> Result<Secret> {
        Ok(Secret::new("dry-run-not-a-token"))
    }
}
