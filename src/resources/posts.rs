// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::sync::Arc;

use reqwest::Method;

use crate::client::Core;
use crate::http::{Call, in_path};
use crate::{Error, Page, Post, PostCreate, PostListParams, PostWriteResult};

/// Sends and reads posts. [`Beepy::posts`](crate::Beepy::posts) gives it.
#[derive(Debug, Clone)]
pub struct Posts {
    pub(crate) core: Arc<Core>,
}

impl Posts {
    /// Sends a post.
    ///
    /// # Errors
    /// [`Error::Config`] for an idempotency key that a header cannot carry, [`Error::Api`] or [`Error::Network`].
    pub async fn create(&self, post: PostCreate) -> Result<PostWriteResult, Error> {
        let call = Call::new(Method::POST, "/v1/posts").json(&post)?.idempotent(post.idempotency_key.as_deref())?;
        let answer = self.core.send(call).await?;
        let replayed = answer.is_replayed(post.idempotency_key.as_deref());
        Ok(PostWriteResult { replayed, ..answer.written(|post: &PostWriteResult| &post.id)? })
    }

    /// Reads a post.
    ///
    /// # Errors
    /// [`Error::Config`] for an ID that is empty, `.` or `..`, [`Error::Api`] or [`Error::Network`].
    pub async fn get(&self, post_id: &str) -> Result<Post, Error> {
        self.core.send(Call::new(Method::GET, post_path(post_id, "")?)).await?.object()
    }

    /// Reads one page of posts.
    ///
    /// # Errors
    /// [`Error::Api`] or [`Error::Network`].
    pub async fn list(&self, params: PostListParams) -> Result<Page<Post>, Error> {
        self.core.send(Call::new(Method::GET, "/v1/posts").query(&params)?).await?.object()
    }

    /// Closes a post as handled.
    ///
    /// # Errors
    /// [`Error::Config`] for an ID that is empty, `.` or `..`, [`Error::Api`] or [`Error::Network`].
    pub async fn resolve(&self, post_id: &str) -> Result<Post, Error> {
        self.core.send(Call::new(Method::POST, post_path(post_id, "/resolve")?)).await?.written(|post: &Post| &post.id)
    }

    /// Takes a post back.
    ///
    /// # Errors
    /// [`Error::Config`] for an ID that is empty, `.` or `..`, [`Error::Api`] or [`Error::Network`].
    pub async fn retract(&self, post_id: &str) -> Result<(), Error> {
        self.core.send(Call::new(Method::DELETE, post_path(post_id, "")?)).await?.nothing(204)
    }
}

fn post_path(post_id: &str, after: &str) -> Result<String, Error> {
    in_path("/v1/posts/", "post_id", post_id, after)
}
