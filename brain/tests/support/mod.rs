//! Faked Firestore and Cloud Storage REST APIs, offline. Nothing here opens a
//! socket or reads a credential: the cloud backends talk to these through the
//! lab's `Http` trait, exactly as they talk to the real services through
//! `ReqwestHttp`. A fake records method, URL and body, but never a token.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use anyhow::Result;
use clarity_lab::auth::TokenSource;
use clarity_lab::http::{Http, HttpRequest, HttpResponse};
use clarity_lab::secret::Secret;
use serde_json::{Map, Value, json};

pub const PROJECT: &str = "cloud-test-project";
pub const BUCKET: &str = "cloud-test-bucket";
pub const SUBS: &str = "submissions";
pub const CONSUMED: &str = "brain_consumed";

/// One call the cloud backend made. Tokens are reduced to a boolean so no
/// secret is kept, printed or compared by value.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub method: &'static str,
    pub url: String,
    pub body: Vec<u8>,
    pub bearer: bool,
}

/// Query values are percent-encoded on the wire; decode them the way the real
/// services do before comparing object names or document ids.
pub fn unescape(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = &value[i + 1..i + 3];
            if let Ok(b) = u8::from_str_radix(hex, 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).expect("a decoded name is UTF-8")
}

impl Seen {
    fn of(method: &'static str, url: &str, body: &[u8], headers: &[(&str, &str)]) -> Self {
        Seen {
            method,
            url: url.to_string(),
            body: body.to_vec(),
            bearer: headers
                .iter()
                .any(|(k, v)| k.eq_ignore_ascii_case("authorization") && v.starts_with("Bearer ")),
        }
    }
}

/// The runtime's service identity, replaced by a harmless token.
pub struct FixedToken;

impl TokenSource for FixedToken {
    fn token(&self) -> Result<Secret> {
        Ok(Secret::new("fake-service-token"))
    }
}

/// A Firestore typed value for a plain JSON field. `created_at` is written as
/// a timestamp, the way Firestore returns the server-set value, so the
/// backend's typed-value conversion is exercised on every run.
fn field(name: &str, value: &Value) -> Value {
    if name == "created_at" {
        return json!({"timestampValue": value});
    }
    match value {
        Value::String(s) => json!({"stringValue": s}),
        Value::Number(n) => json!({"integerValue": n.to_string()}),
        Value::Bool(b) => json!({"booleanValue": b}),
        Value::Null => json!({"nullValue": null}),
        Value::Object(m) => {
            let fields: Map<String, Value> =
                m.iter().map(|(k, v)| (k.clone(), field(k, v))).collect();
            json!({"mapValue": {"fields": fields}})
        }
        Value::Array(a) => {
            let values: Vec<Value> = a
                .iter()
                .enumerate()
                .map(|(i, v)| field(&format!("item{i}"), v))
                .collect();
            json!({"arrayValue": {"values": values}})
        }
    }
}

/// One Firestore document as the REST API returns it.
pub fn document(id: &str, plain: &Value) -> Value {
    let fields: Map<String, Value> = plain
        .as_object()
        .expect("a submission is an object")
        .iter()
        .map(|(k, v)| (k.clone(), field(k, v)))
        .collect();
    json!({
        "name": format!("projects/{PROJECT}/databases/(default)/documents/{SUBS}/{id}"),
        "fields": fields,
    })
}

/// A marker document as the consumed collection returns it.
fn marker(id: &str) -> Value {
    json!({
        "name": format!("projects/{PROJECT}/databases/(default)/documents/{CONSUMED}/{id}"),
        "fields": {"id": {"stringValue": id}},
    })
}

pub struct FakeCloud {
    docs: RefCell<Vec<Value>>,
    consumed_ids: RefCell<Vec<String>>,
    pub objects: RefCell<BTreeMap<String, Vec<u8>>>,
    pub seen: RefCell<Vec<Seen>>,
    /// Number of uploads to answer with HTTP 503 before succeeding (the
    /// name predates T6.6, when uploads were wrongly sent as PUT).
    pub fail_puts: Cell<u32>,
    /// Split each list into two pages to exercise page tokens.
    pub paginate: bool,
}

impl FakeCloud {
    pub fn new(docs: Vec<Value>) -> Self {
        FakeCloud {
            docs: RefCell::new(docs),
            consumed_ids: RefCell::new(Vec::new()),
            objects: RefCell::new(BTreeMap::new()),
            seen: RefCell::new(Vec::new()),
            fail_puts: Cell::new(0),
            paginate: false,
        }
    }

    /// The submission ids the backend marked consumed, as written by the
    /// service identity (the real document ids, never `<invalid id>`).
    pub fn consumed(&self) -> Vec<String> {
        let mut ids = self.consumed_ids.borrow().clone();
        ids.sort();
        ids
    }

    pub fn calls(&self, method: &str) -> Vec<Seen> {
        self.seen
            .borrow()
            .iter()
            .filter(|s| s.method == method)
            .cloned()
            .collect()
    }

    pub fn every_call_uses_the_service_identity(&self) -> bool {
        self.seen.borrow().iter().all(|s| s.bearer)
    }

    fn collection_of(url: &str) -> &'static str {
        if url.contains(&format!("/documents/{SUBS}")) {
            SUBS
        } else if url.contains(&format!("/documents/{CONSUMED}")) {
            CONSUMED
        } else {
            panic!("the fake was asked for an unexpected URL: {url}");
        }
    }

    fn list(&self, collection: &str, page: bool) -> Value {
        let docs: Vec<Value> = if collection == SUBS {
            self.docs.borrow().clone()
        } else {
            self.consumed_ids
                .borrow()
                .iter()
                .map(|id| marker(id))
                .collect()
        };
        if self.paginate && docs.len() > 1 {
            let split = docs.len() / 2;
            if page {
                return json!({"documents": docs.into_iter().skip(split).collect::<Vec<_>>()});
            }
            return json!({
                "documents": docs.into_iter().take(split).collect::<Vec<_>>(),
                "nextPageToken": "page-2",
            });
        }
        json!({"documents": docs})
    }
}

/// Cloud Storage's media upload is `POST /upload/storage/v1/b/{bucket}/o`.
/// The live API has no `PUT` route there: it answers 404, and so does this
/// fake (T6.6: the first live cloud record write failed exactly that way).
const UPLOAD_PATH: &str = "/upload/storage/v1/b/";

impl FakeCloud {
    /// The record uploads, in order.
    pub fn uploads(&self) -> Vec<Seen> {
        self.calls("POST")
            .into_iter()
            .filter(|s| s.url.contains(UPLOAD_PATH))
            .collect()
    }

    fn upload(&self, req: &HttpRequest) -> Result<HttpResponse> {
        let fail = self.fail_puts.get();
        if fail > 0 {
            self.fail_puts.set(fail - 1);
            return Ok(HttpResponse {
                status: 503,
                body: Vec::new(),
            });
        }
        let name = req
            .url
            .rsplit("name=")
            .next()
            .expect("an upload names its object");
        self.objects
            .borrow_mut()
            .insert(unescape(name), req.body.clone());
        Ok(HttpResponse {
            status: 200,
            body: br#"{"name":"stored"}"#.to_vec(),
        })
    }
}

impl Http for FakeCloud {
    fn post(&self, req: &HttpRequest) -> Result<HttpResponse> {
        self.seen.borrow_mut().push(Seen::of(
            "POST",
            &req.url,
            &req.body,
            &req.headers
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect::<Vec<_>>(),
        ));
        if req.url.contains(UPLOAD_PATH) {
            return self.upload(req);
        }
        let id = req
            .url
            .rsplit("documentId=")
            .next()
            .expect("a consume marker names its document");
        self.consumed_ids.borrow_mut().push(unescape(id));
        Ok(HttpResponse {
            status: 201,
            body: br#"{"name":"created"}"#.to_vec(),
        })
    }

    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse> {
        self.seen
            .borrow_mut()
            .push(Seen::of("GET", url, &[], headers));
        let collection = Self::collection_of(url);
        let body = self.list(collection, url.contains("pageToken="));
        Ok(HttpResponse {
            status: 200,
            body: serde_json::to_vec(&body).expect("a Firestore list is JSON"),
        })
    }

    fn put(&self, req: &HttpRequest) -> Result<HttpResponse> {
        self.seen.borrow_mut().push(Seen::of(
            "PUT",
            &req.url,
            &req.body,
            &req.headers
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect::<Vec<_>>(),
        ));
        // No such route on the live API.
        Ok(HttpResponse {
            status: 404,
            body: br#"{"error":{"code":404,"message":"Not Found"}}"#.to_vec(),
        })
    }
}
