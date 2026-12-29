// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! What the shared test kit cannot see of the details of an ask.

use std::time::{Duration, Instant};

use beepy::{Ask, AskDetailsInput, AskStatus, Beepy, DetailsError, Error, WaitEnd, WaitOptions, Webhook, kit};
use serde_json::{Value, json};

use crate::support::{ASK_X, KEY, Server, answer, ask_x, ok, without_waiting};
use crate::webhook::{secret, signed};

const LONG: Duration = Duration::from_secs(60);
const YES: &str = r#""status":"answered","answer":{"answers":{"confirm":{"options":["approve"]}}}"#;

fn details() -> AskDetailsInput {
    AskDetailsInput::new("./deploy.sh").where_("api-prod").tied(true)
}

/// The answer that makes the small ask, with these fields more.
fn created(fields: &str) -> String {
    answer("201 Created", "", &format!(r#"{{"id":"A",{ASK_X},{fields}}}"#))
}

fn client_of(server: &Server) -> Beepy {
    without_waiting(Beepy::builder(KEY).base_url(&server.url())).build().unwrap()
}

fn details_error<T: std::fmt::Debug>(result: Result<T, Error>) -> DetailsError {
    match result {
        Err(Error::Details(error)) => {
            assert_eq!((error.status, error.code.as_str()), (201, "details_not_shown"));
            error
        }
        other => panic!("no details error: {other:?}"),
    }
}

fn read(ask: &Value) -> Ask {
    kit::ask(ask.to_string().as_bytes()).unwrap()
}

#[tokio::test]
async fn the_cancel_of_an_ask_with_other_details_ends_after_10_seconds() {
    let one_try_takes_all = |server: &Server| Beepy::builder(KEY).base_url(&server.url());
    let several_tries_do = |server: &Server| one_try_takes_all(server).timeout(Duration::from_secs(4)).max_tries(1);
    let check = async |number: usize| {
        let server = Server::on("127.0.0.1", &[created(r#""status":"pending""#), String::new()], LONG).await;
        let builder = if number == 1 { one_try_takes_all(&server) } else { several_tries_do(&server) };
        let beepy = builder.build().unwrap();
        let start = Instant::now();
        let error = details_error(beepy.asks().create(ask_x().details(details())).await);
        let took = start.elapsed();
        assert!(took > Duration::from_secs(9) && took < Duration::from_secs(12), "{took:?}");
        assert_eq!((error.ask.id.as_str(), &error.ask.status), ("A", &AskStatus::Pending));
        assert!(server.heard()[1..].iter().all(|request| request.starts_with("DELETE /v1/asks/A ")));
        assert!(server.heard().len() > number, "{:?}", server.heard());
    };
    tokio::join!(check(1), check(2));
}

/// An idempotency key that was used before brings the old ask back, with what that one showed.
#[tokio::test]
async fn the_yes_to_an_old_ask_does_not_count() {
    let old =
        format!(r#"{{"id":"A",{ASK_X},{YES},"details":{{"runs":"./deploy.sh ","where":"api-prod","tied":true}}}}"#);
    let server = Server::start(answer("201 Created", "idempotent-replayed: true\r\n", &old), Duration::ZERO).await;
    let ask = ask_x().details(details()).idempotency_key("used");
    let error = details_error(client_of(&server).asks().create_and_wait(ask, WaitOptions::new()).await);
    assert!(error.ask.replayed && error.ask.approved());
    assert!(!error.ask.approved_for("./deploy.sh", Some("api-prod")));
    assert_eq!(server.heard().len(), 1); // an answered ask needs no cancel
}

#[tokio::test]
async fn a_line_that_cannot_be_shown_is_not_sent() {
    let server = Server::start(ok("{}"), Duration::ZERO).await;
    let beepy = client_of(&server);
    for (name, details) in [
        ("about", details().about("")),
        ("where_", details().where_("")),
        ("changes", details().changes("")),
        ("checks", details().checks("")),
        ("where_", details().where_("api-prod\u{200b}")),
        ("changes", details().changes(" 2 tables")),
    ] {
        let error = beepy.asks().create(ask_x().details(details)).await.unwrap_err();
        assert!(matches!(error, Error::Config(_)) && error.to_string().starts_with(&format!("details.{name}: ")));
    }
    assert_eq!(server.heard(), Vec::<String>::new());
}

#[test]
fn a_doubt_is_no_yes() {
    let ask = |more: Value| {
        let mut ask = json!({
            "id": "a", "status": "answered", "answer": {"answers": {"confirm": {"options": ["approve"]}}},
            "details": {"runs": "x", "where": "api-prod"},
        });
        ask.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        read(&ask)
    };
    let good = ask(json!({}));
    assert!(good.approved_for("x", Some("api-prod")));
    assert!(!good.approved_for("x", None) && !good.approved_for("x", Some("")));
    assert!(!good.approved_for_with("x", Some("api-prod"), "confirm", "deny"));
    assert!(!kit::wait_result(good, WaitEnd::Open).approved_for("x", Some("api-prod")));
    assert!(!ask(json!({"changed": {}})).approved_for("x", Some("api-prod")));
    assert!(!ask(json!({"details": {"runs": "x"}})).approved_for("x", Some("")));
    assert!(!ask(json!({"details": {"runs": "x", "where": ""}})).approved_for("x", None));
    assert!(!ask(json!({"details": {}})).approved_for("", None));
}

/// Fields of another type are passed over in a problem and in an event, but details that are half read count for nothing.
#[tokio::test]
async fn a_half_read_ask_is_no_yes() {
    let whole = r#""details":{"runs":"./deploy.sh"}"#;
    for (part, is_yes) in [
        (whole, true),
        (r#""details":{"runs":"./deploy.sh"},"tags":7"#, true),
        (r#""details":{"runs":"./deploy.sh","where":7}"#, false),
        (r#""details":{"runs":"./deploy.sh"},"changed":true"#, false),
        (r#""details":{"runs":"./deploy.sh"},"changed":{"at":1}"#, false),
        (r#""details":["./deploy.sh"]"#, false),
    ] {
        let ask = format!(r#"{{"id":"a",{YES},{part}}}"#);
        let too_late = answer("409 Conflict", "", &format!(r#"{{"code":"ask_not_pending","title":"X","ask":{ask}}}"#));
        let server = Server::in_turn(&[created(r#""status":"pending""#), too_late]).await;
        let error = details_error(client_of(&server).asks().create(ask_x().details(details())).await);
        assert_eq!((error.ask.approved(), error.ask.approved_for("./deploy.sh", None)), (true, is_yes), "{part}");

        let event = format!(r#"{{"type":"ask.answered","data":{{"ask":{ask}}}}}"#);
        let now = std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap().as_secs().to_string();
        let headers = signed(&now, event.as_bytes());
        let event = Webhook::new(&secret()).unwrap().verify(event.as_bytes(), &headers).unwrap();
        assert_eq!(event.ask.unwrap().approved_for("./deploy.sh", None), is_yes, "{part}");
    }
}

/// Half of a pair has no text. Read as U+FFFD it could pass for one that was sent.
#[test]
fn a_broken_character_makes_the_answer_unreadable() {
    let ask = |runs: &str| kit::ask(format!(r#"{{{YES},"details":{{"runs":"{runs}"}}}}"#).as_bytes());
    assert!(ask(r"rm \ud83d\ude00 \ufffd").unwrap().approved_for("rm \u{1f600} \u{fffd}", None));
    for runs in [r"rm \ud83d", r"rm \ude00", r"rm \ud83d\ud83d"] {
        assert!(ask(runs).is_none(), "{runs}");
    }
}
