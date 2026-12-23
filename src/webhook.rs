// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! The check of a webhook event, as Standard Webhooks describes it.

use std::fmt;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use hmac::{Hmac, KeyInit, Mac};
use serde::Serialize;
use serde_json::{Map, Value};
use sha2::Sha256;

use crate::error::WebhookFault;
use crate::read;
use crate::time::WallClock;
use crate::{Ask, Error, Run};

const DEFAULT_TOLERANCE: Duration = Duration::from_mins(5);
const SECRET_PREFIX: &str = "whsec_";
const VERSION_PREFIX: &str = "v1,";
/// More digits name no time that anybody signs.
const MAX_TIMESTAMP_DIGITS: usize = 15;

/// Checks that a webhook event comes from Beepy.
///
/// Make it once with the signing secret of the endpoint and keep it: it may be shared between threads. It needs no API
/// key and sends nothing.
#[derive(Clone)]
pub struct Webhook {
    /// Holds the secret already, so no copy of its text is kept.
    signer: Hmac<Sha256>,
    tolerance: Duration,
    pub(crate) clock: WallClock,
}

impl Webhook {
    /// Takes the signing secret of the endpoint, with or without `whsec_` in front. White space at both ends is cut.
    ///
    /// # Errors
    /// [`Error::Webhook`] with the reason `bad_secret` when the secret is empty or not base64. The error does not quote
    /// it.
    pub fn new(secret: &str) -> Result<Self, Error> {
        let secret = secret.trim();
        let key = BASE64.decode(secret.strip_prefix(SECRET_PREFIX).unwrap_or(secret)).unwrap_or_default();
        if key.is_empty() {
            return Err(WebhookFault::BadSecret.into()); // an empty key would let anybody sign
        }
        let signer = Hmac::new_from_slice(&key).map_err(|_| WebhookFault::BadSecret)?;
        Ok(Self { signer, tolerance: DEFAULT_TOLERANCE, clock: WallClock::Real })
    }

    /// Sets how far the time of an event may be from the clock of this machine, earlier or later. The default is 5
    /// minutes. This check refuses an event that somebody caught and sends again later; a very long tolerance switches it
    /// off.
    ///
    /// # Errors
    /// [`Error::Config`] when it is 0.
    pub fn tolerance(mut self, tolerance: Duration) -> Result<Self, Error> {
        if tolerance.is_zero() {
            return Err(Error::config("tolerance: it must be above 0"));
        }
        self.tolerance = tolerance;
        Ok(self)
    }

    /// Checks the signature and the time of a webhook request and returns its event.
    ///
    /// The payload is the body as it was received, byte for byte: JSON that was parsed and written again does not match.
    /// An event can arrive more than once, and nothing here keeps a list: skip an `id` you have already handled.
    ///
    /// # Errors
    /// [`Error::Webhook`]; its `reason` says which check failed. Trust nothing of such a request.
    pub fn verify(&self, payload: &[u8], headers: &WebhookHeaders) -> Result<WebhookEvent, Error> {
        let WebhookHeaders { id, timestamp, signature } = headers;
        if id.is_empty() || timestamp.is_empty() || signature.is_empty() {
            return Err(WebhookFault::MissingHeader.into());
        }
        let sent_at = seconds_of(timestamp).ok_or(WebhookFault::BadTimestamp)?;
        if self.clock.now().abs_diff(sent_at) > self.tolerance {
            return Err(WebhookFault::OutOfTolerance.into());
        }
        let signer = self.signed(id, timestamp, payload);
        // While a secret is changed, the header holds a signature for the old one and one for the new one.
        let is_signed = signature
            .split(' ')
            .filter_map(|entry| BASE64.decode(entry.strip_prefix(VERSION_PREFIX)?).ok())
            .any(|signature| signer.clone().verify_slice(&signature).is_ok()); // in constant time
        if !is_signed {
            return Err(WebhookFault::NoMatchingSignature.into());
        }
        event_in(id, payload).ok_or_else(|| WebhookFault::BadPayload.into())
    }

    fn signed(&self, id: &str, timestamp: &str, payload: &[u8]) -> Hmac<Sha256> {
        let mut signer = self.signer.clone();
        for part in [id.as_bytes(), b".", timestamp.as_bytes(), b".", payload] {
            signer.update(part);
        }
        signer
    }

    /// The signature as its header carries it.
    #[cfg(feature = "testing")]
    pub(crate) fn signature(&self, id: &str, timestamp: &str, payload: &[u8]) -> String {
        let signature = self.signed(id, timestamp, payload).finalize().into_bytes();
        format!("{VERSION_PREFIX}{}", BASE64.encode(signature))
    }
}

/// Shows the tolerance only, never the secret.
impl fmt::Debug for Webhook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Webhook").field("tolerance", &self.tolerance).finish_non_exhaustive()
    }
}

/// The three headers of a webhook request that its check needs. Leave a header that is missing empty. When one came
/// more than once, take the first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookHeaders {
    /// `webhook-id`
    pub id: String,
    /// `webhook-timestamp`
    pub timestamp: String,
    /// `webhook-signature`
    pub signature: String,
}

/// A webhook event whose signature is good.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct WebhookEvent {
    /// The ID of the event, the same each time it is sent.
    pub id: String,
    /// What happened, such as `ask.answered`. New types may come at any time.
    #[serde(rename = "type")]
    pub type_: String,
    /// When it happened.
    pub timestamp: String,
    /// What the event is about, as it came.
    pub data: Map<String, Value>,
    /// The ask in `data`, if there is one. It can be any ask the endpoint hears about, so compare its `id` before its
    /// answer lets something happen.
    pub ask: Option<Ask>,
    /// The run in `data`, if there is one.
    pub run: Option<Run>,
}

/// Reads one to fifteen digits and nothing else.
fn seconds_of(timestamp: &str) -> Option<Duration> {
    let is_plain = timestamp.len() <= MAX_TIMESTAMP_DIGITS && timestamp.bytes().all(|b| b.is_ascii_digit());
    if is_plain { timestamp.parse().ok().map(Duration::from_secs) } else { None }
}

/// Reads a payload that is signed. Only a text `type` makes it an event; another field of a wrong type reads as empty.
fn event_in(id: &str, payload: &[u8]) -> Option<WebhookEvent> {
    let mut fields: Map<String, Value> = serde_json::from_slice(payload).ok()?;
    let Some(Value::String(type_)) = fields.remove("type") else {
        return None;
    };
    let timestamp = fields.remove("timestamp").and_then(read::passing_over).unwrap_or_default();
    let data: Map<String, Value> = fields.remove("data").and_then(read::passing_over).unwrap_or_default();
    let ask = data.get("ask").cloned().and_then(read::passing_over);
    let run = data.get("run").cloned().and_then(read::passing_over);
    Some(WebhookEvent { id: id.to_owned(), type_, timestamp, data, ask, run })
}
