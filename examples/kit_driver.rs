// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! Lets the shared test kit of the Beepy SDKs call this one: a JSON object per line comes in, and one goes out. It
//! judges nothing.

use std::io::{self, BufRead, Write};
use std::panic::{self, AssertUnwindSafe};
use std::pin::{Pin, pin};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::Poll;
use std::time::Duration;

use beepy::kit::{self, Time};
use beepy::testing::{FakeBeepy, SentRequest, signed_event};
use beepy::{
    AnswerValue, Ask, AskCreate, AskDetailsInput, AskListParams, AskOption, AskQuestion, AskStatus, Beepy, BodyType,
    Channel, ChannelListParams, ChannelType, Error, KeyInfo, Page, Post, PostCreate, PostLinkInput, PostListParams,
    PostStatus, PostWriteResult, Priority, RawRequest, RawResponse, Run, RunEnd, RunResult, RunStart, RunUpdate,
    TestOutcome, Tone, WaitEnd, WaitOptions, WaitResult, Webhook, WebhookEvent, WebhookHeaders,
};
use serde::Serialize;
use serde_json::{Map, Value, json};

type Object = Map<String, Value>;

/// What [`call`] knows.
const OPS: &[&str] = &[
    "key.get",
    "key.revoke",
    "posts.create",
    "posts.get",
    "posts.list",
    "posts.resolve",
    "posts.retract",
    "asks.create",
    "asks.get",
    "asks.list",
    "asks.cancel",
    "asks.wait",
    "asks.wait_for_answer",
    "asks.create_and_wait",
    "runs.start",
    "runs.get",
    "runs.update",
    "runs.heartbeat",
    "runs.end",
    "channels.list",
    "channels.get",
    "request",
    "approved",
    "approved_for",
    "webhook.verify",
    "testing.fake",
    "testing.signed_event",
];

/// One line for each op, so that this compiles only if the names exist.
async fn call(client: &Beepy, op: &str, args: &mut Args, now: Duration) -> Result<Written, Failure> {
    Ok(match op {
        "key.get" => client.key().get().await?.into(),
        "key.revoke" => client.key().revoke().await?.into(),
        "posts.create" => client.posts().create(post_create(args)?).await?.into(),
        "posts.get" => client.posts().get(&args.text("post_id")?).await?.into(),
        "posts.list" => client.posts().list(post_list(args)?).await?.into(),
        "posts.resolve" => client.posts().resolve(&args.text("post_id")?).await?.into(),
        "posts.retract" => client.posts().retract(&args.text("post_id")?).await?.into(),
        "asks.create" => client.asks().create(ask_create(args)?).await?.into(),
        "asks.get" => client.asks().get(&args.text("ask_id")?).await?.into(),
        "asks.list" => client.asks().list(ask_list(args)?).await?.into(),
        "asks.wait" => client.asks().wait(&args.text("ask_id")?).await?.into(),
        "asks.cancel" => client.asks().cancel(&args.text("ask_id")?).await?.into(),
        "asks.wait_for_answer" => {
            client.asks().wait_for_answer(&args.text("ask_id")?, wait_options(args)?).await?.into()
        }
        "asks.create_and_wait" => client.asks().create_and_wait(ask_create(args)?, wait_options(args)?).await?.into(),
        "runs.start" => client.runs().start(run_start(args)?).await?.into(),
        "runs.update" => client.runs().update(&args.text("run")?, run_update(args)?).await?.into(),
        "runs.end" => client.runs().end(&args.text("run")?, run_end(args)?).await?.into(),
        "runs.get" => client.runs().get(&args.text("run")?).await?.into(),
        "runs.heartbeat" => client.runs().heartbeat(&args.text("run")?).await?.into(),
        "channels.list" => client.channels().list(channel_list(args)?).await?.into(),
        "channels.get" => client.channels().get(&args.text("channel_id")?).await?.into(),
        "request" => client.request(&args.text("method")?, &args.text("path")?, raw_request(args)?).await?.into(),
        "approved" => approved(args)?.into(),
        "approved_for" => approved_for(args)?.into(),
        "webhook.verify" => webhook_verify(args, now)?.into(),
        "testing.fake" => Box::pin(play(args)).await?.into(),
        "testing.signed_event" => signed(args)?.into(),
        _ => return Err(fault(format!("there is no op {op}"))),
    })
}

/// Why a call gave no result: an error of the SDK, a mistake in a test with the fake, or a fault of the driver itself.
enum Failure {
    Sdk(Error),
    Mistake(String),
    Driver(String),
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Sdk(error)
    }
}

fn fault(message: impl Into<String>) -> Failure {
    Failure::Driver(message.into())
}

/// The arguments of a call, or the fields of an object in them. What nobody takes is a fault.
struct Args(Object);

impl Args {
    fn of(value: Value) -> Result<Self, Failure> {
        match value {
            Value::Object(fields) => Ok(Self(fields)),
            other => Err(fault(format!("not an object: {other}"))),
        }
    }

    fn take(&mut self, name: &str) -> Result<Value, Failure> {
        self.0.remove(name).ok_or_else(|| fault(format!("{name} is missing")))
    }

    fn text(&mut self, name: &str) -> Result<String, Failure> {
        text(self.take(name)?)
    }
}

fn text(value: Value) -> Result<String, Failure> {
    match value {
        Value::String(text) => Ok(text),
        other => Err(fault(format!("not a text: {other}"))),
    }
}

fn number(value: &Value) -> Result<i64, Failure> {
    value.as_i64().ok_or_else(|| fault(format!("not a whole number: {value}")))
}

fn yes_or_no(value: &Value) -> Result<bool, Failure> {
    value.as_bool().ok_or_else(|| fault(format!("not true or false: {value}")))
}

fn seconds(value: &Value) -> Result<Duration, Failure> {
    value
        .as_f64()
        .and_then(|s| Duration::try_from_secs_f64(s).ok())
        .ok_or_else(|| fault(format!("not a number of seconds: {value}")))
}

fn list<T>(value: Value, item: impl Fn(Value) -> Result<T, Failure>) -> Result<Vec<T>, Failure> {
    match value {
        Value::Array(items) => items.into_iter().map(item).collect(),
        other => Err(fault(format!("not a list: {other}"))),
    }
}

fn unknown<T>(name: &str) -> Result<T, Failure> {
    Err(fault(format!("the SDK has no argument {name}")))
}

fn post_create(args: &mut Args) -> Result<PostCreate, Failure> {
    let mut body = Args::of(args.take("body")?)?;
    let mut post = PostCreate::new(body.text("title")?);
    for (name, value) in body.0 {
        post = match name.as_str() {
            "channel_id" => post.channel_id(text(value)?),
            "text" => post.text(text(value)?),
            "priority" => post.priority(Priority::from(text(value)?.as_str())),
            "url" => post.url(text(value)?),
            "links" => post.links(list(value, post_link)?),
            "event" => post.event(text(value)?),
            "tags" => post.tags(list(value, text)?),
            "tone" => post.tone(Tone::from(text(value)?.as_str())),
            "collapse_key" => post.collapse_key(text(value)?),
            "expires_in" => post.expires_in(number(&value)?),
            "body" => post.body(value),
            "body_type" => post.body_type(BodyType::from(text(value)?.as_str())),
            "language" => post.language(text(value)?),
            _ => return unknown(&name),
        };
    }
    if let Some(key) = args.0.remove("idempotency_key") {
        post = post.idempotency_key(text(key)?);
    }
    Ok(post)
}

fn post_link(link: Value) -> Result<PostLinkInput, Failure> {
    let mut fields = Args::of(link)?;
    let mut link = PostLinkInput::new(fields.text("url")?);
    for (name, value) in fields.0 {
        link = match name.as_str() {
            "label" => link.label(text(value)?),
            "kind" => link.kind(text(value)?),
            "file_name" => link.file_name(text(value)?),
            _ => return unknown(&name),
        };
    }
    Ok(link)
}

fn post_list(args: &mut Args) -> Result<PostListParams, Failure> {
    let mut params = PostListParams::new();
    for (name, value) in query(args)? {
        params = match name.as_str() {
            "channel_id" => params.channel_id(text(value)?),
            "status" => params.status(PostStatus::from(text(value)?.as_str())),
            "sender" => params.sender(text(value)?),
            "collapse_key" => params.collapse_key(text(value)?),
            "tag" => params.tag(list(value, text)?),
            "tone" => params.tone(Tone::from(text(value)?.as_str())),
            "limit" => params.limit(number(&value)?),
            "cursor" => params.cursor(text(value)?),
            _ => return unknown(&name),
        };
    }
    Ok(params)
}

fn channel_list(args: &mut Args) -> Result<ChannelListParams, Failure> {
    let mut params = ChannelListParams::new();
    for (name, value) in query(args)? {
        params = match name.as_str() {
            "type" => params.type_(ChannelType::from(text(value)?.as_str())),
            "limit" => params.limit(number(&value)?),
            "cursor" => params.cursor(text(value)?),
            _ => return unknown(&name),
        };
    }
    Ok(params)
}

fn query(args: &mut Args) -> Result<Object, Failure> {
    args.0.remove("query").map_or_else(|| Ok(Object::new()), |query| Ok(Args::of(query)?.0))
}

fn ask_create(args: &mut Args) -> Result<AskCreate, Failure> {
    let mut body = Args::of(args.take("body")?)?;
    let mut ask = AskCreate::new(body.text("title")?, list(body.take("questions")?, question)?);
    for (name, value) in body.0 {
        ask = match name.as_str() {
            "channel_id" => ask.channel_id(text(value)?),
            "text" => ask.text(text(value)?),
            "priority" => ask.priority(Priority::from(text(value)?.as_str())),
            "kind" => ask.kind(text(value)?),
            "details" => ask.details(ask_details(value)?),
            "expires_in" => ask.expires_in(number(&value)?),
            "ref" => ask.ref_(text(value)?),
            "metadata" => ask.metadata(Args::of(value)?.0),
            "callback_endpoint_id" => ask.callback_endpoint_id(text(value)?),
            "test_outcome" => ask.test_outcome(test_outcome(value)?),
            "url" => ask.url(text(value)?),
            "event" => ask.event(text(value)?),
            "tags" => ask.tags(list(value, text)?),
            "tone" => ask.tone(Tone::from(text(value)?.as_str())),
            "body" => ask.body(value),
            "body_type" => ask.body_type(BodyType::from(text(value)?.as_str())),
            "language" => ask.language(text(value)?),
            _ => return unknown(&name),
        };
    }
    if let Some(key) = args.0.remove("idempotency_key") {
        ask = ask.idempotency_key(text(key)?);
    }
    Ok(ask)
}

fn ask_details(details: Value) -> Result<AskDetailsInput, Failure> {
    let mut fields = Args::of(details)?;
    let mut details = AskDetailsInput::new(fields.text("runs")?);
    for (name, value) in fields.0 {
        details = match name.as_str() {
            "runs_kind" => details.runs_kind(text(value)?),
            "about" => details.about(text(value)?),
            "where" => details.where_(text(value)?),
            "changes" => details.changes(text(value)?),
            "checks" => details.checks(text(value)?),
            "permanent" => details.permanent(yes_or_no(&value)?),
            "tied" => details.tied(yes_or_no(&value)?),
            "hidden_parts" => details.hidden_parts(number(&value)?),
            "replaces" => details.replaces(text(value)?),
            _ => return unknown(&name),
        };
    }
    Ok(details)
}

fn ask_list(args: &mut Args) -> Result<AskListParams, Failure> {
    let mut params = AskListParams::new();
    for (name, value) in query(args)? {
        params = match name.as_str() {
            "ref" => params.ref_(text(value)?),
            "status" => params.status(AskStatus::from(text(value)?.as_str())),
            "channel_id" => params.channel_id(text(value)?),
            "limit" => params.limit(number(&value)?),
            "cursor" => params.cursor(text(value)?),
            _ => return unknown(&name),
        };
    }
    Ok(params)
}

fn run_start(args: &mut Args) -> Result<RunStart, Failure> {
    let mut body = Args::of(args.take("body")?)?;
    let mut run = RunStart::new(body.text("run_key")?, body.text("title")?);
    for (name, value) in body.0 {
        run = match name.as_str() {
            "channel_id" => run.channel_id(text(value)?),
            "text" => run.text(text(value)?),
            "url" => run.url(text(value)?),
            "priority" => run.priority(Priority::from(text(value)?.as_str())),
            "step_count" => run.step_count(number(&value)?),
            "step_label" => run.step_label(text(value)?),
            _ => return unknown(&name),
        };
    }
    if let Some(key) = args.0.remove("idempotency_key") {
        run = run.idempotency_key(text(key)?);
    }
    Ok(run)
}

fn run_update(args: &mut Args) -> Result<RunUpdate, Failure> {
    let mut update = RunUpdate::new();
    for (name, value) in Args::of(args.take("body")?)?.0 {
        update = match name.as_str() {
            "step_index" => update.step_index(number(&value)?),
            "step_count" => update.step_count(number(&value)?),
            "step_label" => update.step_label(text(value)?),
            "text" => update.text(text(value)?),
            "progress" => update.progress(number(&value)?),
            _ => return unknown(&name),
        };
    }
    Ok(update)
}

fn run_end(args: &mut Args) -> Result<RunEnd, Failure> {
    let mut body = Args::of(args.take("body")?)?;
    let mut end = RunEnd::new(RunResult::from(body.text("result")?.as_str()));
    for (name, value) in body.0 {
        end = match name.as_str() {
            "text" => end.text(text(value)?),
            "url" => end.url(text(value)?),
            "body" => end.body(value),
            "body_type" => end.body_type(BodyType::from(text(value)?.as_str())),
            "language" => end.language(text(value)?),
            _ => return unknown(&name),
        };
    }
    if let Some(key) = args.0.remove("idempotency_key") {
        end = end.idempotency_key(text(key)?);
    }
    Ok(end)
}

fn raw_request(args: &mut Args) -> Result<RawRequest, Failure> {
    let as_text = |value| match value {
        Value::String(text) => text,
        other => other.to_string(),
    };
    let mut request = RawRequest::new().query(query(args)?.into_iter().map(|(name, value)| (name, as_text(value))));
    if let Some(json) = args.0.remove("json") {
        request = request.json(json);
    }
    if let Some(key) = args.0.remove("idempotency_key") {
        request = request.idempotency_key(text(key)?);
    }
    Ok(request)
}

/// An ask, or the result of a wait.
enum Answered {
    Ask(Ask),
    Result(WaitResult),
}

fn answered(args: &mut Args) -> Result<Answered, Failure> {
    let read = |ask: &Value| kit::ask(ask.to_string().as_bytes()).ok_or_else(|| fault("the ask cannot be read"));
    if let Some(ask) = args.0.remove("ask") {
        return Ok(Answered::Ask(read(&ask)?));
    }
    let mut result = Args::of(args.take("result")?)?;
    let end = WaitEnd::from(result.text("end")?.as_str());
    Ok(Answered::Result(kit::wait_result(read(&result.take("ask")?)?, end)))
}

/// The question and the option, when the call names them.
fn chosen(args: &mut Args) -> Result<Option<(String, String)>, Failure> {
    match (args.0.remove("question"), args.0.remove("option")) {
        (Some(question), Some(option)) => Ok(Some((text(question)?, text(option)?))),
        (None, None) => Ok(None),
        _ => Err(fault("question and option come together")),
    }
}

/// Calls the method of the ask, or of the result of a wait.
fn approved(args: &mut Args) -> Result<bool, Failure> {
    Ok(match (answered(args)?, chosen(args)?) {
        (Answered::Ask(ask), None) => ask.approved(),
        (Answered::Ask(ask), Some((question, option))) => ask.approved_with(&question, &option),
        (Answered::Result(result), None) => result.approved(),
        (Answered::Result(result), Some((question, option))) => result.approved_with(&question, &option),
    })
}

/// The same with what is about to start.
fn approved_for(args: &mut Args) -> Result<bool, Failure> {
    let runs = args.text("runs")?;
    let place = args.0.remove("where").map(text).transpose()?;
    let place = place.as_deref();
    Ok(match (answered(args)?, chosen(args)?) {
        (Answered::Ask(ask), None) => ask.approved_for(&runs, place),
        (Answered::Ask(ask), Some((question, option))) => ask.approved_for_with(&runs, place, &question, &option),
        (Answered::Result(result), None) => result.approved_for(&runs, place),
        (Answered::Result(result), Some((question, option))) => {
            result.approved_for_with(&runs, place, &question, &option)
        }
    })
}

fn question(question: Value) -> Result<AskQuestion, Failure> {
    let mut fields = Args::of(question)?;
    let mut question = AskQuestion::new(fields.text("key")?);
    for (name, value) in fields.0 {
        question = match name.as_str() {
            "text" => question.text(text(value)?),
            "options" => list(value, option)?.into_iter().fold(question, AskQuestion::option),
            "multi" => question.multi(yes_or_no(&value)?),
            "allow_text" => question.allow_text(yes_or_no(&value)?),
            _ => return unknown(&name),
        };
    }
    Ok(question)
}

fn option(option: Value) -> Result<AskOption, Failure> {
    let mut fields = Args::of(option)?;
    let mut option = AskOption::new(fields.text("key")?, fields.text("label")?);
    for (name, value) in fields.0 {
        option = match name.as_str() {
            "description" => option.description(text(value)?),
            "recommended" => option.recommended(yes_or_no(&value)?),
            _ => return unknown(&name),
        };
    }
    Ok(option)
}

fn test_outcome(outcome: Value) -> Result<TestOutcome, Failure> {
    let mut outcome_ = TestOutcome::new();
    for (name, value) in Args::of(outcome)?.0 {
        outcome_ = match name.as_str() {
            "status" => outcome_.status(text(value)?),
            "answers" => {
                let answers = Args::of(value)?.0.into_iter().map(|(key, value)| Ok((key, answer_value(value)?)));
                outcome_.answers(answers.collect::<Result<Vec<_>, Failure>>()?)
            }
            "after_s" => outcome_.after_s(number(&value)?),
            _ => return unknown(&name),
        };
    }
    Ok(outcome_)
}

fn answer_value(value: Value) -> Result<AnswerValue, Failure> {
    let mut answer = AnswerValue::new();
    for (name, value) in Args::of(value)?.0 {
        answer = match name.as_str() {
            "options" => answer.options(list(value, text)?),
            "text" => answer.text(text(value)?),
            _ => return unknown(&name),
        };
    }
    Ok(answer)
}

fn wait_options(args: &mut Args) -> Result<WaitOptions, Failure> {
    let options = WaitOptions::new();
    Ok(match args.0.remove("timeout_s") {
        Some(limit) => options.timeout(seconds(&limit)?),
        None => options,
    })
}

/// Makes a `Webhook` whose clock stands at the time of the call, and checks one request with it.
fn webhook_verify(args: &mut Args, now: Duration) -> Result<WebhookEvent, Failure> {
    let (secret, payload) = (args.text("secret")?, args.text("payload")?);
    let tolerance = args.0.remove("tolerance_s").map(|limit| seconds(&limit)).transpose()?;
    let headers = Args::of(args.take("headers")?)?.0;
    let header = |wanted: &str| {
        let found = headers.iter().find(|(name, _)| name.eq_ignore_ascii_case(wanted));
        found.map_or_else(|| Ok(String::new()), |(_, value)| text(value.clone()))
    };
    let headers = WebhookHeaders {
        id: header("webhook-id")?,
        timestamp: header("webhook-timestamp")?,
        signature: header("webhook-signature")?,
    };
    let mut webhook = kit::webhook_at(Webhook::new(&secret)?, now);
    if let Some(tolerance) = tolerance {
        webhook = webhook.tolerance(tolerance)?;
    }
    Ok(webhook.verify(payload.as_bytes(), &headers)?)
}

/// Plays a whole test on one fake, and returns one outcome for each of its lines.
async fn play(args: &mut Args) -> Result<Value, Failure> {
    let fake = FakeBeepy::new();
    let mut outcomes = Vec::new();
    panic::set_hook(Box::new(|_| {})); // a mistake is an outcome here, not a crash to print
    for step in list(args.take("steps")?, Args::of)? {
        let result = caught(line(&fake, step, &outcomes)).await.unwrap_or_else(|text| Err(Failure::Mistake(text)));
        outcomes.push(outcome(result));
    }
    let _ = panic::catch_unwind(AssertUnwindSafe(|| drop(fake))); // its end tells of a mistake again
    drop(panic::take_hook());
    Ok(Value::Array(outcomes))
}

/// Gives the text of a panic in the future as an error.
async fn caught<T>(future: impl Future<Output = T>) -> Result<T, String> {
    let mut future = pin!(future);
    std::future::poll_fn(|context| match panic::catch_unwind(AssertUnwindSafe(|| future.as_mut().poll(context))) {
        Ok(poll) => poll.map(Ok),
        Err(panic) => Poll::Ready(Err(panic.downcast_ref::<String>().cloned().unwrap_or_default())),
    })
    .await
}

/// Does one line: a line of the script, a call, or a look at what was sent.
async fn line(fake: &FakeBeepy, mut step: Args, outcomes: &[Value]) -> Result<Written, Failure> {
    let mut args = Args::of(step.0.remove("args").unwrap_or_else(|| json!({})))?;
    for value in args.0.values_mut() {
        put_results_in(value, outcomes)?;
    }
    if let Some(script) = step.0.remove("script") {
        match text(script)?.as_str() {
            "approve" => fake.approve(),
            "deny" => fake.deny(),
            "answer" => {
                let answers = Args::of(args.take("answers")?)?.0.into_iter();
                fake.answer(answers.map(|(key, value)| Ok((key, text(value)?))).collect::<Result<Vec<_>, Failure>>()?);
            }
            "expire" => fake.expire(),
            "no_answer" => fake.no_answer(),
            "fail" => fake.fail(number(&args.take("status")?)?, args.text("code")?),
            "no_network" => fake.no_network(),
            other => return Err(fault(format!("the fake has no line {other}"))),
        }
        return Ok(().into());
    }
    if let Some(list) = step.0.remove("read") {
        let sent = match text(list)?.as_str() {
            "sent" => fake.sent().into_iter().map(sent_request).collect(),
            "sent_posts" => fake.sent_posts(),
            "sent_asks" => fake.sent_asks(),
            other => return Err(fault(format!("the fake has no list {other}"))),
        };
        return Ok(Value::Array(sent).into());
    }
    let result = call(&fake.client(), &step.text("op")?, &mut args, Duration::ZERO).await;
    match args.0.keys().next() {
        Some(name) => unknown(name),
        None => result,
    }
}

fn sent_request(request: SentRequest) -> Value {
    let SentRequest { method, path, json, idempotency_key, .. } = request;
    json!({"method": method, "path": path, "json": json, "idempotency_key": idempotency_key})
}

/// Puts what earlier lines returned in the place of each `{"result_of": …}`.
fn put_results_in(value: &mut Value, outcomes: &[Value]) -> Result<(), Failure> {
    if let Some(line) = value.get("result_of").and_then(Value::as_u64) {
        let pointer = value["field"].as_str().map_or_else(String::new, |field| format!("/{}", field.replace('.', "/")));
        let earlier = usize::try_from(line).ok().and_then(|line| outcomes.get(line.checked_sub(1)?));
        let found = earlier.and_then(|outcome| outcome.get("result")?.pointer(&pointer)).filter(|v| !v.is_null());
        *value = found.cloned().ok_or_else(|| fault(format!("line {line} returned no {pointer}")))?;
        return Ok(());
    }
    match value {
        Value::Object(fields) => fields.values_mut().try_for_each(|field| put_results_in(field, outcomes)),
        Value::Array(items) => items.iter_mut().try_for_each(|item| put_results_in(item, outcomes)),
        _ => Ok(()),
    }
}

fn signed(args: &mut Args) -> Result<Value, Failure> {
    let event = signed_event(&args.text("secret")?, &args.text("type")?, args.take("data")?)?;
    let WebhookHeaders { id, timestamp, signature } = event.headers;
    let payload = String::from_utf8(event.payload).map_err(|error| fault(error.to_string()))?;
    let headers = json!({"webhook-id": id, "webhook-timestamp": timestamp, "webhook-signature": signature});
    Ok(json!({"payload": payload, "headers": headers}))
}

/// A returned object, written back with the names of the API.
struct Written {
    result: Value,
    replayed: Option<bool>,
    extra_keys: Vec<String>,
}

fn written(object: &impl Serialize, replayed: Option<bool>, extra: &Object) -> Written {
    Written { result: json!(object), replayed, extra_keys: extra.keys().cloned().collect() }
}

impl From<()> for Written {
    fn from((): ()) -> Self {
        written(&Value::Null, None, &Object::new())
    }
}

impl From<Value> for Written {
    fn from(value: Value) -> Self {
        written(&value, None, &Object::new())
    }
}

impl From<bool> for Written {
    fn from(yes: bool) -> Self {
        written(&yes, None, &Object::new())
    }
}

impl From<WebhookEvent> for Written {
    fn from(event: WebhookEvent) -> Self {
        written(&event, None, &Object::new())
    }
}

impl From<RawResponse> for Written {
    fn from(response: RawResponse) -> Self {
        let headers: Object = response.headers.into_iter().map(|(name, value)| (name, json!(value))).collect();
        let result = json!({"status": response.status, "headers": headers, "json": response.json});
        written(&result, None, &Object::new())
    }
}

impl From<WaitResult> for Written {
    fn from(result: WaitResult) -> Self {
        written(&result, Some(result.replayed), &result.ask.extra)
    }
}

impl<T: Serialize> From<Page<T>> for Written {
    fn from(page: Page<T>) -> Self {
        written(&page, None, &page.extra)
    }
}

macro_rules! written_from {
    ($($type:ident)* , replayed: $($write:ident)*) => {
        $(impl From<$type> for Written {
            fn from(object: $type) -> Self {
                written(&object, None, &object.extra)
            }
        })*
        $(impl From<$write> for Written {
            fn from(object: $write) -> Self {
                written(&object, Some(object.replayed), &object.extra)
            }
        })*
    };
}

written_from!(Post Channel KeyInfo, replayed: PostWriteResult Ask Run);

/// An error as the kit wants it, and the names in the `extra` of its problem.
fn error_object(error: &Error) -> (Value, Vec<String>) {
    let message = error.to_string();
    match error {
        Error::Api(e) => (
            json!({
                "type": "api", "message": message, "status": e.status, "code": e.code, "problem": e.problem,
                "request_id": e.request_id, "retry_after_s": e.retry_after_s,
            }),
            e.problem.iter().flat_map(|problem| problem.extra.keys().cloned()).collect(),
        ),
        Error::Details(e) => (
            json!({
                "type": "details", "message": message, "status": e.status, "code": e.code, "request_id": e.request_id,
                "ask": e.ask,
            }),
            e.ask.extra.keys().cloned().collect(),
        ),
        Error::Network(e) => {
            (json!({"type": "network", "message": message, "url": e.url, "reason": e.reason}), Vec::new())
        }
        Error::Config(_) => (json!({"type": "config", "message": message}), Vec::new()),
        Error::Webhook(e) => (json!({"type": "webhook", "message": message, "reason": e.reason}), Vec::new()),
        _ => (json!({"type": "driver", "message": message}), Vec::new()),
    }
}

/// Hands every sleep to the kit, which moves its clock instead of waiting.
struct KitTime {
    http: reqwest::Client,
    sleep_url: String,
    now: Mutex<Duration>,
    fault: Mutex<Option<String>>,
}

impl KitTime {
    async fn ask_kit(&self, wait: Duration) -> Result<Duration, String> {
        let body = json!({"s": wait.as_secs_f64()}).to_string();
        let request = self.http.post(&self.sleep_url).header("content-type", "application/json").body(body);
        let answer = request.send().await.map_err(|error| error.to_string())?;
        let answer = answer.bytes().await.map_err(|error| error.to_string())?;
        let answer: Value = serde_json::from_slice(&answer).map_err(|error| error.to_string())?;
        answer["now_ms"].as_u64().map(Duration::from_millis).ok_or_else(|| format!("the kit did not sleep: {answer}"))
    }
}

impl Time for KitTime {
    fn sleep(&self, wait: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async move {
            match self.ask_kit(wait).await {
                Ok(now) => *locked(&self.now) = now,
                Err(error) => *locked(&self.fault) = Some(error),
            }
        })
    }

    fn now(&self) -> Duration {
        *locked(&self.now)
    }
}

fn locked<T>(value: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Makes a client and calls the one method the line names.
async fn run(line: &mut Args, time: &Arc<KitTime>, retries: &Arc<Mutex<Vec<Value>>>) -> Result<Written, Failure> {
    let mut options = Args::of(line.take("client")?)?;
    let heard = Arc::clone(retries);
    let mut builder = Beepy::builder(options.text("api_key")?).base_url(&line.text("base_url")?).on_retry(
        move |error, wait, next_try| {
            let mut retry = error_object(error).0;
            retry["wait_s"] = json!(wait.as_secs_f64());
            retry["next_try"] = json!(next_try);
            locked(&heard).push(retry);
        },
    );
    for (name, value) in options.0 {
        builder = match name.as_str() {
            "timeout_s" => builder.timeout(seconds(&value)?),
            "max_tries" => {
                builder.max_tries(u32::try_from(number(&value)?).map_err(|_| fault("max_tries is out of range"))?)
            }
            "user_agent" => builder.user_agent(&text(value)?),
            _ => return unknown(&name),
        };
    }
    let client = kit::with_time(builder, Arc::clone(time) as Arc<dyn Time>).build()?;
    let mut args = Args::of(line.take("args")?)?;
    let result = call(&client, &line.text("op")?, &mut args, time.now()).await;
    if let Some(error) = locked(&time.fault).take() {
        return Err(Failure::Driver(error));
    }
    match args.0.keys().next() {
        Some(name) => unknown(name),
        None => result,
    }
}

async fn answer_to(line: &str, http: &reqwest::Client) -> Value {
    let mut line = match serde_json::from_str(line) {
        Ok(Value::Object(fields)) => Args(fields),
        _ => return json!({"ok": false, "error": {"type": "driver", "message": "the line is no JSON object"}}),
    };
    if line.0.get("cmd") == Some(&json!("hello")) {
        return json!({"sdk": "rust", "version": env!("CARGO_PKG_VERSION"), "protocol": 1, "ops": OPS});
    }
    let time = Arc::new(KitTime {
        http: http.clone(),
        sleep_url: format!("{}/__kit/sleep", line.0.get("kit_url").and_then(Value::as_str).unwrap_or_default()),
        now: Mutex::new(Duration::from_millis(line.0.get("now_ms").and_then(Value::as_u64).unwrap_or_default())),
        fault: Mutex::new(None),
    });
    let retries = Arc::new(Mutex::new(Vec::new()));
    let result = run(&mut line, &time, &retries).await;
    let mut answer = outcome(result);
    answer["id"] = json!(line.0.get("id"));
    answer["retries"] = json!(*locked(&retries));
    answer
}

/// What a call gave, as the kit wants it.
fn outcome(result: Result<Written, Failure>) -> Value {
    let mut answer = json!({"ok": result.is_ok()});
    match result {
        Ok(written) => {
            answer["result"] = written.result;
            answer["extra_keys"] = json!(written.extra_keys);
            if let Some(replayed) = written.replayed {
                answer["replayed"] = json!(replayed);
            }
        }
        Err(Failure::Sdk(error)) => {
            let (error, extra_keys) = error_object(&error);
            answer["error"] = error;
            answer["extra_keys"] = json!(extra_keys);
        }
        Err(Failure::Mistake(message)) => answer["error"] = json!({"type": "mistake", "message": message}),
        Err(Failure::Driver(message)) => answer["error"] = json!({"type": "driver", "message": message}),
    }
    answer
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let http = reqwest::Client::builder().no_proxy().build()?;
    for line in io::stdin().lock().lines() {
        let answer = answer_to(&line?, &http).await;
        let mut out = io::stdout().lock();
        writeln!(out, "{answer}")?;
        out.flush()?;
    }
    Ok(())
}
