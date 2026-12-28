// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::sync::Arc;
use std::time::Duration;

use reqwest::Method;

use crate::client::Core;
use crate::details;
use crate::http::Call;
use crate::wait::{WAIT_CALL_TIMEOUT, ask_path, ended, wait_limit};
use crate::{Ask, AskCreate, AskListParams, AskQuestion, AskStatus, Error, Page, WaitOptions, WaitResult};

/// The time limit of the cancel of an ask with other details, all its tries together.
const TAKE_BACK_TIMEOUT: Duration = Duration::from_secs(10);

/// Sends asks and reads their answers. [`Beepy::asks`](crate::Beepy::asks) gives it.
#[derive(Debug, Clone)]
pub struct Asks {
    pub(crate) core: Arc<Core>,
}

impl Asks {
    /// Sends an ask and returns at once, without waiting for the answer.
    ///
    /// With `details`, the ask must show exactly what was sent; else the SDK cancels it, which takes 10 seconds at most.
    /// Do not drop the future before: the ask would stay open.
    ///
    /// # Errors
    /// [`Error::Config`] for an idempotency key that a header cannot carry or a line of the details that the API would
    /// change, [`Error::Api`], also when another ask comes back than the one that was sent, [`Error::Details`] when it
    /// does not show the details that were sent, or [`Error::Network`].
    pub async fn create(&self, ask: AskCreate) -> Result<Ask, Error> {
        if let Some(details) = &ask.details {
            details::check(details)?;
        }
        let call = Call::new(Method::POST, "/v1/asks").json(&ask)?.idempotent(ask.idempotency_key.as_deref())?;
        let answer = self.core.send(call).await?;
        let replayed = answer.is_replayed(ask.idempotency_key.as_deref());
        let created = answer.written(|ask: &Ask| &ask.id)?;
        if !is_same_ask(&ask, &created) {
            return Err(answer.unusable());
        }
        let created = Ask { replayed, ..created };
        match &ask.details {
            Some(sent) if !created.details.as_ref().is_some_and(|shown| details::is_shown(shown, sent)) => {
                Err(answer.details_not_shown(self.take_back(created).await))
            }
            _ => Ok(created),
        }
    }

    /// Cancels a pending ask that nobody may say yes to, and returns it as it is then. It makes its tries whatever the
    /// client is set to.
    async fn take_back(&self, ask: Ask) -> Ask {
        let (AskStatus::Pending, Ok(path)) = (&ask.status, ask_path(&ask.id, "")) else {
            return ask;
        };
        let mut call = Call::new(Method::DELETE, path);
        call.is_own = true;
        let ended = match tokio::time::timeout(TAKE_BACK_TIMEOUT, self.core.send(call)).await {
            Ok(Ok(answer)) => answer.ask(&ask.id).ok(),
            Ok(Err(Error::Api(error))) => error.problem.and_then(|problem| problem.ask), // it was too late
            _ => None,
        };
        match ended {
            Some(ended) if ended.id.eq_ignore_ascii_case(&ask.id) && !ended.status.as_str().is_empty() => {
                Ask { replayed: ask.replayed, ..ended }
            }
            _ => ask,
        }
    }

    /// Reads an ask.
    ///
    /// # Errors
    /// [`Error::Config`] for an ID that is empty, `.` or `..`, [`Error::Api`] or [`Error::Network`].
    pub async fn get(&self, ask_id: &str) -> Result<Ask, Error> {
        self.core.send(Call::new(Method::GET, ask_path(ask_id, "")?)).await?.ask(ask_id)
    }

    /// Reads one page of asks.
    ///
    /// # Errors
    /// [`Error::Api`] or [`Error::Network`].
    pub async fn list(&self, params: AskListParams) -> Result<Page<Ask>, Error> {
        self.core.send(Call::new(Method::GET, "/v1/asks").query(&params)?).await?.object()
    }

    /// Takes an ask back before it is answered.
    ///
    /// # Errors
    /// [`Error::Config`] for an ID that is empty, `.` or `..`, [`Error::Api`] or [`Error::Network`]. When the ask is
    /// already answered, the problem in the [`Error::Api`] holds it.
    pub async fn cancel(&self, ask_id: &str) -> Result<Ask, Error> {
        self.core.send(Call::new(Method::DELETE, ask_path(ask_id, "")?)).await?.ask(ask_id)
    }

    /// Makes one wait call: it returns when the ask is no longer pending, or after a short time as it is then, with the
    /// seconds to wait before the next call in `retry_after_s`. It is never tried again by itself.
    /// [`Asks::wait_for_answer`] does the whole wait.
    ///
    /// # Errors
    /// [`Error::Config`] for an ID that is empty, `.` or `..`, [`Error::Api`] or [`Error::Network`].
    pub async fn wait(&self, ask_id: &str) -> Result<Ask, Error> {
        self.core.wait_once(ask_id, WAIT_CALL_TIMEOUT).await
    }

    /// Waits until an ask is answered, expired or canceled, or until the time limit of the wait passes; then `end` is
    /// [`WaitEnd::Open`](crate::WaitEnd::Open) and the ask can still be answered.
    ///
    /// # Errors
    /// [`Error::Config`] for a time limit of 0 or an ID that is empty, `.` or `..`, [`Error::Api`] or
    /// [`Error::Network`]. While the API is only busy, the wait goes on.
    pub async fn wait_for_answer(&self, ask_id: &str, options: WaitOptions) -> Result<WaitResult, Error> {
        let limit = wait_limit(&options)?;
        self.core.wait_for_answer(ask_id, limit).await
    }

    /// Sends an ask and waits for its answer, as [`Asks::create`] and [`Asks::wait_for_answer`] do.
    ///
    /// When the wait fails, the ask may still be open and somebody may still answer it, but the error does not hold its
    /// ID. Call [`Asks::create`] and then [`Asks::wait_for_answer`] to keep the ID.
    ///
    /// Give each thing to approve an idempotency key of its own, or none: a key that was used before returns the ask of
    /// that time with its answer, so an old approval counts again.
    ///
    /// # Errors
    /// As [`Asks::create`] and [`Asks::wait_for_answer`].
    pub async fn create_and_wait(&self, ask: AskCreate, options: WaitOptions) -> Result<WaitResult, Error> {
        let limit = wait_limit(&options)?;
        let created = self.create(ask).await?;
        if created.status != AskStatus::Pending {
            return Ok(ended(created));
        }
        let result = self.core.wait_for_answer(&created.id, limit).await?;
        Ok(WaitResult { replayed: created.replayed, ..result })
    }
}

/// Whether the ask that came back is the one that was sent: its title, and the keys of its questions and options in their
/// order. The answer to another ask must never count for this one.
fn is_same_ask(sent: &AskCreate, created: &Ask) -> bool {
    let has_title = compared(&created.title).next().is_some();
    has_title
        && compared(&created.title).eq(compared(&sent.title))
        && !created.questions.is_empty()
        && created.questions.iter().map(keys).eq(sent.questions.iter().map(keys))
}

/// A title without what the API may take out of it: control characters, marks of the writing direction and white space.
fn compared(title: &str) -> impl Iterator<Item = char> {
    title.chars().filter(|character| {
        !matches!(character,
            '\0'..=' '
            | '\u{7f}'..='\u{a0}'
            | '\u{2000}'..='\u{200f}'
            | '\u{2028}'..='\u{202f}'
            | '\u{205f}'..='\u{206f}'
            | '\u{3000}'
            | '\u{feff}')
    })
}

/// The key of a question and those of its options. No options and an empty list of them are the same.
fn keys(question: &AskQuestion) -> (&str, Vec<&str>) {
    (&question.key, question.options.iter().flatten().map(|option| option.key.as_str()).collect())
}
