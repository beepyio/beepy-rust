// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::time::Duration;

use beepy::{AskCreate, Beepy, Error, PostCreate, RawRequest, RunEnd, RunResult, RunStart, RunUpdate, WaitOptions};

use crate::support::{KEY, Server, is_child_with, ok};

fn config_error<T: std::fmt::Debug>(result: Result<T, Error>) -> String {
    match result {
        Err(Error::Config(error)) => error.to_string(),
        other => panic!("no config error: {other:?}"),
    }
}

#[test]
fn no_printed_form_holds_the_key() {
    let builder = Beepy::builder(KEY).base_url("https://someone:a-password@api.example.invalid");
    let printed = format!("{builder:?} {builder:#?}");
    assert!(!printed.contains(KEY) && !printed.contains("a-password"), "{printed}");

    let beepy = Beepy::new(KEY).unwrap();
    let printed = format!(
        "{beepy:?} {beepy:#?} {:?} {:?} {:?} {:?} {:?}",
        beepy.key(),
        beepy.posts(),
        beepy.asks(),
        beepy.runs(),
        beepy.channels()
    );
    assert!(!printed.contains(KEY) && printed.contains("https://api.beepy.io"), "{printed}");
}

#[test]
fn no_error_quotes_a_key_or_an_address() {
    for key in ["", " \n", "bpy_secret part", "bpy_secret\u{e9}", "bpy_secret\u{0}"] {
        let message = config_error(Beepy::new(key));
        assert!(!message.contains("secret"), "{message}");
    }
    for address in [
        "",
        "api.example.invalid",
        "ftp://secret.example.invalid",
        "http://secret.example.invalid",
        "http://127.0.0.1.secret.example.invalid",
        "http://localhost.secret.example.invalid",
        "https://secret@api.example.invalid",
        "https://:secret@api.example.invalid",
        "http://127.0.0.1@secret.example.invalid",
        "https://api.example.invalid?secret",
        "https://api.example.invalid/#",
        "https://api.example.invalid?",
        "https://",
    ] {
        let message = config_error(Beepy::builder(KEY).base_url(address).build());
        assert!(message.starts_with("base_url: ") && !message.contains("secret"), "{address}: {message}");
    }
    for address in ["http://localhost:1", "http://LOCALHOST:1/", "http://[::1]:1", "https://api.example.invalid/a//"] {
        assert!(Beepy::builder(KEY).base_url(address).build().is_ok(), "{address}");
    }
}

#[test]
fn no_error_about_an_option_quotes_a_good_key() {
    let builder = || Beepy::builder(KEY);
    for builder in [
        builder().timeout(Duration::ZERO),
        builder().user_agent("my-app\n"),
        builder().base_url("http://api.example.invalid"),
        builder().base_url(KEY),
        builder().base_url(&format!("https://{KEY}@api.example.invalid")),
        builder().user_agent(&format!("{KEY}\n")),
    ] {
        let error = builder.build().unwrap_err();
        assert!(matches!(error, Error::Config(_)));
        assert!(!format!("{error:?} {error:#?} {error}").contains(KEY), "{error:?}");
    }
}

#[test]
fn options_a_request_cannot_use_are_refused() {
    config_error(Beepy::builder(KEY).timeout(Duration::ZERO).build());
    for product in [" ", "my-app\r\nx-other: 1", "my-app\t1", "my-app\u{7f}"] {
        config_error(Beepy::builder(KEY).user_agent(product).build());
    }
    for product in ["", "my-app/1.0"] {
        assert!(Beepy::builder(KEY).user_agent(product).max_tries(0).timeout(Duration::MAX).build().is_ok());
    }
}

#[tokio::test]
async fn a_wrong_argument_sends_nothing() {
    let server = Server::start(ok("{}"), Duration::ZERO).await;
    let beepy = Beepy::builder(KEY).base_url(&server.url()).build().unwrap();
    for id in ["", ".", ".."] {
        config_error(beepy.posts().get(id).await);
        config_error(beepy.posts().resolve(id).await);
        config_error(beepy.posts().retract(id).await);
        config_error(beepy.asks().get(id).await);
        config_error(beepy.asks().cancel(id).await);
        config_error(beepy.asks().wait_for_answer(id, WaitOptions::new()).await);
        config_error(beepy.asks().wait(id).await);
        config_error(beepy.runs().get(id).await);
        config_error(beepy.runs().update(id, RunUpdate::new()).await);
        config_error(beepy.runs().end(id, RunEnd::new(RunResult::Succeeded)).await);
        config_error(beepy.runs().heartbeat(id).await);
        config_error(beepy.channels().get(id).await);
    }
    for key in ["", " ", "a\nb", "a\u{7f}"] {
        config_error(beepy.posts().create(PostCreate::new("x").idempotency_key(key)).await);
        config_error(beepy.asks().create(AskCreate::new("x", []).idempotency_key(key)).await);
        config_error(beepy.runs().start(RunStart::new("r", "x").idempotency_key(key)).await);
        config_error(beepy.runs().end("r", RunEnd::new(RunResult::Failed).idempotency_key(key)).await);
        config_error(beepy.request("POST", "/v1/posts", RawRequest::new().idempotency_key(key)).await);
    }
    config_error(beepy.request("get", "/v1/key", RawRequest::new()).await);
    config_error(beepy.request("GET", "/v1/../key", RawRequest::new()).await);
    assert_eq!(server.heard(), Vec::<String>::new());
}

#[test]
fn the_environment_gives_the_key_and_the_address() {
    let variables = [("BEEPY_API_KEY", " bpy_test_example_key\n"), ("BEEPY_API_URL", "http://127.0.0.1:9/")];
    if is_child_with("client::the_environment_gives_the_key_and_the_address", &variables) {
        let beepy = Beepy::from_env().unwrap();
        assert!(format!("{beepy:?}").contains("\"http://127.0.0.1:9\""));
        // Nothing but `from_env` reads it.
        assert!(format!("{:?}", Beepy::new(KEY).unwrap()).contains("https://api.beepy.io"));
    }
}

#[test]
fn an_empty_address_in_the_environment_is_none() {
    let variables = [("BEEPY_API_KEY", KEY), ("BEEPY_API_URL", "")];
    if is_child_with("client::an_empty_address_in_the_environment_is_none", &variables) {
        assert!(format!("{:?}", Beepy::from_env().unwrap()).contains("https://api.beepy.io"));
    }
}

#[test]
fn a_missing_key_in_the_environment_is_named() {
    if is_child_with("client::a_missing_key_in_the_environment_is_named", &[("BEEPY_API_KEY", " ")]) {
        assert!(config_error(Beepy::from_env()).contains("BEEPY_API_KEY"));
    }
}
