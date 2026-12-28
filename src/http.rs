// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! One request and its answer.

use std::error::Error as _;
use std::fmt::Write as _;
use std::io;
use std::time::Duration;

use reqwest::header::{AUTHORIZATION, CONTENT_ENCODING, CONTENT_TYPE, HeaderMap, HeaderValue, USER_AGENT};
use reqwest::{Method, Url};
use serde::Serialize;
use serde_json::Value;

use crate::client::{Core, header_text};
use crate::error::{REDIRECT, TIMEOUT};
use crate::read::{self, Read};
use crate::{ApiError, Ask, DetailsError, Error, NetworkError, Problem, RawResponse};

/// The largest answer that is read. No answer of the API comes near it, and a larger one could fill the memory.
const LARGEST_BODY: usize = 32 * 1024 * 1024;

/// Where a client sends its requests.
pub(crate) enum Network {
    Real(reqwest::Client),
    /// Holds nothing that could open a connection.
    #[cfg(feature = "testing")]
    Fake(std::sync::Arc<crate::testing::Script>),
}

/// One call of the API, whatever the number of its tries.
pub(crate) struct Call {
    method: Method,
    /// From `/v1/`, percent-encoded, with its query.
    path: String,
    body: Option<Vec<u8>>,
    idempotency_key: Option<HeaderValue>,
    /// Of one try; `None` is the client's.
    timeout: Option<Duration>,
    /// Never tried again.
    pub(crate) once: bool,
    /// Made by the SDK inside a call of the caller: it has the default tries, and `on_retry` does not hear of them.
    pub(crate) is_own: bool,
}

impl Call {
    pub(crate) fn new(method: Method, path: impl Into<String>) -> Self {
        Self { method, path: path.into(), body: None, idempotency_key: None, timeout: None, once: false, is_own: false }
    }

    /// Adds what a filter names to the query. The fields that are not set are not sent.
    pub(crate) fn query(mut self, filters: &impl Serialize) -> Result<Self, Error> {
        let Ok(Value::Object(filters)) = serde_json::to_value(filters) else {
            return Err(Error::config("the filters cannot be written as a query"));
        };
        for (name, value) in filters {
            match value {
                Value::Array(items) => items.iter().for_each(|item| self.add_value_to_query(&name, item)),
                value => self.add_value_to_query(&name, &value),
            }
        }
        Ok(self)
    }

    fn add_value_to_query(&mut self, name: &str, value: &Value) {
        match value {
            Value::String(text) => self.add_to_query(name, text),
            other => self.add_to_query(name, &other.to_string()),
        }
    }

    pub(crate) fn add_to_query(&mut self, name: &str, text: &str) {
        self.path.push(if self.path.contains('?') { '&' } else { '?' });
        push_encoded(&mut self.path, name);
        self.path.push('=');
        push_encoded(&mut self.path, text);
    }

    pub(crate) fn json(mut self, body: &impl Serialize) -> Result<Self, Error> {
        let body = serde_json::to_vec(body)
            .map_err(|error| Error::config(format!("the request cannot be written as JSON: {error}")))?;
        self.body = Some(body);
        Ok(self)
    }

    /// Sends the key of the caller as it is, or a new random one.
    pub(crate) fn idempotent(mut self, key: Option<&str>) -> Result<Self, Error> {
        let value = match key {
            Some(key) => header_text(key).ok_or_else(|| {
                Error::config("idempotency_key: the key is empty, only white space, or holds a control character")
            }),
            None => random_uuid().and_then(|key| header_text(&key)).ok_or_else(|| {
                Error::config("idempotency_key: this platform gives no random numbers for a key, so set one")
            }),
        };
        self.idempotency_key = Some(value?);
        Ok(self)
    }

    /// Makes it one try with a time limit of its own.
    pub(crate) fn once_within(mut self, limit: Duration) -> Self {
        self.timeout = Some(limit);
        self.once = true;
        self
    }
}

/// A whole HTTP answer; of a redirect, only the status.
#[derive(Debug)]
pub(crate) struct Answer {
    pub(crate) status: u16,
    headers: HeaderMap,
    /// `None` when it is too large or packed. The SDK asks for no packed answer and cannot unpack one.
    body: Option<Vec<u8>>,
}

/// Why one try gave nothing.
pub(crate) struct Failure {
    pub(crate) error: Error,
    /// Whatever the error says, another try would not help.
    pub(crate) is_final: bool,
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self { error, is_final: false }
    }
}

impl Answer {
    /// The object in the body of a 2xx. An answer that holds none is an error, and final: the API did the work.
    pub(crate) fn object<T: Read>(&self) -> Result<T, Error> {
        self.body.as_deref().and_then(read::object).ok_or_else(|| self.unusable())
    }

    /// The object that a write made or changed. One without an ID is an error: nobody could say which one it is.
    pub(crate) fn written<T: Read>(&self, id_of: impl Fn(&T) -> &str) -> Result<T, Error> {
        self.object().and_then(|written: T| {
            if in_path("", "id", id_of(&written), "").is_ok() { Ok(written) } else { Err(self.unusable()) }
        })
    }

    /// The ask that was asked for. Another one is an error, because its answer must never count for this one.
    pub(crate) fn ask(&self, ask_id: &str) -> Result<Ask, Error> {
        self.object()
            .and_then(|ask: Ask| if ask.id.eq_ignore_ascii_case(ask_id) { Ok(ask) } else { Err(self.unusable()) })
    }

    /// Checks the answer of a call that returns nothing. Another 2xx, such as a page of a proxy, does not say that the
    /// API did the work.
    pub(crate) fn nothing(&self, status: u16) -> Result<(), Error> {
        if self.status == status { Ok(()) } else { Err(self.unusable()) }
    }

    /// Whether an earlier call with the same key did the work. A key the SDK made belongs to this call alone, so there
    /// the header only tells of an earlier try.
    pub(crate) fn is_replayed(&self, key_of_caller: Option<&str>) -> bool {
        key_of_caller.is_some() && self.header("idempotent-replayed") == Some("true")
    }

    /// The answer to a raw request. A body that is there must be JSON.
    pub(crate) fn raw(&self) -> Result<RawResponse, Error> {
        let json = match self.body.as_deref() {
            Some([]) => Value::Null,
            Some(body) => serde_json::from_slice(body).map_err(|_| self.unusable())?,
            None => return Err(self.unusable()),
        };
        let text = |value: &HeaderValue| String::from_utf8_lossy(value.as_bytes()).into_owned();
        let headers = self.headers.iter().map(|(name, value)| (name.to_string(), text(value))).collect();
        Ok(RawResponse { status: self.status.into(), headers, json })
    }

    /// The error for an ask that does not show the details that were sent.
    pub(crate) fn details_not_shown(&self, ask: Ask) -> Error {
        Error::Details(DetailsError {
            status: self.status.into(),
            code: "details_not_shown".to_owned(),
            request_id: self.request_id(),
            ask: Box::new(ask),
        })
    }

    /// The error for a 2xx that is not what the call returns.
    pub(crate) fn unusable(&self) -> Error {
        self.error(None)
    }

    /// The `Retry-After` header when it is a whole number.
    pub(crate) fn retry_after_s(&self) -> Option<i64> {
        self.header("retry-after").and_then(whole_number)
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name)?.to_str().ok()
    }

    fn request_id(&self) -> Option<String> {
        self.header("x-request-id").filter(|id| !id.is_empty()).map(str::to_owned)
    }

    fn error(&self, problem: Option<Box<Problem>>) -> Error {
        let in_problem = problem.as_deref();
        Error::Api(ApiError {
            status: self.status.into(),
            code: in_problem.map_or_else(|| format!("http_{}", self.status), |p| p.code.clone()),
            request_id: self
                .request_id()
                .or_else(|| in_problem.map(|p| p.request_id.clone()).filter(|request_id| !request_id.is_empty())),
            retry_after_s: self
                .retry_after_s()
                .or_else(|| in_problem.and_then(|p| p.retry_after_s).filter(|&seconds| seconds >= 0)),
            problem,
        })
    }
}

impl Core {
    /// Sends one request and reads its answer, all within the time limit.
    pub(crate) async fn exchange(&self, call: &Call) -> Result<Answer, Failure> {
        let request = self.request(call)?;
        let limit = call.timeout.unwrap_or(self.timeout);
        let answer = match tokio::time::timeout(limit, self.round_trip(request)).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(reason)) => return Err(self.no_answer(reason).into()),
            Err(_) => return Err(self.no_answer(TIMEOUT).into()),
        };
        match (answer.status, &answer.body) {
            (300..=399, _) => Err(self.no_answer(REDIRECT).into()),
            (_, None) => Err(Failure { error: answer.unusable(), is_final: true }),
            (200..=299, _) => Ok(answer),
            (_, Some(body)) => Err(answer.error(problem_in(body)).into()),
        }
    }

    pub(crate) fn request(&self, call: &Call) -> Result<reqwest::Request, Error> {
        let url = Url::parse(&format!("{}{}", self.base_url, call.path))
            .map_err(|_| Error::config("the path of the request is not valid"))?;
        let mut request = reqwest::Request::new(call.method.clone(), url);
        let headers = request.headers_mut();
        headers.insert(AUTHORIZATION, self.authorization.clone());
        headers.insert(USER_AGENT, self.user_agent.clone());
        if let Some(key) = &call.idempotency_key {
            headers.insert("idempotency-key", key.clone());
        }
        if let Some(body) = &call.body {
            headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
            *request.body_mut() = Some(body.clone().into());
        }
        Ok(request)
    }

    /// Gives the reason when no whole answer came.
    async fn round_trip(&self, request: reqwest::Request) -> Result<Answer, String> {
        match &self.network {
            Network::Real(client) => answer_from(client, request).await.map_err(|error| reason_of(&error)),
            #[cfg(feature = "testing")]
            Network::Fake(script) => script.reply(&request).map(|(status, body)| Answer {
                status,
                headers: HeaderMap::new(),
                body: Some(body),
            }),
        }
    }

    fn no_answer(&self, reason: impl Into<String>) -> Error {
        Error::Network(NetworkError { url: self.origin.clone(), reason: reason.into() })
    }
}

async fn answer_from(client: &reqwest::Client, request: reqwest::Request) -> Result<Answer, reqwest::Error> {
    let mut response = client.execute(request).await?;
    let status = response.status();
    if status.is_redirection() {
        return Ok(Answer { status: status.as_u16(), headers: HeaderMap::new(), body: None }); // whatever its body does
    }
    let headers = std::mem::take(response.headers_mut());
    let body = body_of(&mut response, is_packed(&headers)).await?;
    Ok(Answer { status: status.as_u16(), headers, body })
}

/// Reads the body, or gives `None` as soon as it is known to be too large or packed.
async fn body_of(response: &mut reqwest::Response, is_packed: bool) -> Result<Option<Vec<u8>>, reqwest::Error> {
    let mut body = Vec::new();
    while let Some(part) = response.chunk().await? {
        if is_packed && !part.is_empty() || body.len() + part.len() > LARGEST_BODY {
            return Ok(None);
        }
        body.extend_from_slice(&part);
    }
    Ok(Some(body))
}

fn is_packed(headers: &HeaderMap) -> bool {
    let is_plain =
        |encoding: &HeaderValue| encoding.is_empty() || encoding.as_bytes().eq_ignore_ascii_case(b"identity");
    !headers.get_all(CONTENT_ENCODING).iter().all(is_plain)
}

/// Puts a failed exchange in a few words: the innermost error, which names what went wrong on the connection. The outer
/// ones quote the URL of the request.
fn reason_of(error: &reqwest::Error) -> String {
    let mut innermost = None;
    let mut next = error.source();
    while let Some(cause) = next {
        if cause.downcast_ref::<io::Error>().is_some_and(|e| e.kind() == io::ErrorKind::TimedOut) {
            return TIMEOUT.to_owned();
        }
        innermost = Some(cause);
        next = cause.source();
    }
    innermost.map_or_else(|| "connection failed".to_owned(), ToString::to_string)
}

/// The problem in the body of an answer: an object with a title and a code that is not empty. A field of another type is
/// passed over.
fn problem_in(body: &[u8]) -> Option<Box<Problem>> {
    let value: Value = serde_json::from_slice(body).ok()?;
    if value.get("code")?.as_str()?.is_empty() || !value.get("title")?.is_string() {
        return None;
    }
    let ask = value.get("ask").cloned().and_then(read::ask_inside);
    read::passing_over(value).map(|problem| Box::new(Problem { ask, ..problem }))
}

/// Reads digits and nothing else. A number too large is still a number.
fn whole_number(text: &str) -> Option<i64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(text.parse().unwrap_or(i64::MAX))
}

/// Puts an ID or a run key into a path as one segment.
pub(crate) fn in_path(before: &str, name: &str, id: &str, after: &str) -> Result<String, Error> {
    if id.is_empty() {
        return Err(Error::config(format!("{name}: it is empty")));
    }
    if matches!(id, "." | "..") {
        return Err(Error::config(format!("{name}: \".\" and \"..\" are steps in a path")));
    }
    let mut path = before.to_owned();
    push_encoded(&mut path, id);
    path.push_str(after);
    Ok(path)
}

/// The method of a raw request, in capital letters.
pub(crate) fn raw_method(method: &str) -> Result<Method, Error> {
    Some(method)
        .filter(|method| !method.is_empty() && method.bytes().all(|b| b.is_ascii_uppercase()))
        .and_then(|method| Method::from_bytes(method.as_bytes()).ok())
        .ok_or_else(|| Error::config("method: it must be capital letters, such as GET"))
}

/// The path of a raw request. It stands right behind the API address, so it must not be able to lead to another one.
pub(crate) fn raw_path(path: &str) -> Result<&str, Error> {
    let problem = if !path.starts_with("/v1/") {
        "it must start with /v1/"
    } else if !path.bytes().all(|b| b.is_ascii_graphic() && !b"?#\\".contains(&b)) {
        "it must be visible ASCII without ?, # and \\; percent-encode an ID in it, and give the query in the request"
    } else if path.split('/').any(|part| matches!(part.to_ascii_lowercase().replace("%2e", ".").as_str(), "." | "..")) {
        "\".\" and \"..\" are steps in a path"
    } else {
        return Ok(path);
    };
    Err(Error::config(format!("path: {problem}")))
}

fn push_encoded(path: &mut String, text: &str) {
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            path.push(byte.into());
        } else {
            let _ = write!(path, "%{byte:02X}"); // writing to a string never fails
        }
    }
}

/// A UUID of version 4 from the secure random source of the platform.
pub(crate) fn random_uuid() -> Option<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).ok()?;
    let number = u128::from_be_bytes(bytes) & !(0xF << 76) | (4 << 76); // the version
    let number = number & !(0b11 << 62) | (0b10 << 62); // the variant
    let hex = format!("{number:032x}");
    Some(format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{in_path, problem_in, random_uuid, raw_method, raw_path, whole_number};

    #[test]
    fn a_whole_number_is_digits_only() {
        for (text, number) in [("0", 0), ("007", 7), ("99999999999999999999999", i64::MAX)] {
            assert_eq!(whole_number(text), Some(number));
        }
        for text in ["", "-1", "+1", "1.5", "1a2", " 1", "Thu, 03 Dec 2026 04:30:00 GMT"] {
            assert_eq!(whole_number(text), None, "{text}");
        }
    }

    #[test]
    fn an_id_is_one_segment() {
        let path = in_path("/v1/runs/", "run", "a/b:c?d#e %2e\u{e9}~", "/end").unwrap();
        assert_eq!(path, "/v1/runs/a%2Fb%3Ac%3Fd%23e%20%252e%C3%A9~/end");
        for id in ["", ".", ".."] {
            assert!(in_path("/v1/runs/", "run", id, "").is_err(), "{id}");
        }
        assert_eq!(in_path("/", "run", "...", "").unwrap(), "/...");
    }

    #[test]
    fn a_raw_path_cannot_leave_the_api() {
        for path in ["/v1/key", "/v1/", "/v1/runs/a%2Fb%3Ac/..x/...", "/v1/a//b", "/v1/a%2ex", "/v1/%252e%252e/a"] {
            assert_eq!(raw_path(path).unwrap(), path);
        }
        for path in [
            "",
            "/",
            "/v1",
            "/v2/key",
            "/V1/key",
            "v1/key",
            "//v1/key",
            "@example.com/v1/",
            ".example.com/v1/",
            ":80/v1/",
            "/v1/..",
            "/v1/../key",
            "/v1/./key",
            "/v1/a/%2e",
            "/v1/%2E%2e/key",
            "/v1/.%2E/key",
            "/v1/a?b",
            "/v1/a#b",
            "/v1/..\\key",
            "/v1/a b",
            "/v1/a\tb",
            "/v1/a\r\nx: y",
            "/v1/\u{e9}",
            "/v1/\u{0}",
            " /v1/key",
        ] {
            assert!(raw_path(path).is_err(), "{path}");
        }
    }

    #[test]
    fn a_raw_method_is_capital_letters() {
        assert_eq!(raw_method("PATCH").unwrap(), "PATCH");
        for method in ["", "get", "Get", "GET ", "GET /", "M-SEARCH", "GET1", "G\nET", "\u{c9}"] {
            assert!(raw_method(method).is_err(), "{method}");
        }
    }

    #[test]
    fn a_made_key_is_a_uuid_of_version_4() {
        let keys: Vec<String> = (0..200).map(|_| random_uuid().unwrap()).collect();
        for key in &keys {
            let parts: Vec<usize> = key.split('-').map(str::len).collect();
            assert_eq!(parts, [8, 4, 4, 4, 12], "{key}");
            assert!(key.as_bytes()[14] == b'4' && b"89ab".contains(&key.as_bytes()[19]), "{key}");
        }
        assert!(keys.iter().all(|key| keys.iter().filter(|other| *other == key).count() == 1));
    }

    #[test]
    fn a_problem_has_a_code_and_a_title() {
        for body in [
            json!({"message": "Too Many Requests"}),
            json!({"code": "x"}),
            json!({"code": 1, "title": "X"}),
            json!({"code": "x", "title": null}),
            json!({"code": "", "title": "X"}),
            json!(["code", "title"]),
            json!("code"),
        ] {
            assert_eq!(problem_in(body.to_string().as_bytes()), None, "{body}");
        }
        assert!(problem_in(b"<html>").is_none() && problem_in(b"").is_none());
        assert_eq!(problem_in(br#"{"code":"x","title":"X","status":"no"}"#).unwrap().code, "x");
    }
}
