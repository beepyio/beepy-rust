// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::fmt;

use crate::{Ask, Problem};

pub(crate) const TIMEOUT: &str = "timeout";
pub(crate) const REDIRECT: &str = "redirect";

/// Why a call failed.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Error {
    /// The API answered with an error.
    Api(ApiError),
    /// The ask was made but does not show the details that were sent, so the SDK has canceled it.
    Details(DetailsError),
    /// There was no HTTP answer. The request may still have reached the API.
    Network(NetworkError),
    /// An option or an argument is wrong. Nothing was sent.
    Config(ConfigError),
    /// The check of a webhook event failed.
    Webhook(WebhookError),
}

/// The API answered with an error. Its text is the `code`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ApiError {
    /// The HTTP status.
    pub status: i64,
    /// The code of the problem, or `http_` and the status when the answer holds no problem. New codes may come at any
    /// time.
    pub code: String,
    /// The whole problem, or `None` when the answer holds none. It is in a box to keep every `Result` small.
    pub problem: Option<Box<Problem>>,
    /// Names the request when you contact support.
    pub request_id: Option<String>,
    /// How many seconds the API asks to wait before another try.
    pub retry_after_s: Option<i64>,
}

/// An ask was made but does not show the details that were sent, as with an API that does not know them yet. A yes to it
/// would be a yes to something else, so the SDK has canceled it. Never act on its answer. The text is the `code`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct DetailsError {
    /// The HTTP status of the answer that made the ask.
    pub status: i64,
    /// `details_not_shown`.
    pub code: String,
    /// Names the request that made the ask when you contact support.
    pub request_id: Option<String>,
    /// The ask after the cancel. When it is still pending, the cancel failed and it may be open in Beepy. It is in a box
    /// to keep every `Result` small.
    pub ask: Box<Ask>,
}

/// There was no HTTP answer.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct NetworkError {
    /// The scheme and the host of the API address.
    pub url: String,
    /// `timeout`, `redirect`, or a short text of the platform.
    pub reason: String,
}

/// An option or an argument is wrong. Its text names the option or the argument.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ConfigError {
    message: String,
}

/// The check of a webhook event failed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct WebhookError {
    /// `missing_header`, `bad_timestamp`, `timestamp_out_of_tolerance`, `no_matching_signature`, `bad_secret` or
    /// `bad_payload`.
    pub reason: String,
}

/// The reasons of a [`WebhookError`].
#[derive(Debug, Clone, Copy)]
pub(crate) enum WebhookFault {
    MissingHeader,
    BadTimestamp,
    OutOfTolerance,
    NoMatchingSignature,
    BadSecret,
    BadPayload,
}

impl From<WebhookFault> for Error {
    fn from(fault: WebhookFault) -> Self {
        let reason = match fault {
            WebhookFault::MissingHeader => "missing_header",
            WebhookFault::BadTimestamp => "bad_timestamp",
            WebhookFault::OutOfTolerance => "timestamp_out_of_tolerance",
            WebhookFault::NoMatchingSignature => "no_matching_signature",
            WebhookFault::BadSecret => "bad_secret",
            WebhookFault::BadPayload => "bad_payload",
        };
        Self::Webhook(WebhookError { reason: reason.to_owned() })
    }
}

impl Error {
    pub(crate) fn config(message: impl Into<String>) -> Self {
        Self::Config(ConfigError { message: message.into() })
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Api(error) => error.fmt(f),
            Self::Details(error) => error.fmt(f),
            Self::Network(error) => error.fmt(f),
            Self::Config(error) => error.fmt(f),
            Self::Webhook(error) => error.fmt(f),
        }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.code)
    }
}

impl fmt::Display for DetailsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.code)
    }
}

impl fmt::Display for NetworkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no answer from {}: {}", self.url, self.reason)
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl fmt::Display for WebhookError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the webhook check failed: {}", self.reason)
    }
}

impl std::error::Error for Error {}
impl std::error::Error for ApiError {}
impl std::error::Error for DetailsError {}
impl std::error::Error for NetworkError {}
impl std::error::Error for ConfigError {}
impl std::error::Error for WebhookError {}
