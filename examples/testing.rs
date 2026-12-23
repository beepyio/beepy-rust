// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! Code that asks before a deploy, and its tests without a network and an API key:
//! `cargo test --features testing --example testing`

#[rustfmt::skip] // the lines are those of the README
mod deploys {
    use beepy::{AskCreate, AskOption, AskQuestion, Beepy, Error, WaitOptions};
    #[cfg(test)]
    use beepy::testing::FakeBeepy;  // beepy = { version = "0.1", features = ["testing"] } in [dev-dependencies]

    pub async fn deploy(beepy: &Beepy, version: &str) -> Result<bool, Error> {
        let question = AskQuestion::new("confirm")
            .option(AskOption::new("approve", "Approve"))
            .option(AskOption::new("deny", "Deny"));
        let ask = AskCreate::new(format!("Ship {version}?"), vec![question]);
        Ok(beepy.asks().create_and_wait(ask, WaitOptions::new()).await?.approved())
    }

    #[tokio::test]
    async fn approved() {
        let fake = FakeBeepy::new();
        fake.approve();
        assert!(deploy(&fake.client(), "v2.4.1").await.unwrap());
        assert_eq!(fake.sent_asks()[0]["title"], "Ship v2.4.1?");
    }

    #[tokio::test]
    async fn denied() {
        let fake = FakeBeepy::new();
        fake.deny();
        assert!(!deploy(&fake.client(), "v2.4.1").await.unwrap());
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let is_approved = deploys::deploy(&beepy::Beepy::from_env()?, "v2.4.1").await?;
    println!("{is_approved}");
    Ok(())
}
