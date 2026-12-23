// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! Answers that come whole but must not count, or must come through unchanged.

use std::time::Duration;

use beepy::{
    AskStatus, Beepy, Error, PostCreate, RawRequest, RunEnd, RunResult, RunStart, RunUpdate, WaitEnd, WaitOptions,
};
use serde_json::{Map, Value, json};

use crate::support::{ASK_X, DECIMAL, KEY, Server, answer, api_error, ask_x, ok, without_waiting};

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
            beepy.runs().update("r", RunUpdate::new()).await.unwrap();
        } else {
            assert_eq!(api_error(beepy.runs().heartbeat("r").await), wrong);
            assert_eq!(api_error(beepy.runs().update("r", RunUpdate::new()).await), wrong);
        }
        assert_eq!(server.heard().len(), 4, "{status}"); // each is final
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
        assert_eq!(api_error(beepy.asks().wait("a").await), not_it);
        assert_eq!(api_error(beepy.asks().wait_for_answer("a", WaitOptions::new()).await), not_it);
        assert_eq!(server.heard().len(), 4, "{id}"); // each is final
    }

    let pending = answer("201 Created", "", &format!(r#"{{"id":"a",{ASK_X},"status":"pending"}}"#));
    let other = ok(&format!(r#"{{"id":"b",{APPROVED}}}"#));
    let server = Server::in_turn(&[pending, other]).await;
    let result = client_of(&server).asks().create_and_wait(ask_x(), WaitOptions::new()).await;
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
    for id in [r#""id":"","#, r#""id":".","#, r#""id":"..","#, r#""id":null,"#, ""] {
        for rest in [r#""status":"pending""#, APPROVED] {
            let body = format!("{{{id}{ASK_X},{rest}}}");
            let server = Server::start(answer("201 Created", "", &body), Duration::ZERO).await;
            let beepy = client_of(&server);
            let no_ask = (201, "http_201".to_owned());
            assert_eq!(api_error(beepy.asks().create(ask_x()).await), no_ask, "{body}");
            let result = beepy.asks().create_and_wait(ask_x(), WaitOptions::new()).await;
            assert_eq!(api_error(result), no_ask, "{body}");
            assert_eq!(server.heard().len(), 2, "{body}"); // each is final
        }
    }
}

#[tokio::test]
async fn a_write_that_returns_no_id_is_an_error_of_the_api() {
    for id in [r#""id":"","#, r#""id":".","#, r#""id":"..","#, r#""id":null,"#, ""] {
        let body = format!(r#"{{{id}"title":"x","outcome":"created","status":"succeeded"}}"#);
        let server = Server::start(answer("201 Created", "", &body), Duration::ZERO).await;
        let beepy = client_of(&server);
        let nothing = (201, "http_201".to_owned());
        assert_eq!(api_error(beepy.posts().create(PostCreate::new("x")).await), nothing, "{body}");
        assert_eq!(api_error(beepy.posts().resolve("p").await), nothing, "{body}");
        assert_eq!(api_error(beepy.runs().start(RunStart::new("r", "x")).await), nothing, "{body}");
        assert_eq!(api_error(beepy.runs().end("r", RunEnd::new(RunResult::Succeeded)).await), nothing, "{body}");
        assert_eq!(server.heard().len(), 4, "{body}"); // each is final
    }
}

#[tokio::test]
async fn an_unknown_status_is_no_approval_and_no_answer() {
    for status in ["approved", "Answered", "answered ", "ANSWERED", "completed"] {
        let body = format!(r#"{{"id":"a",{ASK_X},{}}}"#, APPROVED.replacen("answered", status, 1));
        let server = Server::start(ok(&body), Duration::ZERO).await;
        let beepy = client_of(&server);
        assert!(!beepy.asks().get("a").await.unwrap().approved(), "{status}");
        let waited = beepy.asks().wait_for_answer("a", WaitOptions::new()).await.unwrap();
        let sent = beepy.asks().create_and_wait(ask_x(), WaitOptions::new()).await.unwrap();
        for result in [waited, sent] {
            assert!(!result.approved() && !result.approved_with("confirm", "approve"), "{status}");
            assert_eq!(result.end, WaitEnd::Unknown(status.to_owned()));
        }
    }
}

#[tokio::test]
async fn the_ask_in_a_refused_cancel_may_be_any() {
    let problem = format!(r#"{{"code":"already_answered","title":"X","ask":{{{APPROVED}}}}}"#);
    let server = Server::start(answer("409 Conflict", "", &problem), Duration::ZERO).await;
    let Err(Error::Api(error)) = client_of(&server).asks().cancel("a").await else { panic!("no API error") };
    assert_eq!(
        (error.code.as_str(), error.problem.unwrap().ask.unwrap().status),
        ("already_answered", AskStatus::Answered)
    );
}

#[tokio::test]
async fn an_answer_that_is_too_large_is_final() {
    const LARGEST: usize = 32 * 1024 * 1024;
    let body = |length: usize| format!(r#"{{"id":"p"{}}}"#, " ".repeat(length - 10));
    let server = Server::start(ok(&body(LARGEST)), Duration::ZERO).await;
    assert_eq!(client_of(&server).posts().get("p").await.unwrap().id, "p");
    for status in [200, 401, 503] {
        let server = Server::start(answer(&format!("{status} X"), "", &body(LARGEST + 1)), Duration::ZERO).await;
        let beepy = client_of(&server);
        let too_large = (status, format!("http_{status}"));
        assert_eq!(api_error(beepy.posts().get("p").await), too_large);
        assert_eq!(api_error(beepy.request("GET", "/v1/posts/p", RawRequest::new()).await), too_large);
        assert_eq!(server.heard().len(), 2);
    }

    // It is refused as soon as it is too large, whether it names its length or ever ends.
    let endless =
        format!("HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n{:x}\r\n{}", LARGEST + 9, body(LARGEST + 9));
    let server = Server::start(endless, Duration::from_secs(60)).await;
    assert_eq!(api_error(client_of(&server).posts().get("p").await), (200, "http_200".to_owned()));
}

#[tokio::test]
async fn a_packed_answer_is_final() {
    for (status, headers) in [
        (200, "content-encoding: gzip\r\n"),
        (200, "Content-Encoding: identity\r\ncontent-encoding: br\r\n"),
        (503, "content-encoding: gzip\r\n"),
    ] {
        let server = Server::start(answer(&format!("{status} X"), headers, r#"{"id":"p"}"#), Duration::ZERO).await;
        let beepy = client_of(&server);
        assert_eq!(api_error(beepy.posts().get("p").await), (status, format!("http_{status}")), "{headers}");
        assert_eq!(server.heard().len(), 1, "{headers}");
        assert!(!server.heard()[0].contains("accept-encoding"));
    }
    let server =
        Server::start(answer("200 OK", "content-encoding: Identity\r\n", r#"{"id":"p"}"#), Duration::ZERO).await;
    assert_eq!(client_of(&server).posts().get("p").await.unwrap().id, "p");
    let server = Server::start(answer("204 No Content", "content-encoding: gzip\r\n", ""), Duration::ZERO).await;
    client_of(&server).posts().retract("p").await.unwrap(); // there is nothing to unpack
}

#[tokio::test]
async fn an_empty_code_counts_as_none() {
    for (status, tries) in [(400, 1), (409, 1), (429, 3), (500, 3)] {
        let server =
            Server::start(answer(&format!("{status} X"), "", r#"{"code":"","title":"X"}"#), Duration::ZERO).await;
        let Err(Error::Api(error)) = client_of(&server).posts().get("p").await else { panic!("no API error") };
        assert_eq!((error.code, error.problem), (format!("http_{status}"), None));
        assert_eq!(server.heard().len(), tries, "{status}");
    }
}

#[tokio::test]
async fn an_answer_that_only_says_to_go_on_is_skipped() {
    let interim = "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 103 Early Hints\r\nlink: </a>\r\nx-request-id: other\r\n\r\n";
    let server = Server::start(format!("{interim}{}", ok(r#"{"id":"p"}"#)), Duration::ZERO).await;
    let response = client_of(&server).request("GET", "/v1/posts/p", RawRequest::new()).await.unwrap();
    assert_eq!((response.status, response.json), (200, json!({"id": "p"})));
    assert!(response.headers.iter().all(|(name, _)| name != "link" && name != "x-request-id"));

    let problem = answer("403 Forbidden", "", r#"{"code":"forbidden","title":"X"}"#);
    let server = Server::start(format!("{interim}{problem}"), Duration::ZERO).await;
    assert_eq!(api_error(client_of(&server).posts().get("p").await), (403, "forbidden".to_owned()));
}

#[tokio::test]
async fn a_very_long_wait_is_left_to_the_caller() {
    for seconds in ["11".to_owned(), "9".repeat(30), "9".repeat(5000), format!("{}11", "0".repeat(50))] {
        let headers = format!("retry-after: {seconds}\r\n");
        let server = Server::start(answer("503 Service Unavailable", &headers, ""), Duration::ZERO).await;
        assert_eq!(api_error(client_of(&server).posts().get("p").await), (503, "http_503".to_owned()));
        assert_eq!(server.heard().len(), 1, "{seconds}");
    }
    let headers = format!("retry-after: {}1\r\n", "0".repeat(50));
    let server = Server::start(answer("503 Service Unavailable", &headers, ""), Duration::ZERO).await;
    assert_eq!(api_error(client_of(&server).posts().get("p").await), (503, "http_503".to_owned()));
    assert_eq!(server.heard().len(), 3); // it says 1 s
}

#[tokio::test]
async fn only_a_key_of_the_caller_tells_of_an_earlier_call() {
    let body = format!(r#"{{"id":"a",{ASK_X},{APPROVED}}}"#);
    let server = Server::start(answer("200 OK", "idempotent-replayed: true\r\n", &body), Duration::ZERO).await;
    let beepy = client_of(&server);
    let (post, ask) = (PostCreate::new("x"), ask_x());
    assert!(!beepy.posts().create(post.clone()).await.unwrap().replayed);
    assert!(!beepy.asks().create(ask.clone()).await.unwrap().replayed);
    assert!(!beepy.asks().create_and_wait(ask.clone(), WaitOptions::new()).await.unwrap().replayed);
    assert!(beepy.posts().create(post.idempotency_key("k")).await.unwrap().replayed);
    let ask = ask.idempotency_key("k");
    assert!(beepy.asks().create(ask.clone()).await.unwrap().replayed);
    assert!(beepy.asks().create_and_wait(ask, WaitOptions::new()).await.unwrap().replayed);
}

#[tokio::test]
async fn a_run_tells_of_an_earlier_one() {
    let replayed = "idempotent-replayed: true\r\n";
    let (run, end) = (RunStart::new("r", "x"), RunEnd::new(RunResult::Succeeded));
    for (status, headers, own_key, started, ended) in [
        ("200 OK", "", false, true, false), // the run was there already
        ("200 OK", replayed, false, true, false),
        ("200 OK", replayed, true, true, true),
        ("201 Created", replayed, false, false, false),
        ("201 Created", replayed, true, true, true),
        ("201 Created", "", true, false, false),
    ] {
        let server = Server::start(answer(status, headers, r#"{"id":"r"}"#), Duration::ZERO).await;
        let beepy = client_of(&server);
        let (mut run, mut end) = (run.clone(), end.clone());
        if own_key {
            (run, end) = (run.idempotency_key("k"), end.idempotency_key("k"));
        }
        assert_eq!(beepy.runs().start(run).await.unwrap().replayed, started, "{status} {headers} {own_key}");
        assert_eq!(beepy.runs().end("r", end).await.unwrap().replayed, ended, "{status} {headers} {own_key}");
    }
}

#[tokio::test]
async fn a_raw_request_sends_what_it_is_given() {
    let twice = "Set-Other: a\r\nSET-OTHER: b\r\n";
    let server = Server::start(answer("200 OK", twice, "[1]"), Duration::ZERO).await;
    let query = [("tag", "a&b=c"), ("tag", "\u{e9} +"), ("limit", "2")];
    let request = RawRequest::new().query(query).json(json!({"a": null}));
    let response = client_of(&server).request("PUT", "/v1/a%2Fb", request).await.unwrap();
    assert_eq!((response.status, response.json), (200, json!([1])));
    let others: Vec<_> =
        response.headers.iter().filter(|(name, _)| name == "set-other").map(|h| h.1.as_str()).collect();
    assert_eq!(others, ["a", "b"]);
    let heard = server.heard();
    assert!(heard[0].starts_with("PUT /v1/a%2Fb?tag=a%26b%3Dc&tag=%C3%A9%20%2B&limit=2 HTTP/1.1\r\n"), "{}", heard[0]);
    assert!(heard[0].ends_with("\r\n\r\n{\"a\":null}") && !heard[0].contains("idempotency-key"), "{}", heard[0]);
}

#[tokio::test]
async fn a_raw_answer_without_a_body_has_no_json() {
    let server = Server::start(answer("204 No Content", "", ""), Duration::ZERO).await;
    let response = client_of(&server).request("DELETE", "/v1/posts/p", RawRequest::new()).await.unwrap();
    assert_eq!((response.status, response.json), (204, Value::Null));
    assert!(server.heard()[0].ends_with("\r\n\r\n") && !server.heard()[0].contains("content-type"));
}

#[tokio::test]
async fn large_whole_numbers_come_back_unchanged() {
    let numbers =
        r#"{"a":9223372036854775807,"b":-9223372036854775808,"c":9007199254740993,"d":[{"e":9007199254740995}]}"#;
    let server = Server::start(ok(&format!(r#"{{"id":"a",{ASK_X},"metadata":{numbers}}}"#)), Duration::ZERO).await;
    let metadata: Map<String, Value> = serde_json::from_str(numbers).unwrap();
    let ask = client_of(&server).asks().create(ask_x().metadata(metadata)).await.unwrap();
    assert!(server.heard()[0].contains(numbers));
    assert_eq!(json!(ask.metadata).to_string(), numbers);
    assert_eq!(ask.metadata.unwrap()["a"].as_i64(), Some(i64::MAX));
}

#[tokio::test]
async fn a_decimal_comes_back_with_the_same_digits() {
    let metadata = format!(r#"{{"a":{DECIMAL}}}"#);
    let server = Server::start(ok(&format!(r#"{{"id":"a","metadata":{metadata}}}"#)), Duration::ZERO).await;
    let ask = client_of(&server).asks().get("a").await.unwrap();
    assert_eq!(json!(ask.metadata).to_string(), metadata);
    let answer = client_of(&server).request("GET", "/v1/asks/a", RawRequest::new()).await.unwrap();
    assert_eq!(answer.json["metadata"].to_string(), metadata);
}
