// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! The wait for an answer.

use std::time::Duration;

use reqwest::Method;

use crate::client::Core;
use crate::error::REDIRECT;
use crate::http::{Call, in_path};
use crate::{Ask, AskStatus, Error, WaitEnd, WaitOptions, WaitResult};

const DEFAULT_WAIT_TIMEOUT: Duration = Duration::from_mins(10);
/// The time limit of one wait call, which the API holds open for a while.
pub(crate) const WAIT_CALL_TIMEOUT: Duration = Duration::from_secs(35);
/// The time limit of the one read after the deadline, so that a wait does not end long after its limit.
const LAST_READ_TIMEOUT: Duration = Duration::from_secs(10);
/// When the API does not say how long.
const PAUSE_WHEN_PENDING: Duration = Duration::from_secs(1);
const PAUSE_WHEN_BUSY: Duration = Duration::from_secs(5);

pub(crate) fn wait_limit(options: &WaitOptions) -> Result<Duration, Error> {
    match options.timeout.unwrap_or(DEFAULT_WAIT_TIMEOUT) {
        Duration::ZERO => Err(Error::config("timeout: the time limit of the wait must be above 0")),
        limit => Ok(limit),
    }
}

impl Core {
    pub(crate) async fn wait_for_answer(&self, ask_id: &str, limit: Duration) -> Result<WaitResult, Error> {
        let deadline = self.clock.now().saturating_add(limit);
        loop {
            let left = deadline.saturating_sub(self.clock.now());
            if left.is_zero() {
                break;
            }
            let pause = match self.wait_once(ask_id, left.min(WAIT_CALL_TIMEOUT)).await {
                Ok(ask) if ask.status != AskStatus::Pending => return Ok(ended(ask)),
                Ok(ask) => pause_of(&ask),
                Err(error) if is_busy(&error) => PAUSE_WHEN_BUSY,
                Err(error) => return Err(error),
            };
            let pause = pause.min(deadline.saturating_sub(self.clock.now()));
            if !pause.is_zero() {
                self.clock.sleep(pause).await;
            }
        }
        let last = Call::new(Method::GET, ask_path(ask_id, "")?).once_within(self.timeout.min(LAST_READ_TIMEOUT));
        self.send(last).await?.ask(ask_id).map(ended)
    }

    /// One wait call, never tried again by itself.
    pub(crate) async fn wait_once(&self, ask_id: &str, limit: Duration) -> Result<Ask, Error> {
        let answer = self.send(Call::new(Method::GET, ask_path(ask_id, "/wait")?).once_within(limit)).await?;
        let retry_after_s = answer.retry_after_s().filter(|&seconds| seconds > 0);
        let mut ask = answer.ask(ask_id)?;
        ask.retry_after_s = ask.retry_after_s.or(retry_after_s);
        Ok(ask)
    }
}

pub(crate) fn ask_path(ask_id: &str, after: &str) -> Result<String, Error> {
    in_path("/v1/asks/", "ask_id", ask_id, after)
}

/// What a wait returns for an ask that is its last word.
pub(crate) fn ended(ask: Ask) -> WaitResult {
    let end = match &ask.status {
        AskStatus::Pending => WaitEnd::Open,
        status => WaitEnd::from(status.as_str()),
    };
    WaitResult { replayed: ask.replayed, ask, end }
}

fn pause_of(ask: &Ask) -> Duration {
    match ask.retry_after_s.map(u64::try_from) {
        Some(Ok(seconds)) if seconds > 0 => Duration::from_secs(seconds),
        _ => PAUSE_WHEN_PENDING,
    }
}

/// Whether a failed wait call means only that the API has no room or no connection now.
fn is_busy(error: &Error) -> bool {
    match error {
        Error::Network(error) => error.reason != REDIRECT,
        Error::Api(error) => matches!(error.status, 429 | 500..=599),
        _ => false,
    }
}
