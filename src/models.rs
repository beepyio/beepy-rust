// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! What the API sends back. Times and IDs stay text, as they came.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Map, Value};

use crate::read::readable;
use crate::{AskStatus, BodyType, ChannelType, KeyMode, PostStatus, Priority, RunStatus, Tone, WaitEnd};

/// A post in a channel.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Post {
    /// The ID of the post.
    pub id: String,
    /// `None` for the server key of a Connect app.
    pub channel_id: Option<String>,
    /// The connection it was sent through, if any.
    pub connection_id: Option<String>,
    /// True when it was sent through a test connection.
    pub is_test: Option<bool>,
    /// True when a test key sent it: nobody got it.
    pub dry_run: Option<bool>,
    /// Who sent it.
    pub sender: Sender,
    /// The title.
    pub title: String,
    /// The text under the title.
    pub text: Option<String>,
    /// How loud it is.
    pub priority: Priority,
    /// The main link.
    pub url: Option<String>,
    /// More links, after `url`.
    pub links: Vec<PostLink>,
    /// A label of your own, such as `deploy.finished`.
    pub event: Option<String>,
    /// Short labels.
    pub tags: Vec<String>,
    /// What it means.
    pub tone: Tone,
    /// A post with the same key updates this one while it is open.
    pub collapse_key: Option<String>,
    /// Grows with every update.
    pub revision: i64,
    /// What the body is, without its content.
    pub body_summary: Option<BodySummary>,
    /// Whether it still needs somebody.
    pub status: PostStatus,
    /// When it was resolved.
    pub resolved_at: Option<String>,
    /// Who resolved it.
    pub resolved_by: Option<Sender>,
    /// The ask this post shows, if any.
    pub ask_id: Option<String>,
    /// The run this post shows, if any.
    pub run_id: Option<String>,
    /// Until when the push may still be delivered.
    pub expires_at: String,
    /// When it was created.
    pub created_at: String,
    /// When it was last changed.
    pub updated_at: String,
    /// Fields the API sent that this release does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

readable!(Post {
    id, channel_id, connection_id, is_test, dry_run, sender, title, text, priority, url, links, event, tags, tone,
    collapse_key, revision, body_summary, status, resolved_at, resolved_by, ask_id, run_id, expires_at, created_at,
    updated_at,
} extra);

/// The post a call created or updated.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct PostWriteResult {
    /// The ID of the post.
    pub id: String,
    /// `None` for the server key of a Connect app.
    pub channel_id: Option<String>,
    /// The connection it was sent through, if any.
    pub connection_id: Option<String>,
    /// True when it was sent through a test connection.
    pub is_test: Option<bool>,
    /// True when a test key sent it: nobody got it.
    pub dry_run: Option<bool>,
    /// Who sent it.
    pub sender: Sender,
    /// The title.
    pub title: String,
    /// The text under the title.
    pub text: Option<String>,
    /// How loud it is.
    pub priority: Priority,
    /// The main link.
    pub url: Option<String>,
    /// More links, after `url`.
    pub links: Vec<PostLink>,
    /// A label of your own, such as `deploy.finished`.
    pub event: Option<String>,
    /// Short labels.
    pub tags: Vec<String>,
    /// What it means.
    pub tone: Tone,
    /// A post with the same key updates this one while it is open.
    pub collapse_key: Option<String>,
    /// Grows with every update.
    pub revision: i64,
    /// What the body is, without its content.
    pub body_summary: Option<BodySummary>,
    /// Whether it still needs somebody.
    pub status: PostStatus,
    /// When it was resolved.
    pub resolved_at: Option<String>,
    /// Who resolved it.
    pub resolved_by: Option<Sender>,
    /// The ask this post shows, if any.
    pub ask_id: Option<String>,
    /// The run this post shows, if any.
    pub run_id: Option<String>,
    /// Until when the push may still be delivered.
    pub expires_at: String,
    /// When it was created.
    pub created_at: String,
    /// When it was last changed.
    pub updated_at: String,
    /// `created`, `updated`, `unchanged` or `duplicate`.
    pub outcome: String,
    /// The priority it was sent with. For a Connect app that is `normal` while the person has not allowed `urgent`.
    pub priority_applied: Option<Priority>,
    /// The tags that were left out.
    pub ignored_tags: Vec<IgnoredTag>,
    /// Fields the API sent that this release does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
    /// True when an earlier call with the same idempotency key did this, and this is its stored answer. Only a key of
    /// your own can tell. If the SDK had to try again, that earlier call may be this one.
    #[serde(skip)]
    pub replayed: bool,
}

readable!(PostWriteResult {
    id, channel_id, connection_id, is_test, dry_run, sender, title, text, priority, url, links, event, tags, tone,
    collapse_key, revision, body_summary, status, resolved_at, resolved_by, ask_id, run_id, expires_at, created_at,
    updated_at, outcome, priority_applied, ignored_tags,
} extra replayed);

/// A link of a post.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct PostLink {
    /// The address it opens.
    pub url: String,
    /// The host name in `url`.
    pub host: String,
    /// The text to show.
    pub label: Option<String>,
    /// `link` or `attachment`.
    pub kind: String,
    /// The name to show for an attachment. It is not a path.
    pub file_name: Option<String>,
}

readable!(PostLink { url, host, label, kind, file_name });

/// Who sent a post, or who resolved it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Sender {
    /// What kind of sender it is, such as `api_key`.
    #[serde(rename = "type")]
    pub type_: String,
    /// The ID of the sender.
    pub id: Option<String>,
    /// As it was when the post was sent.
    pub name: String,
}

readable!(Sender { type_ = "type", id, name });

/// What the body of a post is, without its content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct BodySummary {
    /// The body type.
    #[serde(rename = "type")]
    pub type_: BodyType,
    /// For `json` and `form`: how many fields. 500 stands for 500 or more.
    pub keys: Option<i64>,
    /// For text of any kind: how many lines.
    pub lines: Option<i64>,
    /// For `csv` and `ndjson`: how many records.
    pub rows: Option<i64>,
    /// The size of the body.
    pub bytes: i64,
    /// True when the body is not what its type says.
    pub invalid: Option<bool>,
    /// For `code`: its language.
    pub language: Option<String>,
}

readable!(BodySummary { type_ = "type", keys, lines, rows, bytes, invalid, language });

/// A tag the API left out, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct IgnoredTag {
    /// The tag.
    pub tag: Option<String>,
    /// Why it was left out.
    pub reason: String,
}

readable!(IgnoredTag { tag, reason });

/// An ask and, once somebody answered, its answer.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Ask {
    /// The ID of the ask.
    pub id: String,
    /// The post that shows this ask.
    pub post_id: String,
    /// `None` for the server key of a Connect app.
    pub channel_id: Option<String>,
    /// The connection it was sent through, if any.
    pub connection_id: Option<String>,
    /// True when a test key sent it: nobody got it.
    pub dry_run: Option<bool>,
    /// What it is about, such as `deploy`.
    pub kind: String,
    /// The title.
    pub title: String,
    /// The text under the title.
    pub text: Option<String>,
    /// What a yes starts. `None` when no details were sent.
    pub details: Option<AskDetails>,
    /// Set when a newer ask has taken its place.
    pub changed: Option<AskChange>,
    /// What it asks.
    pub questions: Vec<AskQuestion>,
    /// Your own ID, as you sent it.
    #[serde(rename = "ref")]
    pub ref_: Option<String>,
    /// Your own data, as you sent it.
    pub metadata: Option<Map<String, Value>>,
    /// Short labels.
    pub tags: Vec<String>,
    /// What it means.
    pub tone: Tone,
    /// The tags that were left out. Only on the ask that `create` returns.
    pub ignored_tags: Option<Vec<IgnoredTag>>,
    /// The webhook endpoint that hears about this ask.
    pub callback_endpoint_id: Option<String>,
    /// Where it stands.
    pub status: AskStatus,
    /// Until when it can be answered.
    pub expires_at: String,
    /// The answer, once somebody gave one.
    pub answer: Option<AskAnswer>,
    /// When it was canceled.
    pub cancelled_at: Option<String>,
    /// `sender`, `member`, or `post_deleted`.
    pub cancelled_by: Option<String>,
    /// How far its escalation has gone.
    pub escalation: Option<AskEscalation>,
    /// When it was created.
    pub created_at: String,
    /// While it is pending: the seconds before the next wait call.
    pub retry_after_s: Option<i64>,
    /// Fields the API sent that this release does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
    /// True when an earlier call with the same idempotency key did this, and this is its stored answer. Only a key of
    /// your own can tell. If the SDK had to try again, that earlier call may be this one.
    #[serde(skip)]
    pub replayed: bool,
}

readable!(Ask {
    id, post_id, channel_id, connection_id, dry_run, kind, title, text, details, changed, questions, ref_ = "ref",
    metadata, tags, tone, ignored_tags, callback_endpoint_id, status, expires_at, answer, cancelled_at,
    cancelled_by, escalation, created_at, retry_after_s,
} extra replayed);

impl Ask {
    /// Whether the ask is answered with the option `approve` of the question `confirm`, and with nothing else.
    ///
    /// It is false for everything else: still pending, expired, canceled, another option, a second option, a text. The
    /// answer of a stand-in and the made-up answer to a test key count too; `answered_as` and `source` of the answer
    /// tell them apart.
    #[must_use]
    pub fn approved(&self) -> bool {
        self.approved_with("confirm", "approve")
    }

    /// As [`Ask::approved`], with a question and an option of your own.
    #[must_use]
    pub fn approved_with(&self, question: &str, option: &str) -> bool {
        self.status == AskStatus::Answered
            && self
                .answer
                .as_ref()
                .and_then(|answer| answer.answers.get(question)?.options.as_deref())
                .is_some_and(|chosen| matches!(chosen, [only] if only == option))
    }

    /// Whether the ask is approved, as [`Ask::approved`] says, and showed exactly what is about to start: the same
    /// `runs` and the same `where_` as in its `details`, letter for letter. `None` means no place.
    ///
    /// Call it right before you start, with what you start then and not with what the ask holds. Every doubt is false:
    /// an ask without `details`, one more space, a place that only one side names, an ask that a newer one has replaced.
    /// It does not know whether a yes was used before: start once for each yes.
    #[must_use]
    pub fn approved_for(&self, runs: &str, where_: Option<&str>) -> bool {
        self.approved_for_with(runs, where_, "confirm", "approve")
    }

    /// As [`Ask::approved_for`], with a question and an option of your own.
    #[must_use]
    pub fn approved_for_with(&self, runs: &str, where_: Option<&str>, question: &str, option: &str) -> bool {
        self.approved_with(question, option)
            && self.changed.is_none()
            && !runs.is_empty()
            && self.details.as_ref().is_some_and(|shown| shown.runs == runs && shown.where_.as_deref() == where_)
    }
}

/// A question of an ask.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct AskQuestion {
    /// What an answer names.
    pub key: String,
    /// The question. With one question, the title of the ask may be the question.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The options to choose from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<AskOption>>,
    /// True when several options may be chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub multi: Option<bool>,
    /// True when a free text may be the answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_text: Option<bool>,
}

readable!(AskQuestion { key, text, options, multi, allow_text });

impl AskQuestion {
    /// A question with its key, which an answer names.
    #[must_use]
    pub fn new(key: impl Into<String>) -> Self {
        Self { key: key.into(), text: None, options: None, multi: None, allow_text: None }
    }

    /// Sets the question. With one question, the title of the ask may be the question.
    #[must_use]
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Adds an option to choose from.
    #[must_use]
    pub fn option(mut self, option: AskOption) -> Self {
        self.options.get_or_insert_default().push(option);
        self
    }

    /// Says whether several options may be chosen.
    #[must_use]
    pub fn multi(mut self, multi: bool) -> Self {
        self.multi = Some(multi);
        self
    }

    /// Says whether a free text may be the answer.
    #[must_use]
    pub fn allow_text(mut self, allow_text: bool) -> Self {
        self.allow_text = Some(allow_text);
        self
    }
}

/// An option of a question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct AskOption {
    /// What an answer names.
    pub key: String,
    /// What people see.
    pub label: String,
    /// More about the option.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// True for the option you recommend.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recommended: Option<bool>,
}

readable!(AskOption { key, label, description, recommended });

impl AskOption {
    /// An option with its key, which an answer names, and its label, which people see.
    #[must_use]
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self { key: key.into(), label: label.into(), description: None, recommended: None }
    }

    /// Says more about the option.
    #[must_use]
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Says whether you recommend this option.
    #[must_use]
    pub fn recommended(mut self, recommended: bool) -> Self {
        self.recommended = Some(recommended);
        self
    }
}

/// The answer to an ask.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct AskAnswer {
    /// The answer to each question, by the `key` of the question.
    pub answers: BTreeMap<String, AnswerValue>,
    /// `None` for the server key of a Connect app.
    pub answered_by: Option<PersonName>,
    /// When it was answered.
    pub answered_at: String,
    /// `recipient`, or `stand_in` when the stand-in of the channel answered.
    pub answered_as: Option<String>,
    /// Where the answer was given: `app`, `notification`, `panel`, or `test` for the made-up answer to a test key.
    pub source: Option<String>,
}

readable!(AskAnswer { answers, answered_by, answered_at, answered_as, source });

/// The answer to one question: the keys of the chosen options, or a text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct AnswerValue {
    /// The keys of the chosen options.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<String>>,
    /// The text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

readable!(AnswerValue { options, text });

impl AnswerValue {
    /// An answer without options and text, for [`TestOutcome`](crate::TestOutcome).
    #[must_use]
    #[allow(clippy::new_without_default)] // an empty answer is only the start of one
    pub fn new() -> Self {
        Self { options: None, text: None }
    }

    /// Sets the keys of the chosen options.
    #[must_use]
    pub fn options(mut self, options: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.options = Some(options.into_iter().map(Into::into).collect());
        self
    }

    /// Sets the text.
    #[must_use]
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }
}

/// How far the escalation of an ask has gone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct AskEscalation {
    /// `none`, `channel` when the channel was rung again, or `stand_in` when its stand-in got the ask.
    pub step: String,
    /// When the channel was rung again.
    pub escalated_at: Option<String>,
    /// When the stand-in got the ask.
    pub stand_in_notified_at: Option<String>,
    /// Why no stand-in got the ask.
    pub stand_in_skipped_reason: Option<String>,
}

readable!(AskEscalation { step, escalated_at, stand_in_notified_at, stand_in_skipped_reason });

/// The name of a person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct PersonName {
    /// The ID of the person.
    pub user_id: Option<String>,
    /// The first name.
    pub first_name: String,
    /// The last name.
    pub last_name: String,
}

readable!(PersonName { user_id, first_name, last_name });

/// What an ask shows of the thing that a yes starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct AskDetails {
    /// The command, commit, query or payment, letter for letter.
    pub runs: String,
    /// What `runs` is, such as `command`.
    pub runs_kind: Option<String>,
    /// A line that explains it.
    pub about: Option<String>,
    /// The place it runs in.
    #[serde(rename = "where")]
    pub where_: Option<String>,
    /// What it changes.
    pub changes: Option<String>,
    /// What was checked before.
    pub checks: Option<String>,
    /// It cannot be undone.
    pub permanent: bool,
    /// The sender promised to start only this, once.
    pub tied: bool,
    /// How many secrets stand as `…` in `runs`.
    pub hidden_parts: i64,
    /// The ID of the older ask that this one replaces.
    pub replaces: Option<String>,
}

readable!(AskDetails {
    runs, runs_kind, about, where_ = "where", changes, checks, permanent, tied, hidden_parts, replaces,
});

/// Says that a newer ask has taken the place of an ask.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct AskChange {
    /// When.
    pub at: String,
    /// What the newer ask runs.
    pub now: Option<String>,
    /// The ID of the newer ask.
    pub ask_id: String,
}

readable!(AskChange { at, now, ask_id });

/// How a wait for an answer ended.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct WaitResult {
    /// The ask as it was when the wait ended.
    pub ask: Ask,
    /// The status that ended the wait, or [`WaitEnd::Open`] when the time ran out first.
    pub end: WaitEnd,
    /// True when an earlier call with the same idempotency key created the ask. Only a key of your own can tell. If the
    /// SDK had to try again, that earlier call may be this one.
    #[serde(skip)]
    pub replayed: bool,
}

impl WaitResult {
    /// Whether the wait ended with the option `approve` of the question `confirm`, and with nothing else, as
    /// [`Ask::approved`] says.
    #[must_use]
    pub fn approved(&self) -> bool {
        self.approved_with("confirm", "approve")
    }

    /// As [`WaitResult::approved`], with a question and an option of your own.
    #[must_use]
    pub fn approved_with(&self, question: &str, option: &str) -> bool {
        self.end == WaitEnd::Answered && self.ask.approved_with(question, option)
    }

    /// Whether the wait ended with a yes to exactly what is about to start, as [`Ask::approved_for`] says.
    #[must_use]
    pub fn approved_for(&self, runs: &str, where_: Option<&str>) -> bool {
        self.approved_for_with(runs, where_, "confirm", "approve")
    }

    /// As [`WaitResult::approved_for`], with a question and an option of your own.
    #[must_use]
    pub fn approved_for_with(&self, runs: &str, where_: Option<&str>, question: &str, option: &str) -> bool {
        self.end == WaitEnd::Answered && self.ask.approved_for_with(runs, where_, question, option)
    }
}

/// A run: a job that reports its progress.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Run {
    /// The ID of the run.
    pub id: String,
    /// The post that shows this run.
    pub post_id: String,
    /// The channel it is in.
    pub channel_id: String,
    /// Your own ID of the run.
    pub run_key: String,
    /// True when a test key started it: nobody got it.
    pub dry_run: Option<bool>,
    /// The title.
    pub title: String,
    /// Where it stands.
    pub status: RunStatus,
    /// Grows with every update.
    pub seq: i64,
    /// The step it is at.
    pub step_index: Option<i64>,
    /// How many steps there are.
    pub step_count: Option<i64>,
    /// What the step is called.
    pub step_label: Option<String>,
    /// From 0 to 100.
    pub progress: Option<i64>,
    /// The text of its end.
    pub result_text: Option<String>,
    /// When it started.
    pub started_at: String,
    /// When it last reported.
    pub last_update_at: Option<String>,
    /// When it ended.
    pub ended_at: Option<String>,
    /// Fields the API sent that this release does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
    /// True when the run was there already, or when an earlier call with the same idempotency key did this. Only a key of
    /// your own can tell the second. If the SDK had to try again, that earlier call may be this one.
    #[serde(skip)]
    pub replayed: bool,
}

readable!(Run {
    id, post_id, channel_id, run_key, dry_run, title, status, seq, step_index, step_count, step_label, progress,
    result_text, started_at, last_update_at, ended_at,
} extra replayed);

/// A channel.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Channel {
    /// The ID of the channel.
    pub id: String,
    /// The channel code: a number for people, for example in a support request. It grants nothing.
    pub code: String,
    /// How it takes posts.
    #[serde(rename = "type")]
    pub type_: ChannelType,
    /// Who gets its posts: `only_me`, `team`, or `custom` for chosen people.
    pub recipients: String,
    /// The name.
    pub name: String,
    /// What it is for.
    pub description: Option<String>,
    /// `None` when it is not paused.
    pub paused: Option<Pause>,
    /// When it was created.
    pub created_at: String,
    /// Fields the API sent that this release does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

readable!(Channel { id, code, type_ = "type", recipients, name, description, paused, created_at } extra);

/// Why a channel is paused, and until when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Pause {
    /// When it was paused.
    pub at: String,
    /// Why it was paused.
    pub reason: String,
    /// `None` when nobody said until when.
    pub until: Option<String>,
}

readable!(Pause { at, reason, until });

/// What the API key of this client is and may do.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct KeyInfo {
    /// The ID of the key, which is not the key itself.
    pub id: String,
    /// `api`, or `connect` for the server key of a Connect app.
    pub kind: String,
    /// Whether anybody gets what it sends.
    pub mode: Option<KeyMode>,
    /// The name.
    pub name: String,
    /// How the key starts.
    pub prefix: String,
    /// How the key ends.
    pub last4: String,
    /// What the key may do.
    pub scopes: Vec<String>,
    /// Its workspace.
    pub workspace: Option<KeyWorkspace>,
    /// Only for the server key of a Connect app.
    pub app: Option<KeyApp>,
    /// `all`, or `custom` for the channels in `channels`.
    pub channel_access: Option<String>,
    /// The channels on its list.
    pub channels: Option<Vec<KeyChannel>>,
    /// The channel that gets a post, an ask or a run without a `channel_id`.
    pub default_channel: Option<KeyChannel>,
    /// The channels this key can send to now, 200 at most.
    pub reached_channels: Option<Vec<KeyReachedChannel>>,
    /// How many channels this key can send to now.
    pub reached_count: Option<i64>,
    /// The person who made the key.
    pub maker: Option<KeyMaker>,
    /// Where the key was made.
    pub origin: Option<String>,
    /// Until when it works.
    pub expires_at: Option<String>,
    /// How many requests it may send in a minute.
    pub rate_limit_per_minute: Option<i64>,
    /// How much of each limit is used.
    pub usage: Option<Vec<UsageLine>>,
    /// Fields the API sent that this release does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

readable!(KeyInfo {
    id, kind, mode, name, prefix, last4, scopes, workspace, app, channel_access, channels, default_channel,
    reached_channels, reached_count, maker, origin, expires_at, rate_limit_per_minute, usage,
} extra);

/// The workspace of a key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct KeyWorkspace {
    /// The ID of the workspace.
    pub id: String,
    /// The name.
    pub name: String,
    /// The plan it is on.
    pub plan_key: Option<String>,
}

readable!(KeyWorkspace { id, name, plan_key });

/// The app of a key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct KeyApp {
    /// The ID of the app.
    pub id: String,
    /// The name.
    pub name: String,
    /// Where it stands.
    pub status: String,
    /// `live` or `test`.
    pub mode: String,
}

readable!(KeyApp { id, name, status, mode });

/// A channel on the list of a key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct KeyChannel {
    /// The ID of the channel.
    pub id: String,
    /// The name.
    pub name: String,
}

readable!(KeyChannel { id, name });

/// A channel a key can send to now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct KeyReachedChannel {
    /// The ID of the channel.
    pub id: String,
    /// The name.
    pub name: String,
    /// Who gets its posts: `only_me`, `team`, or `custom` for chosen people.
    pub recipients: String,
    /// True for the channel that gets a post without a `channel_id`.
    pub default: bool,
}

readable!(KeyReachedChannel { id, name, recipients, default });

/// The person who made a key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct KeyMaker {
    /// The ID of the person.
    pub id: String,
    /// The name.
    pub name: Option<String>,
    /// Only for a key that `beepy login` made.
    pub email: Option<String>,
}

readable!(KeyMaker { id, name, email });

/// How much of a limit is used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct UsageLine {
    /// Which limit it is, such as `posts_month`.
    pub limit_key: String,
    /// `None` when there is no limit.
    pub limit: Option<i64>,
    /// How much is used.
    pub used: i64,
    /// When the limit starts again.
    pub resets_at: Option<String>,
}

readable!(UsageLine { limit_key, limit, used, resets_at });

/// What the API says about an error.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Problem {
    /// A URL that names the kind of error. There may be no page behind it.
    #[serde(rename = "type")]
    pub type_: String,
    /// A short text for developers.
    pub title: String,
    /// The HTTP status.
    pub status: i64,
    /// More about this one error.
    pub detail: Option<String>,
    /// What to tell errors apart by.
    pub code: String,
    /// Names this request when you contact support.
    pub request_id: String,
    /// With `validation_failed`: what is wrong with each field.
    pub errors: Option<Vec<FieldError>>,
    /// With `limit_exceeded` and `plan_required`: which limit it is.
    pub limit_key: Option<String>,
    /// The limit.
    pub limit: Option<i64>,
    /// How much of the limit is used.
    pub used: Option<i64>,
    /// When the limit starts again.
    pub resets_at: Option<String>,
    /// The seconds to wait before another try.
    pub retry_after_s: Option<i64>,
    /// With `feature_paused`: what is switched off.
    pub surface: Option<String>,
    /// With `feature_paused`: `global`, or `workspace` when it is for this workspace only.
    pub scope: Option<String>,
    /// The ask as it is now, when it could not be canceled.
    pub ask: Option<Ask>,
    /// With `upgrade_required`: the platform of the app that is too old.
    pub platform: Option<String>,
    /// The oldest version of the app that still works.
    pub min_version: Option<String>,
    /// The newest version of the app.
    pub latest_version: Option<String>,
    /// Where to get it.
    pub store_url: Option<String>,
    /// Fields the API sent that this release does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

readable!(Problem {
    type_ = "type", title, status, detail, code, request_id, errors, limit_key, limit, used, resets_at, retry_after_s,
    surface, scope, ask, platform, min_version, latest_version, store_url,
} extra);

/// What is wrong with one field of a request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct FieldError {
    /// The name of the field, as the API writes it.
    pub field: String,
    /// What to tell errors apart by.
    pub code: String,
    /// A short text for developers.
    pub message: String,
}

readable!(FieldError { field, code, message });

/// One page of a list. Give `next_cursor` as the `cursor` of the next call to get the next page.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Page<T> {
    /// The entries.
    pub data: Vec<T>,
    /// `None` on the last page.
    pub next_cursor: Option<String>,
    /// Fields the API sent that this release does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

readable!(Page<T> { data, next_cursor } extra);

/// The answer to [`Beepy::request`](crate::Beepy::request).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RawResponse {
    /// The HTTP status.
    pub status: i64,
    /// The headers, their names in small letters. A name may be there more than once.
    pub headers: Vec<(String, String)>,
    /// The body. Null when there is none.
    pub json: Value,
}
