// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! A fake for the tests of your own code: no network, no API key, no real wait.
//!
//! Switch on the feature `testing` in `[dev-dependencies]`. Make a [`FakeBeepy`], say what the person answers, give its
//! [`client`](FakeBeepy::client) to your code, and look at what was sent. The client is the normal one of the SDK, so its
//! checks, its errors, its retries and its waits are the real ones; only the network and the clock behind it are not.
//!
//! A wrong or missing line in the test is a panic whose text names the fix. It is never an [`Error`], and every later use
//! of the fake panics with it again. So does the end of the fake, unless the test fails already. Code that catches
//! everything cannot hide it.
//!
//! A line that no ask took is not reported. Look at [`sent_asks`](FakeBeepy::sent_asks) too, so that code which sends no
//! ask fails the test.
//!
//! The fake does not know the limits, the permissions and the checks of the API. To try these, use a test key. Only an ask
//! without a title or without questions is an error here too, an [`Error::Api`] with another code than the real one.

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::future::poll_fn;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::Poll;
use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::http::random_uuid;
use crate::time::{WallClock, date_time};
use crate::{Ask, AskQuestion, Beepy, Error, Webhook, WebhookHeaders, read};

/// Nobody can reach it: no address ever ends in `.invalid`.
const ADDRESS: &str = "https://beepy.invalid";
const API_KEY: &str = "bpy_test_fake";
/// When everything happens.
const TIME: &str = "2026-01-01T00:00:00Z";
/// How long a pending ask asks to wait.
const RETRY_AFTER_S: u32 = 30;
/// How many wait calls for one ask take no time.
const SHORT_WAITS: u32 = 10;

type Object = Map<String, Value>;

/// A Beepy for one test: a client whose network and clock are not real.
///
/// The lines of its script are read from top to bottom. Each of [`approve`](Self::approve), [`deny`](Self::deny),
/// [`answer`](Self::answer), [`expire`](Self::expire) and [`no_answer`](Self::no_answer) belongs to one ask: an ask takes
/// the next one when it is sent, or, when there was none, when it is first read. [`fail`](Self::fail) and
/// [`no_network`](Self::no_network) begin when every line above them is taken, and last until the end of the test.
///
/// Posts and runs need no line. It may be used from several threads.
pub struct FakeBeepy {
    client: Beepy,
    script: Arc<Script>,
    _end: End,
}

impl FakeBeepy {
    /// Makes a fake with an empty script. It reads nothing from the environment.
    #[must_use]
    #[allow(clippy::new_without_default)] // `new` is the one way to make it
    pub fn new() -> Self {
        let script = Arc::new(Script { state: Mutex::default() });
        let Ok(client) = Beepy::builder(API_KEY).base_url(ADDRESS).build_fake(Arc::clone(&script)) else {
            unreachable!("the key and the address are good");
        };
        Self { client, _end: End(Arc::clone(&script)), script }
    }

    /// The client to give to your code.
    ///
    /// # Panics
    /// When there was a mistake in the test before.
    #[must_use]
    #[track_caller]
    pub fn client(&self) -> Beepy {
        self.script.with(|_| Ok(self.client.clone()))
    }

    /// The person answers the next ask with the option `approve` of the question `confirm`.
    ///
    /// # Panics
    /// When the line stands after [`fail`](Self::fail) or [`no_network`](Self::no_network).
    #[track_caller]
    pub fn approve(&self) {
        self.script.with(|state| state.add_line("approve()", Line::confirm("approve()", "approve")));
    }

    /// The person answers the next ask with the option `deny` of the question `confirm`.
    ///
    /// # Panics
    /// When the line stands after [`fail`](Self::fail) or [`no_network`](Self::no_network).
    #[track_caller]
    pub fn deny(&self) {
        self.script.with(|state| state.add_line("deny()", Line::confirm("deny()", "deny")));
    }

    /// The person answers the next ask like this: for the key of each question the key of an option, or any text where the
    /// question allows one.
    ///
    /// # Panics
    /// When the line stands after [`fail`](Self::fail) or [`no_network`](Self::no_network), or names a question twice.
    #[track_caller]
    pub fn answer(&self, answers: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>) {
        let mut given = BTreeMap::new();
        let mut twice = None;
        for (question, answer) in answers {
            let question = question.into();
            if given.insert(question.clone(), answer.into()).is_some() {
                twice = Some(question);
            }
        }
        self.script.with(|state| {
            if let Some(question) = twice {
                return Err(format!(
                    "answer(...) names the question \"{question}\" twice. Give each question one answer."
                ));
            }
            state.add_line("answer(...)", Line::Answered { by: "answer(...)", answers: given })
        });
    }

    /// Nobody answers the next ask, and it expires.
    ///
    /// # Panics
    /// When the line stands after [`fail`](Self::fail) or [`no_network`](Self::no_network).
    #[track_caller]
    pub fn expire(&self) {
        self.script.with(|state| state.add_line("expire()", Line::Expired));
    }

    /// Nobody has answered the next ask when the wait ends. The ask is still open.
    ///
    /// # Panics
    /// When the line stands after [`fail`](Self::fail) or [`no_network`](Self::no_network).
    #[track_caller]
    pub fn no_answer(&self) {
        self.script.with(|state| state.add_line("no_answer()", Line::NoAnswer));
    }

    /// From here on the API answers everything with this error. Only an ask that has its own line can still be read.
    ///
    /// # Panics
    /// When the status is not from 400 to 599, when the code is empty, or when the line stands after another
    /// `fail` or [`no_network`](Self::no_network).
    #[track_caller]
    pub fn fail(&self, status: i64, code: impl Into<String>) {
        let code = code.into();
        self.script.with(|state| {
            let status = u16::try_from(status)
                .ok()
                .filter(|status| (400..=599).contains(status))
                .ok_or_else(|| format!("fail({status}, ...) is no error of the API. Use a status from 400 to 599."))?;
            if code.is_empty() {
                return Err(format!("fail({status}, \"\") has no code. Name one, such as \"limit_exceeded\"."));
            }
            state.check_room_for("fail(...)")?;
            state.failure = Some(Failure::Problem { status, code });
            Ok(())
        });
    }

    /// From here on there is no network. Only an ask that has its own line can still be read.
    ///
    /// # Panics
    /// When the line stands after [`fail`](Self::fail) or another `no_network`.
    #[track_caller]
    pub fn no_network(&self) {
        self.script.with(|state| {
            state.check_room_for("no_network()")?;
            state.failure = Some(Failure::NoNetwork);
            Ok(())
        });
    }

    /// Everything your code sent, in order. A call is listed once, however often it was tried, and also when it failed.
    /// Reading is not sending: no `GET` is here.
    ///
    /// # Panics
    /// When there was a mistake in the test before.
    #[must_use]
    #[track_caller]
    pub fn sent(&self) -> Vec<SentRequest> {
        self.script.with(|state| Ok(state.sent.clone()))
    }

    /// The body of each post your code sent, with the names of the API.
    ///
    /// # Panics
    /// When there was a mistake in the test before.
    #[must_use]
    #[track_caller]
    pub fn sent_posts(&self) -> Vec<Value> {
        self.script.with(|state| Ok(state.sent_to("/v1/posts")))
    }

    /// The body of each ask your code sent, with the names of the API.
    ///
    /// # Panics
    /// When there was a mistake in the test before.
    #[must_use]
    #[track_caller]
    pub fn sent_asks(&self) -> Vec<Value> {
        self.script.with(|state| Ok(state.sent_to("/v1/asks")))
    }
}

impl fmt::Debug for FakeBeepy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeBeepy").finish_non_exhaustive()
    }
}

/// The end of a fake: it panics when there was a mistake in the test, unless the test fails already.
struct End(Arc<Script>);

impl Drop for End {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.0.with(|_| Ok(()));
        }
    }
}

/// Something your code sent.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct SentRequest {
    /// The HTTP method, such as `POST`.
    pub method: String,
    /// The path as it was sent, percent-encoded.
    pub path: String,
    /// The body, or null when there was none.
    pub json: Value,
    /// The idempotency key: your own, or the one the SDK made.
    pub idempotency_key: Option<String>,
}

/// A webhook event with a real signature, from [`signed_event`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SignedEvent {
    /// The raw body of the request.
    pub payload: Vec<u8>,
    /// The three headers of the request.
    pub headers: WebhookHeaders,
}

/// Makes a webhook event as Beepy would send it now, to test your own endpoint with: the signing secret of the endpoint,
/// the type of the event, such as `ask.answered`, and its data, a JSON object.
///
/// Send the same event twice to test that your endpoint skips an `id` it has already handled.
///
/// # Errors
/// [`Error::Webhook`] with the reason `bad_secret` when the secret is empty or not base64, [`Error::Config`] when the data
/// is no JSON object.
pub fn signed_event(secret: &str, type_: &str, data: impl Into<Value>) -> Result<SignedEvent, Error> {
    let webhook = Webhook::new(secret)?;
    let Value::Object(data) = data.into() else {
        return Err(Error::config("data: it must be a JSON object"));
    };
    let id = random_uuid().ok_or_else(|| Error::config("this platform gives no random numbers for an ID"))?;
    let id = format!("msg_{id}");
    let now = WallClock::Real.now().as_secs();
    let payload = json!({"type": type_, "timestamp": date_time(now), "data": data}).to_string().into_bytes();
    let timestamp = now.to_string();
    let signature = webhook.signature(&id, &timestamp, &payload);
    Ok(SignedEvent { payload, headers: WebhookHeaders { id, timestamp, signature } })
}

/// The network and the clock behind the client of a fake.
pub(crate) struct Script {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The lines no ask has taken yet.
    lines: VecDeque<Line>,
    failure: Option<Failure>,
    asks: Vec<FakeAsk>,
    posts: Vec<Object>,
    runs: Vec<Object>,
    sent: Vec<SentRequest>,
    /// How many IDs were given out.
    ids: u64,
    /// The same for the posts that show an ask or a run.
    post_ids: u64,
    /// How many wait calls each ask got.
    waits: BTreeMap<String, u32>,
    /// The time since the fake was made. The sleeps of the SDK move it, and long waits.
    clock: Duration,
    /// The first one, which every later use tells again.
    mistake: Option<String>,
}

/// How the person treats one ask.
enum Line {
    Answered { by: &'static str, answers: BTreeMap<String, String> },
    Expired,
    NoAnswer,
}

enum Failure {
    Problem { status: u16, code: String },
    NoNetwork,
}

struct FakeAsk {
    fields: Object,
    line: Option<Line>,
    is_cancelled: bool,
}

/// A status and the object in the body, if there is one.
type Reply = (u16, Option<Object>);

impl Script {
    /// Works on the state. An error of the work is a mistake in the test: this and every later use panics with its text.
    #[track_caller]
    fn with<T>(&self, work: impl FnOnce(&mut State) -> Result<T, String>) -> T {
        let mut state = self.state();
        let result = state.mistake.clone().map_or_else(|| work(&mut state), Err);
        if let Err(mistake) = &result {
            state.mistake = Some(mistake.clone());
        }
        drop(state);
        result.unwrap_or_else(|mistake| panic!("{mistake}"))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Hears of a call before its first try.
    pub(crate) fn note(&self, request: &reqwest::Request) {
        let sent = SentRequest {
            method: request.method().to_string(),
            path: request.url().path().to_owned(),
            json: json_of(request),
            idempotency_key: request
                .headers()
                .get("idempotency-key")
                .map(|key| String::from_utf8_lossy(key.as_bytes()).into_owned()),
        };
        self.with(|state| {
            if sent.method != "GET" {
                state.sent.push(sent);
            }
            Ok(())
        });
    }

    /// Answers one try with a status and a body, or with the reason why there is no network.
    pub(crate) fn reply(&self, request: &reqwest::Request) -> Result<(u16, Vec<u8>), String> {
        let (method, path) = (request.method().as_str(), request.url().path());
        self.with(|state| {
            let segments: Vec<String> = path.split('/').skip(2).map(decoded).collect(); // behind /v1/
            let segments: Vec<&str> = segments.iter().map(String::as_str).collect();
            if let ("GET", ["asks", id, "wait"]) = (method, segments.as_slice()) {
                state.hold(id);
            }
            let (status, body) = match state.failure_for(method, &segments) {
                Some(Failure::NoNetwork) => return Ok(Err("the test says that there is no network".to_owned())),
                Some(Failure::Problem { status, code }) => {
                    let problem = json!({"status": status, "code": code, "title": "The test asked for this error"});
                    return Ok(Ok((*status, problem.to_string().into_bytes())));
                }
                None => state.reply(method, &segments, json_of(request), path)?,
            };
            Ok(Ok((status, body.map_or_else(Vec::new, |body| Value::Object(body).to_string().into_bytes()))))
        })
    }

    pub(crate) fn now(&self) -> Duration {
        self.state().clock
    }

    /// Moves the clock and comes back at once, but lets other tasks run first, as every sleep does.
    pub(crate) async fn sleep(&self, wait: Duration) {
        {
            let mut state = self.state();
            state.clock = state.clock.saturating_add(wait);
        }
        let mut is_back = false;
        poll_fn(|context| {
            if is_back {
                return Poll::Ready(());
            }
            is_back = true;
            context.waker().wake_by_ref();
            Poll::Pending
        })
        .await;
    }
}

impl State {
    /// A failure lasts until the end, so no line can follow it.
    fn check_room_for(&self, name: &str) -> Result<(), String> {
        let failure = match self.failure {
            None => return Ok(()),
            Some(Failure::Problem { .. }) => "fail(...)",
            Some(Failure::NoNetwork) => "no_network()",
        };
        Err(format!(
            "{name} stands after {failure}, which lasts until the end of the test. Put it before, or use another fake."
        ))
    }

    fn add_line(&mut self, name: &str, line: Line) -> Result<(), String> {
        self.check_room_for(name)?;
        self.lines.push_back(line);
        Ok(())
    }

    fn sent_to(&self, path: &str) -> Vec<Value> {
        let sent = self.sent.iter().filter(|request| request.method == "POST" && request.path == path);
        sent.map(|request| request.json.clone()).collect()
    }

    /// The API holds a wait call open, so time passes in it. Here the first ones for an ask take none. Then each takes
    /// twice as long as the one before, so that a wait of any length ends after a few of them.
    fn hold(&mut self, ask_id: &str) {
        let waits = self.waits.entry(ask_id.to_owned()).or_default();
        *waits = waits.saturating_add(1);
        if let Some(more @ 1..) = waits.checked_sub(SHORT_WAITS) {
            let seconds = 2_u64.saturating_pow(more).saturating_mul(RETRY_AFTER_S.into());
            self.clock = self.clock.saturating_add(Duration::from_secs(seconds));
        }
    }

    /// The failure that answers this request, if one does.
    fn failure_for(&self, method: &str, segments: &[&str]) -> Option<&Failure> {
        let is_read_of_own_ask = match (method, segments) {
            ("GET", ["asks", id] | ["asks", id, "wait"]) => self.ask(id).is_some_and(|at| self.asks[at].line.is_some()),
            _ => false,
        };
        self.failure.as_ref().filter(|_| self.lines.is_empty() && !is_read_of_own_ask)
    }

    fn reply(&mut self, method: &str, segments: &[&str], json: Value, path: &str) -> Result<Reply, String> {
        let known = match (method, segments) {
            ("POST", ["posts"]) => {
                let post = self.new_object(json, json!({"status": "open", "created_at": TIME, "updated_at": TIME}));
                self.posts.push(post.clone());
                Some((201, Some(post)))
            }
            ("GET", ["posts", id]) => find(&mut self.posts, id).map(|post| (200, Some(post.clone()))),
            ("POST", ["posts", id, "resolve"]) => {
                let change = json!({"status": "resolved", "resolved_at": TIME});
                Some((200, Some(changed(find(&mut self.posts, id), id, change))))
            }
            ("DELETE", ["posts", _]) => Some((204, None)),
            ("POST", ["asks"]) => {
                let more = json!({"post_id": self.new_post_id(), "status": "pending", "created_at": TIME});
                let fields = self.new_object(json, more);
                self.asks.push(FakeAsk { fields: fields.clone(), line: self.lines.pop_front(), is_cancelled: false });
                Some((201, Some(fields)))
            }
            ("GET", ["asks", id] | ["asks", id, "wait"]) => match self.ask(id) {
                Some(at) => Some((200, Some(self.read_ask(at)?))),
                None => None,
            },
            ("DELETE", ["asks", id]) => Some((200, Some(self.cancel_ask(id)))),
            ("POST", ["runs"]) => {
                let more = json!({"post_id": self.new_post_id(), "status": "running", "started_at": TIME});
                let run = self.new_object(json, more);
                self.runs.push(run.clone());
                Some((201, Some(run)))
            }
            ("GET", ["runs", run]) => find(&mut self.runs, run).map(|run| (200, Some(run.clone()))),
            ("PATCH", ["runs", _]) => Some((202, None)),
            ("POST", ["runs", run, "end"]) => {
                let result = json.get("result").and_then(Value::as_str).unwrap_or("succeeded");
                let mut change = json!({"status": result, "ended_at": TIME});
                if find(&mut self.runs, run).is_none() {
                    change["post_id"] = self.new_post_id().into();
                }
                Some((200, Some(changed(find(&mut self.runs, run), run, change))))
            }
            _ => None,
        };
        known.ok_or_else(|| {
            format!(
                "The fake has no answer to {method} {path}. It knows only the posts, asks and runs that this test made. \
                 For everything else use a normal client with base_url at a server of your own."
            )
        })
    }

    /// What was sent, with a new ID and what the API adds.
    fn new_object(&mut self, sent: Value, more: Value) -> Object {
        self.ids += 1;
        let mut fields = object(sent);
        fields.insert("id".to_owned(), format!("00000000-0000-7000-8000-{:012}", self.ids).into());
        fields.extend(object(more));
        fields
    }

    /// The ID of the post that shows an ask or a run.
    fn new_post_id(&mut self) -> String {
        self.post_ids += 1;
        format!("00000000-0000-7000-9000-{:012}", self.post_ids)
    }

    fn ask(&self, id: &str) -> Option<usize> {
        self.asks.iter().position(|ask| ask.fields["id"] == id)
    }

    /// Cancels an ask, whatever its line says. One the test did not make may be from the data of the user.
    fn cancel_ask(&mut self, id: &str) -> Object {
        let at = self.ask(id).unwrap_or_else(|| {
            let fields = object(json!({"id": id, "post_id": self.new_post_id()}));
            self.asks.push(FakeAsk { fields, line: None, is_cancelled: true });
            self.asks.len() - 1
        });
        self.asks[at].is_cancelled = true;
        self.asks[at].cancelled()
    }

    fn read_ask(&mut self, at: usize) -> Result<Object, String> {
        let ask = &mut self.asks[at];
        if ask.is_cancelled {
            return Ok(ask.cancelled());
        }
        if ask.line.is_none() {
            ask.line = self.lines.pop_front();
        }
        let change = match &ask.line {
            None => {
                return Err(format!(
                    "Nobody was told how to answer the ask \"{}\". Call approve(), deny(), answer(...), expire() or \
                     no_answer() on the fake before your code sends the ask.",
                    ask.title()
                ));
            }
            Some(Line::Expired) => json!({"status": "expired"}),
            Some(Line::NoAnswer) => json!({"status": "pending", "retry_after_s": RETRY_AFTER_S}),
            Some(Line::Answered { by, answers }) => json!({
                "status": "answered",
                "answer": {
                    "answers": ask.fitting(by, answers)?,
                    "answered_by": {"first_name": "Test", "last_name": "Person"},
                    "answered_at": TIME,
                    "answered_as": "recipient",
                    "source": "app",
                },
            }),
        };
        Ok(with(&ask.fields, change))
    }
}

impl Line {
    fn confirm(by: &'static str, option: &str) -> Self {
        Self::Answered { by, answers: BTreeMap::from([("confirm".to_owned(), option.to_owned())]) }
    }
}

impl FakeAsk {
    fn title(&self) -> &str {
        self.fields.get("title").and_then(Value::as_str).unwrap_or_default()
    }

    fn cancelled(&self) -> Object {
        with(&self.fields, json!({"status": "cancelled", "cancelled_at": TIME}))
    }

    /// The answers as the API writes them, when they fit the questions of this ask.
    fn fitting(&self, by: &str, answers: &BTreeMap<String, String>) -> Result<Object, String> {
        let questions = read::passing_over(self.fields.clone().into()).map_or_else(Vec::new, |ask: Ask| ask.questions);
        let keys = listed(questions.iter().map(|question| &question.key));
        let title = self.title();
        let wrong_questions = |what: String| {
            format!(
                "{by} {what}, but the ask \"{title}\" has: {keys}. Use answer(...) with each of these and no other."
            )
        };
        if let Some(other) = answers.keys().find(|key| questions.iter().all(|question| question.key != **key)) {
            return Err(wrong_questions(format!("names the question \"{other}\"")));
        }
        let mut fitting = Object::new();
        for AskQuestion { key, options, allow_text, .. } in questions {
            let Some(answer) = answers.get(&key) else {
                return Err(wrong_questions(format!("leaves out the question \"{key}\"")));
            };
            let options = options.unwrap_or_default();
            let value = if options.iter().any(|option| option.key == *answer) {
                json!({"options": [answer]})
            } else if allow_text == Some(true) {
                json!({"text": answer})
            } else {
                return Err(format!(
                    "{by} picks \"{answer}\", but the question \"{key}\" of the ask \"{title}\" has: {}. Use answer(...) \
                     with one of these.",
                    listed(options.iter().map(|option| &option.key))
                ));
            };
            fitting.insert(key, value);
        }
        Ok(fitting)
    }
}

/// The newest object with this ID, or the newest run with this run key.
fn find<'a>(objects: &'a mut [Object], id: &str) -> Option<&'a mut Object> {
    let has = |name: &str| objects.iter().rposition(|object| object.get(name).is_some_and(|value| value == id));
    let at = has("id").or_else(|| has("run_key"))?;
    objects.get_mut(at)
}

/// Changes an object for all later reads. One the test did not make has only its ID and the change.
fn changed(known: Option<&mut Object>, id: &str, change: Value) -> Object {
    match known {
        Some(object) => {
            *object = with(object, change);
            object.clone()
        }
        None => with(&object(json!({"id": id})), change),
    }
}

fn with(fields: &Object, more: Value) -> Object {
    let mut fields = fields.clone();
    fields.extend(object(more));
    fields
}

fn object(value: Value) -> Object {
    match value {
        Value::Object(fields) => fields,
        _ => Object::new(),
    }
}

fn listed<'a>(keys: impl Iterator<Item = &'a String>) -> String {
    keys.map(String::as_str).collect::<Vec<_>>().join(", ")
}

fn json_of(request: &reqwest::Request) -> Value {
    let body = request.body().and_then(reqwest::Body::as_bytes);
    body.and_then(|body| serde_json::from_slice(body).ok()).unwrap_or_default()
}

/// Undoes the percent-encoding of one segment of a path.
fn decoded(segment: &str) -> String {
    let mut parts = segment.split('%');
    let mut bytes = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        if let Some(byte) = part.get(..2).and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            bytes.push(byte);
            bytes.extend_from_slice(&part.as_bytes()[2..]);
        } else {
            bytes.push(b'%');
            bytes.extend_from_slice(part.as_bytes());
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{FakeBeepy, decoded};
    use crate::PostCreate;

    /// The pauses between the tries are the one trace of them: 1 s and 2 s, each up to a quarter longer.
    #[tokio::test]
    async fn an_error_is_tried_again_as_the_real_client_does() {
        for (status, code, least_s, below_s) in [
            (503, "service_unavailable", 3.0, 3.75),
            (429, "rate_limited", 3.0, 3.75),
            (429, "limit_exceeded", 0.0, 0.001),
            (503, "feature_paused", 0.0, 0.001),
        ] {
            let fake = FakeBeepy::new();
            fake.fail(status, code);
            fake.client().posts().create(PostCreate::new("Done")).await.unwrap_err();
            let slept = fake.script.now();
            let range = Duration::from_secs_f64(least_s)..Duration::from_secs_f64(below_s);
            assert!(range.contains(&slept), "{status} {code}: {slept:?}");
        }
    }

    /// No short wait can see it: ten calls that take no time, then 60 s, 120 s and so on, for each ask by itself.
    #[tokio::test]
    async fn only_many_wait_calls_for_one_ask_take_time() {
        let fake = FakeBeepy::new();
        fake.fail(503, "service_unavailable");
        let beepy = fake.client();
        for (ask_id, seconds_before) in [("a", 0), ("b", 420)] {
            for (call, seconds) in (1..=13).zip([0; 10].into_iter().chain([60, 180, 420])) {
                beepy.asks().wait(ask_id).await.unwrap_err();
                assert_eq!(fake.script.now(), Duration::from_secs(seconds_before + seconds), "{ask_id} {call}");
            }
        }
    }

    #[test]
    fn a_segment_is_decoded_once() {
        for (segment, text) in [
            ("a%2Fb%3Ac", "a/b:c"),
            ("%C3%A9~", "\u{e9}~"),
            ("%2525", "%25"),
            ("a%", "a%"),
            ("%zz%4", "%zz%4"),
            ("", ""),
        ] {
            assert_eq!(decoded(segment), text, "{segment}");
        }
    }
}
