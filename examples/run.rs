// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! Reports a job from its start to its end: `BEEPY_API_KEY=… cargo run --example run`

use beepy::{Beepy, RunEnd, RunResult, RunStart, RunUpdate};

#[tokio::main]
#[rustfmt::skip] // the lines are those of the README
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let beepy = Beepy::from_env()?;

    let run = beepy.runs().start(RunStart::new("backup:2026-12-22", "Nightly backup").step_count(3)).await?;
    beepy.runs().update(&run.id, RunUpdate::new().step_index(2).step_label("Upload")).await?;
    beepy.runs().end(&run.id, RunEnd::new(RunResult::Succeeded)).await?;
    Ok(())
}
