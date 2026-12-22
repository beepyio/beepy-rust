// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::sync::Arc;

use reqwest::Method;

use crate::client::Core;
use crate::http::Call;
use crate::wait::{ask_path, ended, wait_limit};
use crate::{Ask, AskCreate, AskStatus, Error, WaitOptions, WaitResult};

/// Sends asks and reads their answers. [`Beepy::asks`](crate::Beepy::asks) gives it.
#[derive(Debug, Clone)]
pub struct Asks {
    pub(crate) core: Arc<Core>,
}

impl Asks {
    /// Sends an ask and returns at once, without waiting for the answer.
    ///
    /// # Errors
    /// [`Error::Config`] for an idempotency key that a header cannot carry, [`Error::Api`] or [`Error::Network`].
    pub async fn create(&self, ask: AskCreate) -> Result<Ask, Error> {
        let call = Call::new(Method::POST, "/v1/asks").json(&ask)?.idempotent(ask.idempotency_key.as_deref())?;
        let answer = self.core.send(call).await?;
        let replayed = answer.is_replayed();
        Ok(Ask { replayed, ..answer.object()? })
    }

    /// Reads an ask.
    ///
    /// # Errors
    /// [`Error::Config`] for an ID that is empty, `.` or `..`, [`Error::Api`] or [`Error::Network`].
    pub async fn get(&self, ask_id: &str) -> Result<Ask, Error> {
        self.core.send(Call::new(Method::GET, ask_path(ask_id, "")?)).await?.object()
    }

    /// Takes an ask back before it is answered.
    ///
    /// # Errors
    /// [`Error::Config`] for an ID that is empty, `.` or `..`, [`Error::Api`] or [`Error::Network`]. When the ask is
    /// already answered, the problem in the [`Error::Api`] holds it.
    pub async fn cancel(&self, ask_id: &str) -> Result<Ask, Error> {
        self.core.send(Call::new(Method::DELETE, ask_path(ask_id, "")?)).await?.object()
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
    /// Give each thing to approve an idempotency key of its own, or none: a key that was used before returns the ask of
    /// that time with its answer, so an old approval counts again.
    ///
    /// # Errors
    /// As [`Asks::create`] and [`Asks::wait_for_answer`].
    pub async fn create_and_wait(&self, ask: AskCreate, options: WaitOptions) -> Result<WaitResult, Error> {
        let limit = wait_limit(&options)?;
        let created = self.create(ask).await?;
        let replayed = created.replayed;
        let result = if created.status == AskStatus::Pending {
            self.core.wait_for_answer(&created.id, limit).await?
        } else {
            ended(created)
        };
        Ok(WaitResult { replayed, ..result })
    }
}
