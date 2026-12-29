<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/beepyio/beepy-rust/main/.github/assets/beepy-rust-banner-dark.svg">
    <img alt="beepy. and the Rust logo, then the command cargo add beepy" src="https://raw.githubusercontent.com/beepyio/beepy-rust/main/.github/assets/beepy-rust-banner-light.svg" width="560">
  </picture>
</p>

<p align="center">
  <strong>Get a ping on your phone when your Rust service needs you.</strong><br>
  Send posts and asks to yourself and your team in the Beepy mobile app.
</p>

<p align="center">
  <a href="https://crates.io/crates/beepy"><img alt="crates.io version" src="https://img.shields.io/crates/v/beepy?label=crates.io&color=264D83&style=flat-square&labelColor=13253D"></a>
  <a href="https://github.com/beepyio/beepy-rust/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/beepyio/beepy-rust/actions/workflows/ci.yml/badge.svg?branch=main"></a>
  <a href="https://github.com/beepyio/beepy-rust/blob/main/LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-545B65?style=flat-square&labelColor=13253D"></a>
</p>

<p align="center">
  <a href="https://docs.beepy.io/sdks/rust">Docs</a> ·
  <a href="https://docs.beepy.io/api">API reference</a> ·
  <a href="https://app.beepy.io">Web dashboard</a> ·
  <a href="https://beepy.io/support">Support</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/beepyio/beepy-rust/main/.github/assets/beepy-sdk-ask-story-dark.png">
    <img alt="An ask in Beepy: Ship v2.4.1 to production? Approve: approved by Dana Whitfield after 42s, the deploy runs. Deny: denied by Dana Whitfield after 1m 5s, nothing is deployed." src="https://raw.githubusercontent.com/beepyio/beepy-rust/main/.github/assets/beepy-sdk-ask-story-light.png" width="584">
  </picture>
</p>

## Install

```sh
cargo add beepy
cargo add tokio --features macros,rt-multi-thread
```

You need Rust 1.96 or newer and the **Beepy mobile app** on your phone ([App Store](https://apps.apple.com/app/beepy/id6846029689) · [Google Play](https://play.google.com/store/apps/details?id=io.beepy.app)). The SDK is async and runs on Tokio.

## API key

Make a key in the [web dashboard](https://app.beepy.io), in the channel's settings under **Credentials**. Keep it in the environment variable `BEEPY_API_KEY`, never in code. To send an ask and wait for its answer, the key needs the permissions `asks:write` and `own:read`.

```rust
use beepy::{AskCreate, AskDetailsInput, AskOption, AskQuestion, Beepy, Error, PostCreate, RunEnd, RunResult, RunStart, RunUpdate, WaitOptions, Webhook, WebhookHeaders};
use std::time::Duration;

let beepy = Beepy::from_env()?;
```

The examples stand inside an async function that returns a `Result`, such as `#[tokio::main] async fn main() -> Result<(), Box<dyn std::error::Error>>`.

## First post

```rust
let post = beepy.posts().create(PostCreate::new("Deploy finished").text("api v2.4.1 is live")).await?;
```

It reaches your Beepy workspace, not your own app's users. To reach your app's own users, with their consent, there is [Beepy Connect](https://docs.beepy.io/connect). A key for several channels and no default channel also needs `.channel_id(…)`.

## Ask and wait for the answer

```rust
let ask = AskCreate::new("Ship v2.4.1 to production?", vec![AskQuestion::new("confirm")
    .option(AskOption::new("approve", "Approve").recommended(true))
    .option(AskOption::new("deny", "Deny"))])
    .kind("deploy")
    .expires_in(600);
let result = beepy.asks().create_and_wait(ask, WaitOptions::new().timeout(Duration::from_secs(600))).await?;
if result.approved() { /* deploy */ }
```

Asks need a paid plan (Pro or higher).

`approved()` is true only for **Approve**. Deny, no answer, an expired or canceled ask: all false. A stand-in's answer and a test key's answer count too: check `answered_as` and `source` in `result.ask.answer` when they must not. An idempotency key of your own belongs to one ask: a used one returns the old ask with its old answer.

### Show exactly what a yes starts

With `details` the ask shows what will run, letter for letter, and where. `approved_for` is true only for a yes to exactly that:

```rust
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
```

- **Compare with what you are about to start**, right before you start it, not with what the ask holds. When the command has changed since, ask again, with the ID of the old ask in `.replaces(…)`. The old ask then has `changed`, and `approved_for` is false for it.
- **Every doubt is a no:** an ask without `details`, one more space, a `where_` that only one side names. `None` means no place.
- **`.tied(true)` is your promise** that you start only what `runs` and `where_` show, once. Beepy cannot check it, and the SDK does not know whether a yes was used before.
- **Hide secrets yourself:** put `…` in the place of each and count them in `hidden_parts`, then compare with that same text. Never hide what a shell acts on. Beepy refuses the keys it recognizes, but no filter finds every secret.
- `text` cannot be sent with `details`: Beepy writes it, for apps that do not show the details yet.

When Beepy does not show exactly the `details` you sent, for example an API that does not know them yet, `create` and `create_and_wait` cancel the ask and return a `beepy::Error::Details` (code `details_not_shown`). Its `ask` is the ask after the cancel; if that is still pending, the cancel failed and the ask may be open in Beepy.

## Report a run

Report a job's progress, from start to end. Like asks, runs need a paid plan (Pro or higher). Use the run's ID, as here: a key for several channels cannot use the `run_key` in its place.

```rust
let run = beepy.runs().start(RunStart::new("backup:2026-12-22", "Nightly backup").step_count(3)).await?;
beepy.runs().update(&run.id, RunUpdate::new().step_index(2).step_label("Upload")).await?;
beepy.runs().end(&run.id, RunEnd::new(RunResult::Succeeded)).await?;
```

## Check a webhook signature

Beepy signs every webhook event. Check the raw body before you parse it. An event can arrive more than once: skip a `webhook-id` you have already handled.

```rust
let event = Webhook::new(&secret)?.verify(&raw_body, &WebhookHeaders { id, timestamp, signature })?;
```

`id`, `timestamp` and `signature` are the headers `webhook-id`, `webhook-timestamp` and `webhook-signature`, each a `String`.

## Errors and retries

Calls are tried up to 3 times with the same idempotency key when another try can help. A quota and other `4xx` errors come back at once. When the API sends no response, as after a timeout, the error is `beepy::Error::Network`.

```rust
match beepy.posts().create(PostCreate::new("Deploy finished")).await {
    Ok(post) => println!("{}", post.id),
    Err(beepy::Error::Api(error)) if error.code == "validation_failed" => eprintln!("{:?}", error.problem),
    Err(error) => return Err(error.into()),
}
```

## Test your code

Test your code with no network, no API key and no real wait. Give it `fake.client()` and say what the person answers. This example is a file in `tests/`, with the first `use` line of this page on top: only tests have `beepy::testing`.

```rust
use beepy::testing::FakeBeepy;  // beepy = { version = "0.2", features = ["testing"] } in [dev-dependencies]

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
```

An ask without an answer in the script fails the test. A line of the script that no ask took is not reported, so check `fake.sent_asks()` too. There are also `expire()`, `no_answer()`, `fail(status, code)` and `no_network()`.

To try the real API, use a test key (`bpy_test_…`) with `test_outcome`.

## Versions and support

Rust 1.96 and newer. An old version is dropped only in a minor release. While the version starts with 0, a minor release may also change a name; the changelog says when.

- **Docs:** [Rust](https://docs.beepy.io/sdks/rust) · [API reference](https://docs.beepy.io/api) · [Webhooks](https://docs.beepy.io/api/webhooks)
- **Help:** [Beepy support](https://beepy.io/support) for your account or delivery; [issues](https://github.com/beepyio/beepy-rust/issues) for a bug in this SDK.
- **Security:** report problems privately, as [`SECURITY.md`](https://github.com/beepyio/beepy-rust/blob/main/SECURITY.md) describes.
- **Privacy and terms:** [Privacy Policy](https://beepy.io/privacy) · [Terms of Service](https://beepy.io/terms)
- **License:** [MIT](https://github.com/beepyio/beepy-rust/blob/main/LICENSE). The Beepy name and logos are trademarks of Joystery Ltd and are not covered by it. Rust logo by the Rust Foundation, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Beepy is not affiliated with the Rust Foundation.
