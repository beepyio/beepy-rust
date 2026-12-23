// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! Asks before a deploy and waits for the answer: `BEEPY_API_KEY=… cargo run --example ask`

use std::time::Duration;

use beepy::{AskCreate, AskOption, AskQuestion, Beepy, WaitOptions};

#[tokio::main]
#[rustfmt::skip] // the lines are those of the README
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let beepy = Beepy::from_env()?;

    let ask = AskCreate::new("Ship v2.4.1 to production?", vec![AskQuestion::new("confirm")
        .option(AskOption::new("approve", "Approve").recommended(true))
        .option(AskOption::new("deny", "Deny"))])
        .kind("deploy")
        .expires_in(600);
    let result = beepy.asks().create_and_wait(ask, WaitOptions::new().timeout(Duration::from_secs(600))).await?;
    if result.approved() { /* deploy */ }
    println!("{}", result.end.as_str());

    Ok(())
}
