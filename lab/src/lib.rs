//! clarity-lab: the desktop CLI that asks `gemini-4-carbon` (Vertex AI, through
//! Application Default Credentials) for scam-definition families, gates them
//! with clarity-core and writes `definitions/vN.json`.
//!
//! Everything that can reach the network sits behind [`http::Http`] and
//! [`auth::TokenSource`], so the tests replay `testdata/carbon/` recordings.

pub mod auth;
pub mod cost;
pub mod distill;
pub mod http;
pub mod ids;
pub mod probes;
pub mod request;
pub mod secret;
pub mod stream;
pub mod tune;
