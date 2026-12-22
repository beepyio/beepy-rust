// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::sync::Arc;

use reqwest::Method;

use crate::client::Core;
use crate::http::{Call, in_path};
use crate::{Channel, ChannelListParams, Error, Page};

/// Reads channels. [`Beepy::channels`](crate::Beepy::channels) gives it.
#[derive(Debug, Clone)]
pub struct Channels {
    pub(crate) core: Arc<Core>,
}

impl Channels {
    /// Reads one page of the channels the API key can reach.
    ///
    /// # Errors
    /// [`Error::Api`] or [`Error::Network`].
    pub async fn list(&self, params: ChannelListParams) -> Result<Page<Channel>, Error> {
        self.core.send(Call::new(Method::GET, "/v1/channels").query(&params)?).await?.object()
    }

    /// Reads a channel.
    ///
    /// # Errors
    /// [`Error::Config`] for an ID that is empty, `.` or `..`, [`Error::Api`] or [`Error::Network`].
    pub async fn get(&self, channel_id: &str) -> Result<Channel, Error> {
        self.core.send(Call::new(Method::GET, in_path("/v1/channels/", "channel_id", channel_id, "")?)).await?.object()
    }
}
