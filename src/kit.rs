// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! What the tests and the kit driver of this repository may replace. No build outside of it has this module.

use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use crate::read;
use crate::time::{Clock, WallClock};
use crate::{Ask, BeepyBuilder, WaitEnd, WaitResult, Webhook};

/// A sleep and a clock that need no real time.
pub trait Time: Send + Sync {
    /// Moves the clock instead of waiting.
    fn sleep(&self, wait: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + '_>>;
    /// The time since any fixed moment.
    fn now(&self) -> Duration;
}

/// Gives the client another sleep and clock.
pub fn with_time(mut builder: BeepyBuilder, time: Arc<dyn Time>) -> BeepyBuilder {
    builder.clock = Clock::Kit(time);
    builder
}

/// Lets the check of webhook events read this time since 1970 as the present.
#[must_use]
pub fn webhook_at(mut webhook: Webhook, now: Duration) -> Webhook {
    webhook.clock = WallClock::Kit(now);
    webhook
}

/// Reads an ask as the answer of a call is read.
#[must_use]
pub fn ask(json: &[u8]) -> Option<Ask> {
    read::object(json)
}

/// The result of a wait that ended with this ask.
#[must_use]
pub fn wait_result(ask: Ask, end: WaitEnd) -> WaitResult {
    WaitResult { ask, end, replayed: false }
}

/// Lets the client trust one more certificate authority, given as DER.
pub fn with_root_certificate(mut builder: BeepyBuilder, der: &[u8]) -> BeepyBuilder {
    builder.root_certificate = reqwest::Certificate::from_der(der).ok();
    builder
}
