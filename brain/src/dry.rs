//! The fakes `--dry-run` runs on: an [`Http`] that answers recorded
//! responses and never touches the network, and a token source that holds
//! no credential.
//!
//! A dry run makes two model calls, the triage's and the distiller's, so the
//! replay can serve one recorded answer to each. [`ReplayHttp::by_stage`]
//! routes by the call (the triage body has no `responseJsonSchema`, the
//! distil body does) as well as by the model, so one model used for both
//! roles still gets its own answer at each stage (issue #37).
//! [`ReplayHttp::by_model`] is the stage-agnostic form: one recorded answer
//! per model, whichever stage calls it. The comparison uses it, where every
//! call is a distil call.

use std::cell::{Cell, RefCell};

use anyhow::Result;
use clarity_lab::auth::TokenSource;
use clarity_lab::http::{Http, HttpRequest, HttpResponse};
use clarity_lab::secret::Secret;
use serde_json::Value;

/// Which of the dry run's two calls a recorded answer belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Triage,
    Distil,
}

impl Stage {
    fn of(body: &[u8]) -> Option<Self> {
        let body: Value = serde_json::from_slice(body).ok()?;
        if body
            .pointer("/generationConfig/responseJsonSchema")
            .is_some()
        {
            Some(Stage::Distil)
        } else {
            Some(Stage::Triage)
        }
    }

    fn name(self) -> &'static str {
        match self {
            Stage::Triage => "triage",
            Stage::Distil => "distil",
        }
    }
}

/// One recorded answer: for a model, and optionally for one stage only.
struct Answer {
    model: String,
    /// `None` answers any call to `model`; `Some` answers only that stage, so
    /// one model used for both roles can hold two distinct answers.
    stage: Option<Stage>,
    status: u16,
    body: Vec<u8>,
}

/// Answers every POST with `status` and `body`, and remembers the URLs.
pub struct ReplayHttp {
    pub status: u16,
    pub body: Vec<u8>,
    /// Recorded answers, when the dry run's calls each need their own.
    answers: Vec<Answer>,
    calls: Cell<usize>,
    urls: RefCell<Vec<String>>,
}

impl ReplayHttp {
    /// The single-answer replay: every call gets the same answer.
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        ReplayHttp {
            status,
            body: body.into(),
            answers: Vec::new(),
            calls: Cell::new(0),
            urls: RefCell::new(Vec::new()),
        }
    }

    /// One recorded answer per model, not per stage: a POST to
    /// `.../models/{model}:...` gets the answer recorded for that model at
    /// any stage. (The comparison uses this form, where every call is a
    /// distil call; a dry run whose two stages must differ uses
    /// [`Self::by_stage`].) Nothing else is answered: a POST the replay holds
    /// no answer for is a wiring bug, and the fake refuses it rather than
    /// re-serving one.
    pub fn by_model(answers: Vec<(&str, u16, Vec<u8>)>) -> Self {
        ReplayHttp {
            status: 200,
            body: Vec::new(),
            answers: answers
                .into_iter()
                .map(|(model, status, body)| Answer {
                    model: model.to_string(),
                    stage: None,
                    status,
                    body,
                })
                .collect(),
            calls: Cell::new(0),
            urls: RefCell::new(Vec::new()),
        }
    }

    /// One recorded answer per stage, even when both stages name the same
    /// model: the triage call gets `triage_body` and the distil call
    /// `distil_body`. The stage is read from the request body, not from the
    /// order the calls are made.
    pub fn by_stage(
        triage_model: &str,
        triage_body: impl Into<Vec<u8>>,
        distil_model: &str,
        distil_body: impl Into<Vec<u8>>,
    ) -> Self {
        ReplayHttp {
            status: 200,
            body: Vec::new(),
            answers: vec![
                Answer {
                    model: triage_model.to_string(),
                    stage: Some(Stage::Triage),
                    status: 200,
                    body: triage_body.into(),
                },
                Answer {
                    model: distil_model.to_string(),
                    stage: Some(Stage::Distil),
                    status: 200,
                    body: distil_body.into(),
                },
            ],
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
        let (status, body) = if self.answers.is_empty() {
            (self.status, self.body.clone())
        } else {
            let model = Self::model_of(&req.url).unwrap_or_else(|| {
                panic!("the replay was asked for a URL with no model: {}", req.url)
            });
            let stage = Stage::of(&req.body);
            let answer = self
                .answers
                .iter()
                .find(|a| a.model == model && a.stage.is_none_or(|s| Some(s) == stage))
                .unwrap_or_else(|| {
                    panic!(
                        "the replay has no recorded answer for {model} at {}",
                        stage.map_or("an unrecognised call", Stage::name)
                    )
                });
            (answer.status, answer.body.clone())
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
