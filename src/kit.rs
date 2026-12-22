// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! What the tests and the kit driver of this repository may replace. No build outside of it has this module.

use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use crate::BeepyBuilder;
use crate::time::Clock;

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

/// Lets the client trust one more certificate authority, given as DER.
pub fn with_root_certificate(mut builder: BeepyBuilder, der: &[u8]) -> BeepyBuilder {
    builder.root_certificate = reqwest::Certificate::from_der(der).ok();
    builder
}
