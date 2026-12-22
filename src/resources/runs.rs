// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::sync::Arc;

use reqwest::Method;
use serde_json::json;

use crate::client::Core;
use crate::http::{Call, in_path};
use crate::{Error, Run};

/// Reports the progress of runs. [`Beepy::runs`](crate::Beepy::runs) gives it. Its methods take the ID of a run or its
/// run key.
#[derive(Debug, Clone)]
pub struct Runs {
    pub(crate) core: Arc<Core>,
}

impl Runs {
    /// Reads a run.
    ///
    /// # Errors
    /// [`Error::Config`] for an ID that is empty, `.` or `..`, [`Error::Api`] or [`Error::Network`].
    pub async fn get(&self, run: &str) -> Result<Run, Error> {
        self.core.send(Call::new(Method::GET, run_path(run, "")?)).await?.object()
    }

    /// Says that a run is still at work.
    ///
    /// # Errors
    /// [`Error::Config`] for an ID that is empty, `.` or `..`, [`Error::Api`] or [`Error::Network`].
    pub async fn heartbeat(&self, run: &str) -> Result<(), Error> {
        self.core.send(Call::new(Method::PATCH, run_path(run, "")?).json(&json!({}))?).await?.nothing(202)
    }
}

fn run_path(run: &str, after: &str) -> Result<String, Error> {
    in_path("/v1/runs/", "run", run, after)
}
