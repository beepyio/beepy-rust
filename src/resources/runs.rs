// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::sync::Arc;

use reqwest::Method;
use serde_json::json;

use crate::client::Core;
use crate::http::{Call, in_path};
use crate::{Error, Run, RunEnd, RunStart, RunUpdate};

/// Reports the progress of runs. [`Beepy::runs`](crate::Beepy::runs) gives it.
///
/// Its methods take the ID of a run or its run key. The run key works only when the API key reaches one channel; the ID
/// that [`Runs::start`] returns always works.
#[derive(Debug, Clone)]
pub struct Runs {
    pub(crate) core: Arc<Core>,
}

impl Runs {
    /// Starts a run. When a run with the same run key is at work already, it returns that one.
    ///
    /// # Errors
    /// [`Error::Config`] for an idempotency key that a header cannot carry, [`Error::Api`] or [`Error::Network`].
    pub async fn start(&self, run: RunStart) -> Result<Run, Error> {
        let key = run.idempotency_key.as_deref();
        let answer = self.core.send(Call::new(Method::POST, "/v1/runs").json(&run)?.idempotent(key)?).await?;
        let was_there = answer.status == 200;
        Ok(Run { replayed: was_there || answer.is_replayed(key), ..answer.written(|run: &Run| &run.id)? })
    }

    /// Reads a run.
    ///
    /// # Errors
    /// [`Error::Config`] for an ID that is empty, `.` or `..`, [`Error::Api`] or [`Error::Network`].
    pub async fn get(&self, run: &str) -> Result<Run, Error> {
        self.core.send(Call::new(Method::GET, run_path(run, "")?)).await?.object()
    }

    /// Reports the progress of a run.
    ///
    /// # Errors
    /// [`Error::Config`] for an ID that is empty, `.` or `..`, [`Error::Api`] or [`Error::Network`].
    pub async fn update(&self, run: &str, update: RunUpdate) -> Result<(), Error> {
        self.core.send(Call::new(Method::PATCH, run_path(run, "")?).json(&update)?).await?.nothing(202)
    }

    /// Says that a run is still at work.
    ///
    /// # Errors
    /// [`Error::Config`] for an ID that is empty, `.` or `..`, [`Error::Api`] or [`Error::Network`].
    pub async fn heartbeat(&self, run: &str) -> Result<(), Error> {
        self.core.send(Call::new(Method::PATCH, run_path(run, "")?).json(&json!({}))?).await?.nothing(202)
    }

    /// Ends a run with its result.
    ///
    /// # Errors
    /// [`Error::Config`] for an ID that is empty, `.` or `..`, or an idempotency key that a header cannot carry,
    /// [`Error::Api`] or [`Error::Network`].
    pub async fn end(&self, run: &str, end: RunEnd) -> Result<Run, Error> {
        let key = end.idempotency_key.as_deref();
        let call = Call::new(Method::POST, run_path(run, "/end")?).json(&end)?.idempotent(key)?;
        let answer = self.core.send(call).await?;
        Ok(Run { replayed: answer.is_replayed(key), ..answer.written(|run: &Run| &run.id)? })
    }
}

fn run_path(run: &str, after: &str) -> Result<String, Error> {
    in_path("/v1/runs/", "run", run, after)
}
