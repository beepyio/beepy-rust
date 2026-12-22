// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! Sends a post, then another one whose errors it looks at: `BEEPY_API_KEY=… cargo run --example send`

use beepy::{Beepy, PostCreate};

#[tokio::main]
#[rustfmt::skip] // the lines are those of the README
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let beepy = Beepy::from_env()?;

    let post = beepy.posts().create(PostCreate::new("Deploy finished").text("api v2.4.1 is live")).await?;
    println!("{}", post.id);

    match beepy.posts().create(PostCreate::new("Deploy finished")).await {
        Ok(post) => println!("{}", post.id),
        Err(beepy::Error::Api(error)) if error.code == "validation_failed" => eprintln!("{:?}", error.problem),
        Err(error) => return Err(error.into()),
    }
    Ok(())
}
