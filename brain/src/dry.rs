//! The fakes `--dry-run` runs on: an [`Http`] that answers recorded
//! responses and never touches the network, and a token source that holds
//! no credential.
//!
//! A dry run makes two model calls, the triage's and the distiller's, so the
//! replay can serve one recorded answer to each: [`ReplayHttp::by_model`]
//! answers by the model the endpoint URL names, whichever call is made
//! first and whichever of the two is made at all.

use std::cell::{Cell, RefCell};

use anyhow::Result;
use clarity_lab::auth::TokenSource;
use clarity_lab::http::{Http, HttpRequest, HttpResponse};
use clarity_lab::secret::Secret;

/// Answers every POST with `status` and `body`, and remembers the URLs.
pub struct ReplayHttp {
    pub status: u16,
    pub body: Vec<u8>,
    /// One recorded answer per model, when the dry run's two calls each
    /// need their own: a POST to `.../models/{model}:...` gets the answer
    /// recorded for that model instead of `status`/`body`.
    models: Vec<(String, u16, Vec<u8>)>,
    calls: Cell<usize>,
    urls: RefCell<Vec<String>>,
}

impl ReplayHttp {
    /// The single-answer replay: every call gets the same answer.
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        ReplayHttp {
            status,
            body: body.into(),
            models: Vec::new(),
            calls: Cell::new(0),
            urls: RefCell::new(Vec::new()),
        }
    }

    /// One recorded answer per model, for the dry run's two calls: the
    /// triage call goes to `CLARITY_BRAIN_TRIAGE_MODEL` and the distil call
    /// to `CLARITY_BRAIN_DISTILLER_MODEL`, so each call is answered by its
    /// own recorded answer, in any order and whichever of the two is made at
    /// all. Nothing else is answered: a POST the replay holds no answer for
    /// is a wiring bug, and the fake refuses it rather than re-serving one.
    pub fn by_model(answers: Vec<(&str, u16, Vec<u8>)>) -> Self {
        ReplayHttp {
            status: 200,
            body: Vec::new(),
            models: answers
                .into_iter()
                .map(|(model, status, body)| (model.to_string(), status, body))
                .collect(),
            calls: Cell::new(0),
            urls: RefCell::new(Vec::new()),
        }
    }

    /// The model of a Vertex endpoint's URL, its `models/{model}:` segment.
    fn model_of(url: &str) -> Option<&str> {
        url.split("/models/")
            .nth(1)
            .and_then(|rest| rest.split(':').next())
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
        let (status, body) = if self.models.is_empty() {
            (self.status, self.body.clone())
        } else {
            let model = Self::model_of(&req.url).unwrap_or_else(|| {
                panic!("the replay was asked for a URL with no model: {}", req.url)
            });
            let (_, status, body) = self
                .models
                .iter()
                .find(|(m, _, _)| m == model)
                .unwrap_or_else(|| panic!("the replay has no recorded answer for {model}"));
            (*status, body.clone())
        };
        Ok(HttpResponse { status, body })
    }
}

/// A token that is not a credential.
pub struct NoCredential;

impl TokenSource for NoCredential {
    fn token(&self) -> Result<Secret> {
        Ok(Secret::new("dry-run-not-a-token"))
    }
}
