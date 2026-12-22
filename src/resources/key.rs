// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::sync::Arc;

use reqwest::Method;

use crate::client::Core;
use crate::http::Call;
use crate::{Error, KeyInfo};

/// Reads and revokes the API key of the client. [`Beepy::key`](crate::Beepy::key) gives it.
#[derive(Debug, Clone)]
pub struct Key {
    pub(crate) core: Arc<Core>,
}

impl Key {
    /// Describes the API key of the client.
    ///
    /// # Errors
    /// [`Error::Api`] or [`Error::Network`].
    pub async fn get(&self) -> Result<KeyInfo, Error> {
        self.core.send(Call::new(Method::GET, "/v1/key")).await?.object()
    }

    /// Ends the API key of the client for good. Every later call with it fails.
    ///
    /// # Errors
    /// [`Error::Api`] or [`Error::Network`].
    pub async fn revoke(&self) -> Result<(), Error> {
        match self.core.send_counted(Call::new(Method::POST, "/v1/key/revoke")).await {
            // An earlier try revoked the key, and its answer was lost.
            (2.., Err(Error::Api(error))) if error.status == 401 && error.code == "invalid_api_key" => Ok(()),
            (_, result) => result?.nothing(204),
        }
    }
}
