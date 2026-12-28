// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::future::poll_fn;
use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::pin::pin;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::task::Poll;
use std::thread;
use std::time::{Duration, Instant};

use beepy::{AskCreate, Beepy, BeepyBuilder, Error, PostCreate, RawRequest, RunEnd, RunResult, WaitOptions};
use tokio::io::AsyncWriteExt as _;

use crate::support::{KEY, Server, network_reason, ok, request_on, without_waiting};

const LONG: Duration = Duration::from_secs(60);

fn client_of(server: &Server) -> BeepyBuilder {
    without_waiting(Beepy::builder(KEY).base_url(&server.url()))
}

#[tokio::test]
async fn a_redirect_is_never_followed() {
    let other = Server::start(ok(r#"{"id":"p"}"#), Duration::ZERO).await;
    for location in [format!("location: {}\r\n", other.url()), "location: http://[broken%zz\r\n".into(), String::new()]
    {
        for status in ["301 Moved Permanently", "302 Found", "307 Temporary Redirect", "304 Not Modified"] {
            // The body it promises never comes: the status alone is final.
            let answer = format!("HTTP/1.1 {status}\r\n{location}content-length: 9\r\n\r\n");
            let server = Server::start(answer, LONG).await;
            let result = client_of(&server).build().unwrap().posts().create(PostCreate::new("x")).await;
            assert_eq!(network_reason(result), "redirect", "{status} {location}");
            assert_eq!(server.heard().len(), 1);
        }
    }
    assert_eq!(other.heard(), Vec::<String>::new());
}

#[tokio::test]
async fn the_time_limit_covers_the_whole_answer() {
    for answer in ["", "HTTP/1.1 200 OK\r\n", "HTTP/1.1 200 OK\r\ncontent-length: 9\r\n\r\n{\"id\":"] {
        let server = Server::start(answer, LONG).await;
        let beepy = client_of(&server).timeout(Duration::from_millis(100)).max_tries(2).build().unwrap();
        let start = Instant::now();
        assert_eq!(network_reason(beepy.posts().get("p").await), "timeout", "{answer}");
        assert!(start.elapsed() < Duration::from_secs(5));
        assert_eq!(server.heard().len(), 2);
    }
}

#[tokio::test]
async fn an_answer_that_never_becomes_one_ends_inside_the_time_limit() {
    let upgrade = "HTTP/1.1 101 Switching Protocols\r\nupgrade: other\r\nconnection: upgrade\r\n\r\n";
    for answer in [
        "HTTP/1.1 101 Switching Protocols\r\n\r\n",
        upgrade,
        "HTTP/1.1 100 Continue\r\n\r\n",
        "HTTP/1.1 103 Early Hints\r\nlink: </a>\r\n\r\n",
        "HTTP/1.1 199 Other\r\n\r\n",
    ] {
        for then_silent in [LONG, Duration::ZERO] {
            let server = Server::start(answer, then_silent).await;
            let beepy = client_of(&server).timeout(Duration::from_millis(300)).max_tries(1).build().unwrap();
            let start = Instant::now();
            assert!(beepy.posts().get("p").await.is_err(), "{answer}");
            assert!(beepy.key().revoke().await.is_err(), "{answer}");
            assert!(start.elapsed() < Duration::from_secs(5), "{answer}");
        }
    }
}

#[tokio::test]
async fn a_wait_ends_soon_after_its_limit() {
    let server = Server::start("", LONG).await;
    let beepy = client_of(&server).timeout(LONG).build().unwrap();
    let start = Instant::now();
    let wait = beepy.asks().wait_for_answer("a", WaitOptions::new().timeout(Duration::from_millis(100))).await;
    assert_eq!(network_reason(wait), "timeout");
    let took = start.elapsed();
    assert!(took > Duration::from_secs(10) && took < Duration::from_secs(12), "{took:?}");
    assert_eq!(server.heard().len(), 2); // the wait call and one last read
}

#[tokio::test]
async fn a_dropped_connection_is_tried_again() {
    for answer in ["", "HTTP/1.1 200 OK\r\ncontent-length: 99\r\n\r\n{\"id\":"] {
        let server = Server::start(answer, Duration::ZERO).await;
        let heard = Arc::new(AtomicU32::new(0));
        let counter = Arc::clone(&heard);
        let beepy = client_of(&server).on_retry(move |_, _, next_try| counter.store(next_try, Ordering::Relaxed));
        let error = beepy.build().unwrap().posts().create(PostCreate::new("x")).await.unwrap_err();
        assert!(error.to_string().starts_with(&format!("no answer from {}: ", server.url())), "{error}");
        let requests = server.heard();
        assert_eq!((requests.len(), heard.load(Ordering::Relaxed)), (3, 3));
        let key_of = |request: &String| request.lines().find(|l| l.starts_with("idempotency-key: ")).map(str::to_owned);
        assert!(key_of(&requests[0]).is_some());
        assert!(requests.iter().all(|request| key_of(request) == key_of(&requests[0])));
    }
}

/// A program without async code runs the runtime only during a call, so nothing sees that the server closed the
/// connection in the pause between two calls.
#[test]
fn a_connection_closed_in_a_pause_costs_no_try() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let (close, is_paused) = mpsc::channel();
    let (closed, is_closed) = mpsc::channel();
    let server = thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                request.extend_from_slice(&byte);
            }
            stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\n{\"id\":\"p\"}").unwrap();
            is_paused.recv().unwrap();
            drop(stream);
            closed.send(()).unwrap();
        }
    });
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let beepy = Beepy::builder(KEY).base_url(&address).max_tries(1).build().unwrap();
    for _ in 0..2 {
        assert_eq!(runtime.block_on(beepy.posts().get("p")).unwrap().id, "p");
        close.send(()).unwrap();
        is_closed.recv().unwrap();
        runtime.block_on(let_pass(Duration::from_secs(31)));
    }
    server.join().unwrap();
}

/// Kept connections can die without a sign, as after a change of the network. Every try on one of them is lost, so there
/// must be fewer of them than tries.
#[tokio::test]
async fn connections_that_went_silent_do_not_cost_a_post() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let all_there = Arc::new(tokio::sync::Barrier::new(10));
    tokio::spawn(async move {
        for number in 0..usize::MAX {
            let (mut stream, _) = listener.accept().await.unwrap();
            let all_there = Arc::clone(&all_there);
            tokio::spawn(async move {
                request_on(&mut stream).await;
                if number < 10 {
                    all_there.wait().await; // so that each of the first calls has a connection of its own
                }
                let _ = stream.write_all(b"HTTP/1.1 201 Created\r\ncontent-length: 10\r\n\r\n{\"id\":\"p\"}").await;
                tokio::time::sleep(LONG).await; // open, but nobody reads from it again
            });
        }
    });
    let beepy =
        without_waiting(Beepy::builder(KEY).base_url(&address)).timeout(Duration::from_secs(1)).build().unwrap();
    let calls: Vec<_> = (0..10)
        .map(|_| {
            let beepy = beepy.clone();
            tokio::spawn(async move { beepy.posts().create(PostCreate::new("x")).await })
        })
        .collect();
    for call in calls {
        call.await.unwrap().unwrap();
    }
    assert_eq!(beepy.posts().create(PostCreate::new("y")).await.unwrap().id, "p");
}

/// Moves the clock of the runtime and lets nothing else run.
async fn let_pass(pause: Duration) {
    tokio::time::pause();
    let mut advance = pin!(tokio::time::advance(pause));
    poll_fn(|context| {
        let _ = advance.as_mut().poll(context);
        Poll::Ready(())
    })
    .await;
    tokio::time::resume();
}

#[tokio::test]
async fn a_reason_quotes_no_answer_and_no_path() {
    for answer in [
        "a-secret\r\n\r\n",
        "HTTP/1.1 200 OK\r\na-secret value\r\n\r\n",
        "HTTP/1.1 200 OK\r\na-secret: \u{1}a-secret\r\n\r\n",
        "HTTP/1.1 200 OK\r\ncontent-length: a-secret\r\n\r\n",
        "HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\na-secret\r\n",
        "HTTP/1.1 a-secret\r\n\r\n",
    ] {
        let server = Server::start(answer, Duration::ZERO).await;
        let error = client_of(&server).build().unwrap().posts().get("a-secret").await.unwrap_err();
        let Error::Network(error) = error else { panic!("{answer}: {error:?}") };
        assert!(!format!("{error:?} {error}").contains("a-secret"), "{error:?}");
        assert_ne!(error.reason, "");
    }
}

#[tokio::test]
async fn nobody_listening_is_a_network_error() {
    let port = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
    let beepy = without_waiting(Beepy::builder(KEY).base_url(&format!("http://127.0.0.1:{port}"))).build().unwrap();
    let reason = network_reason(beepy.key().get().await);
    assert!(reason.contains("refused"), "{reason}");
}

#[tokio::test]
async fn dropping_the_future_stops_the_call() {
    let server = Server::start("HTTP/1.1 503 Service Unavailable\r\ncontent-length: 0\r\n\r\n", Duration::ZERO).await;
    let beepy = Beepy::builder(KEY).base_url(&server.url()).build().unwrap(); // it really waits, 1 s at least
    let call = tokio::time::timeout(Duration::from_millis(300), beepy.key().get()).await;
    assert!(call.is_err());
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(server.heard().len(), 1);
}

#[tokio::test]
async fn a_cookie_is_not_kept() {
    let answer = "HTTP/1.1 200 OK\r\nset-cookie: a=1; Path=/\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}";
    let server = Server::start(answer, Duration::ZERO).await;
    let beepy = client_of(&server).build().unwrap();
    beepy.key().get().await.unwrap();
    beepy.key().get().await.unwrap();
    assert_eq!(server.heard().len(), 2);
    assert!(server.heard().iter().all(|request| !request.to_lowercase().contains("\r\ncookie:")));
}

#[tokio::test(flavor = "multi_thread")]
async fn one_client_serves_many_tasks() {
    let server = Server::start(ok(r#"{"id":"p"}"#), Duration::ZERO).await;
    let beepy = client_of(&server).build().unwrap();
    let calls: Vec<_> = (0..20)
        .map(|_| {
            let beepy = beepy.clone();
            tokio::spawn(async move { beepy.posts().get("p").await })
        })
        .collect();
    for call in calls {
        assert_eq!(call.await.unwrap().unwrap().id, "p");
    }
    assert_eq!(server.heard().len(), 20);
}

/// A task of a runtime with several threads takes only futures that can move between them.
#[test]
fn every_call_can_move_between_threads() {
    fn can_move<T: Send>(_: T) {}
    fn is_shared<T: Send + Sync + 'static>() {}
    is_shared::<Beepy>();
    is_shared::<Error>();
    let beepy = Beepy::new(KEY).unwrap();
    can_move(beepy.key().revoke());
    can_move(beepy.posts().create(PostCreate::new("x")));
    can_move(beepy.runs().end("r", RunEnd::new(RunResult::Succeeded)));
    can_move(beepy.request("GET", "/v1/key", RawRequest::new()));
    can_move(beepy.asks().create_and_wait(AskCreate::new("x", []), WaitOptions::new()));
}
