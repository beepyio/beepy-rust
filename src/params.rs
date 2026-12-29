// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! What a call sends. A field that is not set is not sent, and the API uses its own default.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::Serialize;
use serde_json::{Map, Value};

use crate::{AnswerValue, AskQuestion, AskStatus, BodyType, ChannelType, PostStatus, Priority, RunResult, Tone};

/// Writes a request type: its fields, `new` with the required ones, and a setter for each optional one, all with the
/// same comment. What stands in brackets is the argument of `new` or of the setter, and how it becomes the field.
macro_rules! request {
    (
        $(#[$about:meta])*
        $request:ident {
            $($(#[doc = $must_doc:literal])+ $must:ident: $must_type:ty [$must_arg:ty, $must_into:expr],)*
        } optional {
            $($(#[doc = $may_doc:literal])+ $(#[serde(rename = $name:literal)])?
              $may:ident: $may_type:ty [$may_arg:ty, $may_into:expr],)*
        } $(own { $($(#[$own_meta:meta])+ $own:ident: $own_type:ty,)* })?
    ) => {
        $(#[$about])*
        #[derive(Debug, Clone, PartialEq, Serialize)]
        #[non_exhaustive]
        pub struct $request {
            $($(#[doc = $must_doc])+ pub $must: $must_type,)*
            $(
                $(#[doc = $may_doc])+
                #[serde($(rename = $name,)? skip_serializing_if = "Option::is_none")]
                pub $may: Option<$may_type>,
            )*
            $($($(#[$own_meta])+ pub(crate) $own: Option<$own_type>,)*)?
        }

        impl $request {
            /// Takes the required fields; everything else has a method of its own.
            #[must_use]
            #[allow(clippy::new_without_default)] // `new` is the one way to make it, as for the other requests
            pub fn new($($must: $must_arg),*) -> Self {
                Self { $($must: $must_into($must),)* $($may: None,)* $($($own: None,)*)? }
            }

            $(
                $(#[doc = $may_doc])+
                #[must_use]
                pub fn $may(mut self, $may: $may_arg) -> Self {
                    self.$may = Some($may_into($may));
                    self
                }
            )*
        }
    };
}

macro_rules! takes_idempotency_key {
    ($($request:ident),*) => {$(
        impl $request {
            /// Sets the idempotency key of the call. A second call with the same key does nothing new and returns the
            /// answer of the first. Without it the SDK makes a random key for each call.
            #[must_use]
            pub fn idempotency_key(mut self, key: impl Into<String>) -> Self {
                self.idempotency_key = Some(key.into());
                self
            }
        }
    )*};
}

request! {
    /// A new post.
    PostCreate {
        /// The title.
        title: String [impl Into<String>, Into::into],
    } optional {
        /// The channel it goes to; needed when the key can reach several channels.
        channel_id: String [impl Into<String>, Into::into],
        /// The text under the title.
        text: String [impl Into<String>, Into::into],
        /// How loud it is.
        priority: Priority [Priority, Into::into],
        /// The main link, https only.
        url: String [impl Into<String>, Into::into],
        /// Up to 5 more links.
        links: Vec<PostLinkInput> [impl IntoIterator<Item = PostLinkInput>, Vec::from_iter],
        /// A label of your own, such as `deploy.finished`.
        event: String [impl Into<String>, Into::into],
        /// Up to 5 short labels.
        tags: Vec<String> [impl IntoIterator<Item = impl Into<String>>, texts],
        /// Its meaning, shown as a color.
        tone: Tone [Tone, Into::into],
        /// A later post with the same key updates this one.
        collapse_key: String [impl Into<String>, Into::into],
        /// How long the push may still be delivered, in seconds.
        expires_in: i64 [i64, Into::into],
        /// A text, or a value that is sent as JSON. Bytes would be sent as a list of numbers: make a text of them first,
        /// with [`String::from_utf8_lossy`].
        body: Value [impl Into<Value>, Into::into],
        /// What the body is. Left out, the API works it out from the body.
        body_type: BodyType [BodyType, Into::into],
        /// The language of the code, only with [`BodyType::Code`].
        language: String [impl Into<String>, Into::into],
    } own {
        #[serde(skip)]
        idempotency_key: String,
    }
}

request! {
    /// A link of a new post.
    PostLinkInput {
        /// The address it opens, https only.
        url: String [impl Into<String>, Into::into],
    } optional {
        /// The text to show.
        label: String [impl Into<String>, Into::into],
        /// `link` or `attachment`.
        kind: String [impl Into<String>, Into::into],
        /// The name to show, only for an attachment.
        file_name: String [impl Into<String>, Into::into],
    }
}

request! {
    /// A new ask.
    AskCreate {
        /// The title.
        title: String [impl Into<String>, Into::into],
        /// What it asks, 1 to 4 questions.
        questions: Vec<AskQuestion> [impl IntoIterator<Item = AskQuestion>, Vec::from_iter],
    } optional {
        /// The channel it goes to; needed when the key can reach several channels.
        channel_id: String [impl Into<String>, Into::into],
        /// The text under the title.
        text: String [impl Into<String>, Into::into],
        /// How loud it is.
        priority: Priority [Priority, Into::into],
        /// What it is about, such as `deploy`.
        kind: String [impl Into<String>, Into::into],
        /// Exactly what a yes starts; see [`Ask::approved_for`](crate::Ask::approved_for). Beepy writes the `text` of
        /// such an ask itself.
        details: AskDetailsInput [AskDetailsInput, Into::into],
        /// How long it can be answered, in seconds.
        expires_in: i64 [i64, Into::into],
        /// Your own ID, returned as it is.
        #[serde(rename = "ref")]
        ref_: String [impl Into<String>, Into::into],
        /// Your own data, returned as it is.
        metadata: Map<String, Value> [Map<String, Value>, Into::into],
        /// A webhook endpoint of the web dashboard that hears about this ask.
        callback_endpoint_id: String [impl Into<String>, Into::into],
        /// How the API answers in place of a person, only for a test key.
        test_outcome: TestOutcome [TestOutcome, Into::into],
        /// The main link, https only.
        url: String [impl Into<String>, Into::into],
        /// A label of your own, such as `deploy.finished`.
        event: String [impl Into<String>, Into::into],
        /// Up to 5 short labels.
        tags: Vec<String> [impl IntoIterator<Item = impl Into<String>>, texts],
        /// Its meaning, shown as a color.
        tone: Tone [Tone, Into::into],
        /// A text, or a value that is sent as JSON. Bytes would be sent as a list of numbers: make a text of them first,
        /// with [`String::from_utf8_lossy`].
        body: Value [impl Into<Value>, Into::into],
        /// What the body is. Left out, the API works it out from the body.
        body_type: BodyType [BodyType, Into::into],
        /// The language of the code, only with [`BodyType::Code`].
        language: String [impl Into<String>, Into::into],
    } own {
        #[serde(skip)]
        idempotency_key: String,
    }
}

request! {
    /// What a new ask shows of the thing that a yes starts.
    ///
    /// `about`, `where_`, `changes` and `checks` are one line each. An empty one, a space at an end, or a character
    /// nobody sees is an error, because the API would take it out.
    AskDetailsInput {
        /// The command, commit, query or payment, letter for letter. Put `…` in the place of each secret in it, and count
        /// them in `hidden_parts`.
        runs: String [impl Into<String>, Into::into],
    } optional {
        /// What `runs` is, such as `command`.
        runs_kind: String [impl Into<String>, Into::into],
        /// A line that explains it.
        about: String [impl Into<String>, Into::into],
        /// The place it runs in.
        #[serde(rename = "where")]
        where_: String [impl Into<String>, Into::into],
        /// What it changes.
        changes: String [impl Into<String>, Into::into],
        /// What was checked before.
        checks: String [impl Into<String>, Into::into],
        /// It cannot be undone.
        permanent: bool [bool, Into::into],
        /// Your promise to start only what `runs` and `where_` show, once. Beepy cannot check it.
        tied: bool [bool, Into::into],
        /// How many secrets stand as `…` in `runs`.
        hidden_parts: i64 [i64, Into::into],
        /// The ID of the older ask that this one replaces.
        replaces: String [impl Into<String>, Into::into],
    }
}

request! {
    /// How the API answers an ask of a test key in place of a person.
    TestOutcome {
    } optional {
        /// `answered` or `expired`.
        status: String [impl Into<String>, Into::into],
        /// The answers, by the `key` of each question.
        answers: BTreeMap<String, AnswerValue> [impl IntoIterator<Item = (impl Into<String>, AnswerValue)>, entries],
        /// After how many seconds.
        after_s: i64 [i64, Into::into],
    }
}

request! {
    /// A new run.
    RunStart {
        /// Your own ID of the run, such as `backup:2026-12-22`.
        run_key: String [impl Into<String>, Into::into],
        /// The title.
        title: String [impl Into<String>, Into::into],
    } optional {
        /// The channel it goes to; needed when the key can reach several channels.
        channel_id: String [impl Into<String>, Into::into],
        /// The text under the title.
        text: String [impl Into<String>, Into::into],
        /// The main link, https only.
        url: String [impl Into<String>, Into::into],
        /// How loud it is.
        priority: Priority [Priority, Into::into],
        /// How many steps there are.
        step_count: i64 [i64, Into::into],
        /// What the first step is called.
        step_label: String [impl Into<String>, Into::into],
    } own {
        #[serde(skip)]
        idempotency_key: String,
    }
}

request! {
    /// The progress of a run.
    RunUpdate {
    } optional {
        /// The step it is at.
        step_index: i64 [i64, Into::into],
        /// How many steps there are.
        step_count: i64 [i64, Into::into],
        /// What the step is called.
        step_label: String [impl Into<String>, Into::into],
        /// The text under the title.
        text: String [impl Into<String>, Into::into],
        /// From 0 to 100.
        progress: i64 [i64, Into::into],
    }
}

request! {
    /// The end of a run.
    RunEnd {
        /// How it ended.
        result: RunResult [RunResult, Into::into],
    } optional {
        /// The text of its end.
        text: String [impl Into<String>, Into::into],
        /// The main link, https only.
        url: String [impl Into<String>, Into::into],
        /// A text, or a value that is sent as JSON. Bytes would be sent as a list of numbers: make a text of them first,
        /// with [`String::from_utf8_lossy`].
        body: Value [impl Into<Value>, Into::into],
        /// What the body is. Left out, the API works it out from the body.
        body_type: BodyType [BodyType, Into::into],
        /// The language of the code, only with [`BodyType::Code`].
        language: String [impl Into<String>, Into::into],
    } own {
        #[serde(skip)]
        idempotency_key: String,
    }
}

request! {
    /// The filters of [`Posts::list`](crate::resources::Posts::list).
    PostListParams {
    } optional {
        /// Only posts of this channel.
        channel_id: String [impl Into<String>, Into::into],
        /// Only posts with this status.
        status: PostStatus [PostStatus, Into::into],
        /// `self`: only what this key sent.
        sender: String [impl Into<String>, Into::into],
        /// Only posts with this key.
        collapse_key: String [impl Into<String>, Into::into],
        /// Only posts that have every one of these tags.
        tag: Vec<String> [impl IntoIterator<Item = impl Into<String>>, texts],
        /// Only posts with this tone.
        tone: Tone [Tone, Into::into],
        /// How many on a page.
        limit: i64 [i64, Into::into],
        /// The `next_cursor` of the page before.
        cursor: String [impl Into<String>, Into::into],
    }
}

request! {
    /// The filters of [`Asks::list`](crate::resources::Asks::list).
    AskListParams {
    } optional {
        /// Only asks with this ID of your own.
        #[serde(rename = "ref")]
        ref_: String [impl Into<String>, Into::into],
        /// Only asks with this status.
        status: AskStatus [AskStatus, Into::into],
        /// Only asks of this channel.
        channel_id: String [impl Into<String>, Into::into],
        /// How many on a page.
        limit: i64 [i64, Into::into],
        /// The `next_cursor` of the page before.
        cursor: String [impl Into<String>, Into::into],
    }
}

request! {
    /// The filters of [`Channels::list`](crate::resources::Channels::list).
    ChannelListParams {
    } optional {
        /// Only channels of this type.
        #[serde(rename = "type")]
        type_: ChannelType [ChannelType, Into::into],
        /// How many on a page.
        limit: i64 [i64, Into::into],
        /// The `next_cursor` of the page before.
        cursor: String [impl Into<String>, Into::into],
    }
}

takes_idempotency_key!(PostCreate, AskCreate, RunStart, RunEnd);

/// What [`Beepy::request`](crate::Beepy::request) sends besides the method and the path.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RawRequest {
    /// The query, not encoded. A name may be there more than once.
    pub query: Vec<(String, String)>,
    /// The body. Null means none.
    pub json: Value,
    /// Sent as it is. Without it no key is sent, and only a `GET` or `DELETE` is tried again.
    pub idempotency_key: Option<String>,
}

impl RawRequest {
    /// A request without a query, a body and an idempotency key.
    #[must_use]
    #[allow(clippy::new_without_default)] // `new` is the one way to make it, as for the other requests
    pub fn new() -> Self {
        Self { query: Vec::new(), json: Value::Null, idempotency_key: None }
    }

    /// Sets the query, not encoded. A name may be there more than once.
    #[must_use]
    pub fn query(mut self, query: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>) -> Self {
        self.query = query.into_iter().map(|(name, value)| (name.into(), value.into())).collect();
        self
    }

    /// Sets the body. Null means none.
    #[must_use]
    pub fn json(mut self, json: impl Into<Value>) -> Self {
        self.json = json.into();
        self
    }

    /// Sets the idempotency key. With it, any method is tried again when another try can help.
    #[must_use]
    pub fn idempotency_key(mut self, key: impl Into<String>) -> Self {
        self.idempotency_key = Some(key.into());
        self
    }
}

/// The options of a whole wait for an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct WaitOptions {
    /// The time limit of the whole wait. The default is 10 minutes.
    pub timeout: Option<Duration>,
}

impl WaitOptions {
    /// The default options.
    #[must_use]
    #[allow(clippy::new_without_default)] // `new` is the one way to make it, as for the requests
    pub fn new() -> Self {
        Self { timeout: None }
    }

    /// The time limit of the whole wait. The default is 10 minutes.
    #[must_use]
    pub fn timeout(mut self, limit: Duration) -> Self {
        self.timeout = Some(limit);
        self
    }
}

fn texts(items: impl IntoIterator<Item = impl Into<String>>) -> Vec<String> {
    items.into_iter().map(Into::into).collect()
}

fn entries(items: impl IntoIterator<Item = (impl Into<String>, AnswerValue)>) -> BTreeMap<String, AnswerValue> {
    items.into_iter().map(|(key, answer)| (key.into(), answer)).collect()
}
