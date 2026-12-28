// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! Sends posts and asks to the Beepy mobile app and reports the progress of runs.
//!
//! Make a [`Beepy`] with [`Beepy::new`] or [`Beepy::from_env`] and keep it: it may be shared between threads and tasks,
//! a clone is cheap, and it needs no closing. Every call is `async` and runs on Tokio, with its time and its I/O
//! enabled. A call is tried again when another try can help, always with the same idempotency key. Dropping the future
//! of a call stops it at once, but what it sent before may have reached the API.
//!
//! Use one Tokio runtime for all threads, or make a client for each runtime; a clone is still the same client. An open
//! connection belongs to the runtime that opened it, and a call from another runtime can wait on it until its time limit.
//!
//! A failed call returns an [`Error`]:
//!
//! - [`Error::Api`]: the API answered with an error. Its `code` says which.
//! - [`Error::Details`]: an ask does not show the details that were sent, and was canceled.
//! - [`Error::Network`]: there was no HTTP answer.
//! - [`Error::Config`]: an option or an argument is wrong; nothing was sent.
//! - [`Error::Webhook`]: the check of a webhook event failed.
//!
//! The feature `testing` adds the module `testing`: a fake for the tests of your own code, with no network and no API key.
//!
//! The SDK writes no log. [`BeepyBuilder::on_retry`] is the way to see a retry.

mod client;
mod details;
mod error;
mod http;
#[cfg(beepy_kit)]
#[doc(hidden)]
pub mod kit;
mod lists;
mod models;
mod params;
mod read;
pub mod resources;
mod retry;
#[cfg(feature = "testing")]
pub mod testing;
mod time;
mod wait;
mod webhook;

pub use client::{Beepy, BeepyBuilder};
pub use error::{ApiError, ConfigError, DetailsError, Error, NetworkError, WebhookError};
pub use lists::{AskStatus, BodyType, ChannelType, KeyMode, PostStatus, Priority, RunResult, RunStatus, Tone, WaitEnd};
pub use models::{
    AnswerValue, Ask, AskAnswer, AskChange, AskDetails, AskEscalation, AskOption, AskQuestion, BodySummary, Channel,
    FieldError, IgnoredTag, KeyApp, KeyChannel, KeyInfo, KeyMaker, KeyReachedChannel, KeyWorkspace, Page, Pause,
    PersonName, Post, PostLink, PostWriteResult, Problem, RawResponse, Run, Sender, UsageLine, WaitResult,
};
pub use params::{
    AskCreate, AskDetailsInput, AskListParams, ChannelListParams, PostCreate, PostLinkInput, PostListParams,
    RawRequest, RunEnd, RunStart, RunUpdate, TestOutcome, WaitOptions,
};
pub use webhook::{Webhook, WebhookEvent, WebhookHeaders};
