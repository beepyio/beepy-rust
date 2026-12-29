// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! Shows exactly what a yes starts, and checks that the yes is for that: `BEEPY_API_KEY=… cargo run --example details`

use beepy::{AskCreate, AskDetailsInput, AskOption, AskQuestion, Beepy, WaitOptions};

#[tokio::main]
#[rustfmt::skip] // the lines are those of the README
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let beepy = Beepy::from_env()?;

    let (command, place) = ("./deploy.sh --env production", "api-prod · /srv/api");
    let question = AskQuestion::new("confirm")
        .option(AskOption::new("approve", "Approve").recommended(true))
        .option(AskOption::new("deny", "Deny"));
    let details = AskDetailsInput::new(command)
        .runs_kind("command")
        .where_(place)
        .changes("2 tables")
        .tied(true)
        .hidden_parts(0);
    let ask = AskCreate::new("Deploy to production?", vec![question]).kind("deploy").expires_in(600).details(details);

    let result = beepy.asks().create_and_wait(ask, WaitOptions::new()).await?;
    if result.approved_for(command, Some(place)) { /* start exactly this command, once */ }
    println!("{}", result.approved_for(command, Some(place)));

    Ok(())
}
