// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! Checks a webhook request: its body comes from the standard input, its three headers are the arguments.
//! `BEEPY_WEBHOOK_SECRET=… cargo run --example webhook -- <webhook-id> <webhook-timestamp> <webhook-signature>`

use std::io::Read;

use beepy::{Webhook, WebhookHeaders};

#[rustfmt::skip] // the lines are those of the README
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let secret = std::env::var("BEEPY_WEBHOOK_SECRET")?;
    let mut arguments = std::env::args().skip(1);
    let mut header = || arguments.next().unwrap_or_default(); // an empty one is a missing one
    let (id, timestamp, signature) = (header(), header(), header());
    let mut raw_body = Vec::new();
    std::io::stdin().read_to_end(&mut raw_body)?;

    let event = Webhook::new(&secret)?.verify(&raw_body, &WebhookHeaders { id, timestamp, signature })?;
    println!("{} {}", event.id, event.type_);

    Ok(())
}
