// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::time::Duration;

use crate::client::{Core, DEFAULT_MAX_TRIES};
use crate::error::REDIRECT;
#[cfg(feature = "testing")]
use crate::http::Network;
use crate::http::{Answer, Call, Failure};
use crate::{ApiError, Error};

/// The longest wait before another try. A longer one is left to the caller.
const MAX_WAIT_S: u64 = 10;

impl Core {
    /// Makes a call, with its retries.
    pub(crate) async fn send(&self, call: Call) -> Result<Answer, Error> {
        self.send_counted(call).await.1
    }

    /// Makes a call, with its retries. It also returns the number of the last try.
    pub(crate) async fn send_counted(&self, call: Call) -> (u32, Result<Answer, Error>) {
        #[cfg(feature = "testing")]
        if let (Network::Fake(script), Ok(request)) = (&self.network, self.request(&call)) {
            script.note(&request);
        }
        let (max_tries, on_retry) =
            if call.is_own { (DEFAULT_MAX_TRIES, None) } else { (self.max_tries, self.on_retry.as_ref()) };
        let mut number = 1;
        loop {
            let Failure { error, is_final } = match self.exchange(&call).await {
                Ok(answer) => return (number, Ok(answer)),
                Err(failure) => failure,
            };
            if is_final || call.once || number >= max_tries {
                return (number, Err(error));
            }
            let Some(wait) = wait_before(number + 1, &error) else {
                return (number, Err(error));
            };
            number += 1;
            if let Some(hear) = on_retry {
                hear(&error, wait, number);
            }
            self.clock.sleep(wait).await;
        }
    }
}

/// How long to wait before the next try, or `None` when no other try can help.
fn wait_before(next_try: u32, error: &Error) -> Option<Duration> {
    match error {
        Error::Network(error) if error.reason != REDIRECT => Some(fallback_wait(next_try)),
        Error::Api(error) if is_worth_a_retry(error) => match error.retry_after_s {
            None => Some(fallback_wait(next_try)),
            Some(seconds) => u64::try_from(seconds).ok().filter(|&s| s <= MAX_WAIT_S).map(Duration::from_secs),
        },
        _ => None,
    }
}

fn is_worth_a_retry(error: &ApiError) -> bool {
    match error.status {
        429 => error.problem.is_none() || error.code == "rate_limited",
        409 => error.code == "idempotency_in_progress",
        500..=599 => error.code != "feature_paused",
        _ => false,
    }
}

/// The wait when the API names none: 1 s before the second try and 2 s before later ones, each up to a quarter longer at
/// random, so that many callers do not come back at the same moment.
fn fallback_wait(next_try: u32) -> Duration {
    let base_ms = if next_try == 2 { 1000 } else { 2000 };
    let random = getrandom::u32().unwrap_or(0); // without random numbers the plain wait is still right
    Duration::from_millis(base_ms + u64::from(random) % (base_ms / 4))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::fallback_wait;

    #[test]
    fn the_fallback_wait_is_up_to_a_quarter_longer() {
        for (next_try, least) in [(2, 1000), (3, 2000), (9, 2000)] {
            let waits: Vec<Duration> = (0..500).map(|_| fallback_wait(next_try)).collect();
            let range = Duration::from_millis(least)..Duration::from_millis(least + least / 4);
            assert!(waits.iter().all(|wait| range.contains(wait)));
            assert!(waits.iter().any(|wait| wait != &waits[0]));
        }
    }
}
