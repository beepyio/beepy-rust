// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! Answers that come whole but must not count, or must come through unchanged.

use std::time::Duration;

use beepy::{AskCreate, AskStatus, Beepy, PostCreate, WaitEnd, WaitOptions};
use serde_json::{Map, Value, json};

use crate::support::{KEY, Server, answer, api_error, ok, without_waiting};

const APPROVED: &str = r#""status":"answered","answer":{"answers":{"confirm":{"options":["approve"]}}}"#;

fn client_of(server: &Server) -> Beepy {
    without_waiting(Beepy::builder(KEY).base_url(&server.url())).build().unwrap()
}

#[tokio::test]
async fn a_call_that_returns_nothing_takes_only_its_own_status() {
    for (status, code) in [("200 OK", 200), ("201 Created", 201), ("202 Accepted", 202), ("204 No Content", 204)] {
        let body = if code == 204 { "" } else { "<html>Sign in</html>" };
        let server = Server::start(answer(status, "", body), Duration::ZERO).await;
        let beepy = client_of(&server);
        let wrong = (code, format!("http_{code}"));
        if code == 204 {
            beepy.key().revoke().await.unwrap();
            beepy.posts().retract("p").await.unwrap();
        } else {
            assert_eq!(api_error(beepy.key().revoke().await), wrong);
            assert_eq!(api_error(beepy.posts().retract("p").await), wrong);
        }
        if code == 202 {
            beepy.runs().heartbeat("r").await.unwrap();
        } else {
            assert_eq!(api_error(beepy.runs().heartbeat("r").await), wrong);
        }
        assert_eq!(server.heard().len(), 3, "{status}"); // each is final
    }
}

#[tokio::test]
async fn the_answer_of_another_ask_never_counts() {
    let not_it = (200, "http_200".to_owned());
    for id in [r#""id":"other","#, r#""id":"","#, r#""id":null,"#, ""] {
        let server = Server::start(ok(&format!("{{{id}{APPROVED}}}")), Duration::ZERO).await;
        let beepy = client_of(&server);
        assert_eq!(api_error(beepy.asks().get("a").await), not_it);
        assert_eq!(api_error(beepy.asks().cancel("a").await), not_it);
        assert_eq!(api_error(beepy.asks().wait_for_answer("a", WaitOptions::new()).await), not_it);
        assert_eq!(server.heard().len(), 3, "{id}"); // each is final
    }

    let pending = answer("201 Created", "", r#"{"id":"a","status":"pending"}"#);
    let other = ok(&format!(r#"{{"id":"b",{APPROVED}}}"#));
    let server = Server::in_turn(&[pending, other]).await;
    let result = client_of(&server).asks().create_and_wait(AskCreate::new("x", []), WaitOptions::new()).await;
    assert_eq!(api_error(result), not_it);
}

#[tokio::test]
async fn the_last_read_of_a_wait_must_be_of_the_same_ask() {
    let pending = ok(r#"{"id":"a","status":"pending","retry_after_s":60}"#);
    let options = WaitOptions::new().timeout(Duration::from_secs(5));
    let server = Server::in_turn(&[pending.clone(), ok(&format!(r#"{{"id":"b",{APPROVED}}}"#))]).await;
    let result = client_of(&server).asks().wait_for_answer("a", options.clone()).await;
    assert_eq!(api_error(result), (200, "http_200".to_owned()));

    // It is one try, and its error is the error of the wait.
    let server = Server::in_turn(&[pending, answer("503 Service Unavailable", "", "")]).await;
    let result = client_of(&server).asks().wait_for_answer("a", options).await;
    assert_eq!(api_error(result), (503, "http_503".to_owned()));
    assert_eq!(server.heard().len(), 2);
}

#[tokio::test]
async fn an_id_is_the_same_in_capitals() {
    let server = Server::start(ok(&format!(r#"{{"id":"0193F0A9-AB",{APPROVED}}}"#)), Duration::ZERO).await;
    let beepy = client_of(&server);
    assert_eq!(beepy.asks().get("0193f0a9-ab").await.unwrap().status, AskStatus::Answered);
    let result = beepy.asks().wait_for_answer("0193f0a9-ab", WaitOptions::new()).await.unwrap();
    assert_eq!(result.end, WaitEnd::Answered);
}

#[tokio::test]
async fn an_ask_made_without_an_id_is_an_error_of_the_api() {
    for id in ["", ".", ".."] {
        let body = json!({"id": id, "status": "pending"}).to_string();
        let server = Server::start(answer("201 Created", "", &body), Duration::ZERO).await;
        let result = client_of(&server).asks().create_and_wait(AskCreate::new("x", []), WaitOptions::new()).await;
        assert_eq!(api_error(result), (201, "http_201".to_owned()));
        assert_eq!(server.heard().len(), 1);
    }
}

#[tokio::test]
async fn only_a_key_of_the_caller_tells_of_an_earlier_call() {
    let body = format!(r#"{{"id":"a",{APPROVED}}}"#);
    let server = Server::start(answer("200 OK", "idempotent-replayed: true\r\n", &body), Duration::ZERO).await;
    let beepy = client_of(&server);
    let (post, ask) = (PostCreate::new("x"), AskCreate::new("x", []));
    assert!(!beepy.posts().create(post.clone()).await.unwrap().replayed);
    assert!(!beepy.asks().create(ask.clone()).await.unwrap().replayed);
    assert!(!beepy.asks().create_and_wait(ask.clone(), WaitOptions::new()).await.unwrap().replayed);
    assert!(beepy.posts().create(post.idempotency_key("k")).await.unwrap().replayed);
    let ask = ask.idempotency_key("k");
    assert!(beepy.asks().create(ask.clone()).await.unwrap().replayed);
    assert!(beepy.asks().create_and_wait(ask, WaitOptions::new()).await.unwrap().replayed);
}

#[tokio::test]
async fn large_whole_numbers_come_back_unchanged() {
    let numbers =
        r#"{"a":9223372036854775807,"b":-9223372036854775808,"c":9007199254740993,"d":[{"e":9007199254740995}]}"#;
    let server = Server::start(ok(&format!(r#"{{"id":"a","metadata":{numbers}}}"#)), Duration::ZERO).await;
    let metadata: Map<String, Value> = serde_json::from_str(numbers).unwrap();
    let ask = client_of(&server).asks().create(AskCreate::new("x", []).metadata(metadata)).await.unwrap();
    assert!(server.heard()[0].contains(numbers));
    assert_eq!(json!(ask.metadata).to_string(), numbers);
    assert_eq!(ask.metadata.unwrap()["a"].as_i64(), Some(i64::MAX));
}
