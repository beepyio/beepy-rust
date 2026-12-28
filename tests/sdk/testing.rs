// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! What the shared test kit cannot see of the fake.

use std::collections::BTreeSet;
use std::time::Duration;

use beepy::testing::{FakeBeepy, signed_event};
use beepy::{
    AskCreate, AskDetailsInput, AskOption, AskQuestion, AskStatus, Beepy, Error, PostCreate, PostStatus, RawRequest,
    RunEnd, RunResult, RunStart, RunStatus, WaitEnd, WaitOptions, WaitResult, Webhook,
};
use serde_json::json;

use crate::support::{KEY, Server, api_error, is_child_with, network_reason, ok};
use crate::webhook::secret;

fn ask(title: &str) -> AskCreate {
    let options = [AskOption::new("approve", "Approve"), AskOption::new("deny", "Deny")];
    AskCreate::new(title, [options.into_iter().fold(AskQuestion::new("confirm"), AskQuestion::option)])
}

/// An ask for a decision and a note.
fn ask_with_note(title: &str) -> AskCreate {
    let mut ask = ask(title);
    ask.questions.push(AskQuestion::new("note").allow_text(true));
    ask
}

/// The text of the panic in this work, which runs in a task of its own as the code of a user may.
async fn mistake(work: impl Future<Output = ()> + Send + 'static) -> String {
    let panic = tokio::spawn(work).await.unwrap_err().into_panic();
    panic.downcast_ref::<String>().cloned().unwrap()
}

/// The same for work that waits for nothing.
fn mistake_now<T>(work: impl FnOnce() -> T) -> String {
    let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)) else { panic!("no mistake") };
    panic.downcast_ref::<String>().cloned().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_of_the_environment_is_read_and_nothing_leaves_the_fake() {
    let server = Server::start(ok("{}"), Duration::ZERO).await;
    let url = server.url();
    let variables = [
        ("BEEPY_API_KEY", KEY),
        ("BEEPY_API_URL", url.as_str()),
        ("HTTPS_PROXY", url.as_str()),
        ("ALL_PROXY", url.as_str()),
    ];
    if is_child_with("testing::nothing_of_the_environment_is_read_and_nothing_leaves_the_fake", &variables) {
        let fake = FakeBeepy::new();
        fake.approve();
        let beepy = fake.client();
        assert_eq!(format!("{beepy:?}"), r#"Beepy { base_url: "https://beepy.invalid", .. }"#);
        assert!(beepy.asks().create_and_wait(ask("Ship?"), WaitOptions::new()).await.unwrap().approved());
        beepy.posts().create(PostCreate::new("Done")).await.unwrap();
        fake.no_network();
        let reason = network_reason(beepy.posts().create(PostCreate::new("Done")).await);
        assert!(reason != "timeout" && reason != "redirect", "{reason}");
        assert!(!format!("{fake:?}{:?}", fake.sent()).contains(KEY));
        return;
    }
    assert_eq!(server.heard(), [""; 0]);
}

#[tokio::test]
async fn code_that_catches_everything_cannot_hide_a_mistake() {
    let fake = FakeBeepy::new();
    let beepy = fake.client();
    let first = mistake(async move {
        let _ = beepy.asks().create_and_wait(ask("Ship v2.4.1?"), WaitOptions::new()).await;
    })
    .await;
    assert_eq!(
        first,
        "Nobody was told how to answer the ask \"Ship v2.4.1?\". Call approve(), deny(), answer(...), expire() or \
         no_answer() on the fake before your code sends the ask."
    );
    for again in [
        mistake_now(|| fake.client()),
        mistake_now(|| fake.sent()),
        mistake_now(|| fake.sent_posts()),
        mistake_now(|| fake.sent_asks()),
        mistake_now(|| fake.approve()),
        mistake_now(|| fake.fail(500, "x")),
        mistake_now(|| drop(fake)),
    ] {
        assert_eq!(again, first);
    }
}

/// The code of a user may catch the panic, or run in a task nobody waits for. Then the end of the test tells of it.
#[tokio::test]
async fn a_mistake_nobody_saw_is_told_at_the_end_of_the_test() {
    let fake = FakeBeepy::new();
    let beepy = fake.client();
    let _ = tokio::spawn(async move { beepy.asks().create_and_wait(ask("Ship?"), WaitOptions::new()).await }).await;
    let told = mistake_now(move || drop(fake));
    assert!(told.starts_with("Nobody was told how to answer the ask \"Ship?\"."), "{told}");

    // A test that fails already is not told twice: a second panic would end the whole test run.
    let own = mistake_now(|| {
        let fake = FakeBeepy::new();
        fake.no_network();
        fake.approve();
    });
    assert!(own.starts_with("approve() stands after no_network()"), "{own}");

    let fake = FakeBeepy::new();
    fake.approve(); // a line that no ask took is no mistake
    fake.client().posts().create(PostCreate::new("Done")).await.unwrap();
    drop(fake);
}

#[tokio::test]
async fn the_text_of_a_mistake_names_the_fix() {
    for (answers, create, text) in [
        (
            vec![("confirm", "yes")],
            ask("Ship?"),
            "answer(...) picks \"yes\", but the question \"confirm\" of the ask \"Ship?\" has: approve, deny. Use \
             answer(...) with one of these.",
        ),
        (
            vec![("confirm", "deny"), ("ship", "go")],
            ask("Ship?"),
            "answer(...) names the question \"ship\", but the ask \"Ship?\" has: confirm. Use answer(...) with each of \
             these and no other.",
        ),
        (
            vec![("confirm", "deny")],
            ask_with_note("Ship?"),
            "answer(...) leaves out the question \"note\", but the ask \"Ship?\" has: confirm, note. Use answer(...) with \
             each of these and no other.",
        ),
    ] {
        let fake = FakeBeepy::new();
        fake.answer(answers);
        let beepy = fake.client();
        let mistake = mistake(async move {
            let _ = beepy.asks().create_and_wait(create, WaitOptions::new()).await;
        });
        assert_eq!(mistake.await, text);
        assert_eq!(mistake_now(|| drop(fake)), text);
    }

    let fake = FakeBeepy::new();
    let twice = mistake_now(|| fake.answer([("confirm", "deny"), ("confirm", "approve")]));
    assert!(twice.contains("\"confirm\" twice"), "{twice}");
    assert_eq!(mistake_now(|| drop(fake)), twice);
}

#[tokio::test]
async fn an_answer_is_an_option_or_a_text() {
    let fake = FakeBeepy::new();
    fake.answer([("confirm", "deny"), ("note", "Not on a Friday")]);
    let result = fake.client().asks().create_and_wait(ask_with_note("Ship?"), WaitOptions::new()).await.unwrap();
    let answer = result.ask.answer.unwrap();
    assert_eq!(json!(answer.answers), json!({"confirm": {"options": ["deny"]}, "note": {"text": "Not on a Friday"}}));
    let person = answer.answered_by.unwrap();
    assert_eq!((person.first_name.as_str(), person.last_name.as_str()), ("Test", "Person"));
    assert_eq!((answer.answered_as.as_deref(), answer.source.as_deref()), (Some("recipient"), Some("app")));
}

/// The kit sees one entry for a call with a key. A call without one, and two calls with the same one, are its blind spot.
#[tokio::test]
async fn a_call_is_listed_once_whatever_its_tries() {
    let fake = FakeBeepy::new();
    let beepy = fake.client();
    let post = || PostCreate::new("Done").idempotency_key("deploy-7");
    beepy.posts().create(post()).await.unwrap();
    beepy.posts().create(post()).await.unwrap();
    fake.fail(503, "service_unavailable");
    let failed = (503, "service_unavailable".to_owned());
    assert_eq!(api_error(beepy.posts().retract("p").await), failed);
    assert_eq!(api_error(beepy.runs().heartbeat("r").await), failed);
    let listed: Vec<_> = fake.sent().into_iter().map(|r| (r.method, r.path, r.idempotency_key)).collect();
    let key = Some("deploy-7".to_owned());
    assert_eq!(
        listed,
        [
            ("POST".to_owned(), "/v1/posts".to_owned(), key.clone()),
            ("POST".to_owned(), "/v1/posts".to_owned(), key),
            ("DELETE".to_owned(), "/v1/posts/p".to_owned(), None),
            ("PATCH".to_owned(), "/v1/runs/r".to_owned(), None),
        ]
    );
}

#[tokio::test]
async fn what_the_client_refuses_is_not_listed() {
    let fake = FakeBeepy::new();
    let beepy = fake.client();
    for result in [
        beepy.posts().create(PostCreate::new("x").idempotency_key("a\nb")).await.map(|_| ()),
        beepy.posts().retract("..").await,
        beepy.request("GET", "/v2/x", RawRequest::new()).await.map(|_| ()),
    ] {
        assert!(matches!(result, Err(Error::Config(_))), "{result:?}");
    }
    assert_eq!(fake.sent(), []);
}

#[tokio::test]
async fn a_resolved_post_and_an_ended_run_stay_so() {
    let fake = FakeBeepy::new();
    let beepy = fake.client();
    let created = beepy.posts().create(PostCreate::new("Disk full")).await.unwrap();
    assert_eq!((created.status, created.resolved_at), (PostStatus::Open, None));
    let resolved = beepy.posts().resolve(&created.id).await.unwrap();
    let read = beepy.posts().get(&created.id).await.unwrap();
    assert_eq!((&read, &read.status, read.title.as_str()), (&resolved, &PostStatus::Resolved, "Disk full"));
    assert!(read.resolved_at.is_some());
    assert_eq!(beepy.posts().resolve("of-my-own").await.unwrap().status, PostStatus::Resolved);

    for (result, status) in [
        (RunResult::Succeeded, RunStatus::Succeeded),
        (RunResult::Failed, RunStatus::Failed),
        (RunResult::Cancelled, RunStatus::Cancelled),
    ] {
        let run = beepy.runs().start(RunStart::new("backup", "Backup")).await.unwrap();
        assert_eq!((run.status, run.ended_at), (RunStatus::Running, None));
        let ended = beepy.runs().end("backup", RunEnd::new(result)).await.unwrap(); // the newest run with this key
        assert_eq!((&ended.id, &ended.status, ended.ended_at.is_some()), (&run.id, &status, true));
        assert_eq!(beepy.runs().get(&run.id).await.unwrap(), ended);
    }
    // An end that names no result, which only a raw request can send.
    let run = beepy.runs().start(RunStart::new("other", "Other")).await.unwrap();
    beepy.request("POST", "/v1/runs/other/end", RawRequest::new()).await.unwrap();
    assert_eq!(beepy.runs().get(&run.id).await.unwrap().status, RunStatus::Succeeded);
}

#[tokio::test(flavor = "multi_thread")]
async fn it_may_be_used_from_several_threads() {
    let fake = FakeBeepy::new();
    for _ in 0..50 {
        fake.approve();
    }
    let tasks: Vec<_> = (0..50)
        .map(|number| {
            let beepy = fake.client();
            tokio::spawn(async move {
                let title = format!("Ship {number}?");
                let result = beepy.asks().create_and_wait(ask(&title), WaitOptions::new()).await.unwrap();
                assert!(result.approved() && result.ask.title == title);
                result.ask.id
            })
        })
        .collect();
    let mut ids = BTreeSet::new();
    for task in tasks {
        ids.insert(task.await.unwrap());
    }
    assert_eq!((ids.len(), fake.sent().len()), (50, 50));
}

#[tokio::test]
async fn a_wait_takes_no_time_and_lets_other_tasks_run() {
    let fake = FakeBeepy::new();
    fake.no_answer();
    fake.no_answer();
    let beepy = fake.client();
    let hour = WaitOptions::new().timeout(Duration::from_hours(1));
    let result = beepy.asks().create_and_wait(ask("Ship?"), hour).await.unwrap();
    assert_eq!((result.end, result.ask.status), (WaitEnd::Open, AskStatus::Pending));

    // A wait without an end is still one that somebody else can stop, on one thread too.
    let created = beepy.asks().create(ask("Ship?")).await.unwrap();
    let endless = WaitOptions::new().timeout(Duration::MAX);
    let asks = beepy.asks();
    let (result, canceled) = tokio::join!(asks.wait_for_answer(&created.id, endless), asks.cancel(&created.id));
    assert_eq!((result.unwrap().end, canceled.unwrap().status), (WaitEnd::Cancelled, AskStatus::Cancelled));
}

/// However long the limit is, a wait takes a few steps. The real time limit only ends a test that would run for hours.
#[tokio::test]
async fn a_wait_of_any_length_ends_at_once() {
    const YEAR: Duration = Duration::from_hours(365 * 24);
    async fn wait(beepy: &Beepy, id: &str, limit: Duration) -> Result<WaitResult, Error> {
        let asks = beepy.asks();
        let wait = asks.wait_for_answer(id, WaitOptions::new().timeout(limit));
        tokio::time::timeout(Duration::from_secs(3), wait).await.expect("the wait does not end")
    }
    for limit in [Duration::from_mins(10), YEAR, Duration::MAX] {
        let fake = FakeBeepy::new();
        fake.no_answer();
        fake.no_answer();
        fake.approve();
        let beepy = fake.client();
        for reads_before in [0, 100] {
            let created = beepy.asks().create(ask("Ship?")).await.unwrap();
            for _ in 0..reads_before {
                assert_eq!(beepy.asks().wait(&created.id).await.unwrap().retry_after_s, Some(30));
            }
            let result = wait(&beepy, &created.id, limit).await.unwrap();
            assert_eq!((result.end, result.ask.retry_after_s), (WaitEnd::Open, Some(30)), "{limit:?}");
        }
        let created = beepy.asks().create(ask("Ship?")).await.unwrap();
        assert!(wait(&beepy, &created.id, limit).await.unwrap().approved(), "{limit:?}"); // the clock is far ahead now

        for code in ["service_unavailable", "feature_paused"] {
            let fake = FakeBeepy::new();
            fake.fail(503, code);
            assert_eq!(api_error(wait(&fake.client(), "a", limit).await), (503, code.to_owned()), "{limit:?}");
        }
        let fake = FakeBeepy::new();
        fake.no_network();
        network_reason(wait(&fake.client(), "a", limit).await);
    }
}

/// The API never leaves the post of an ask or a run out, so code may resolve it.
#[tokio::test]
async fn an_ask_and_a_run_have_a_post() {
    let fake = FakeBeepy::new();
    fake.approve();
    let beepy = fake.client();
    let asked = beepy.asks().create(ask("Ship?")).await.unwrap();
    assert_eq!(asked.post_id, "00000000-0000-7000-9000-000000000001");
    assert_eq!(beepy.asks().get(&asked.id).await.unwrap().post_id, asked.post_id);
    assert_eq!(beepy.asks().cancel(&asked.id).await.unwrap().post_id, asked.post_id);
    assert_eq!(beepy.posts().resolve(&asked.post_id).await.unwrap().id, asked.post_id);
    let run = beepy.runs().start(RunStart::new("backup", "Backup")).await.unwrap();
    let ended = beepy.runs().end("backup", RunEnd::new(RunResult::Failed)).await.unwrap();
    assert_eq!(ended.post_id, run.post_id);

    // These are from the data of the user.
    let canceled = beepy.asks().cancel("a").await.unwrap();
    assert_eq!(beepy.asks().get("a").await.unwrap().post_id, canceled.post_id);
    let other_run = beepy.runs().end("r", RunEnd::new(RunResult::Failed)).await.unwrap();
    let post = beepy.posts().create(PostCreate::new("Done")).await.unwrap();
    let ids = BTreeSet::from([&asked.post_id, &run.post_id, &canceled.post_id, &other_run.post_id, &post.id]);
    assert!(ids.len() == 5 && ids.iter().all(|id| id.starts_with("00000000-0000-7000-")), "{ids:?}");
    assert_eq!(post.id, "00000000-0000-7000-8000-000000000003"); // the third thing the test made
}

#[test]
fn a_signed_event_is_good_now() {
    let data =
        json!({"ask": {"id": "a", "status": "answered", "answer": {"answers": {"confirm": {"options": ["approve"]}}}}});
    let webhook = Webhook::new(&secret()).unwrap();
    let signed = signed_event(&secret(), "ask.answered", data.clone()).unwrap();
    let event = webhook.verify(&signed.payload, &signed.headers).unwrap();
    assert_eq!((event.type_.as_str(), json!(event.data)), ("ask.answered", data.clone()));
    assert!(event.ask.unwrap().approved());
    assert!(event.timestamp.starts_with("20") && event.timestamp.ends_with('Z'), "{}", event.timestamp);
    let other = signed_event(&secret(), "ask.answered", data).unwrap();
    assert_ne!(signed.headers.id, other.headers.id);

    let other_secret = Webhook::new("whsec_b3RoZXIta2V5LW5vdC1hLXJlYWwtb25lISEhISEhISE=").unwrap();
    assert!(matches!(other_secret.verify(&signed.payload, &signed.headers), Err(Error::Webhook(_))));
    assert!(matches!(signed_event("", "x", json!({})), Err(Error::Webhook(e)) if e.reason == "bad_secret"));
    assert!(matches!(signed_event(&secret(), "x", json!(["no", "object"])), Err(Error::Config(_))));
}

#[tokio::test]
async fn a_yes_is_for_the_details_that_were_sent() {
    let fake = FakeBeepy::new();
    fake.approve();
    fake.approve();
    let details = AskDetailsInput::new("./deploy.sh").where_("api-prod").hidden_parts(1).replaces("AN-ID");
    let beepy = fake.client();
    let result = beepy.asks().create_and_wait(ask("Deploy?").details(details), WaitOptions::new()).await.unwrap();
    assert!(result.approved_for("./deploy.sh", Some("api-prod")));
    assert!(!result.approved_for("./deploy.sh ", Some("api-prod")));
    let sent = json!({"runs": "./deploy.sh", "where": "api-prod", "hidden_parts": 1, "replaces": "AN-ID"});
    assert_eq!(fake.sent_asks()[0]["details"], sent);
    let result = beepy.asks().create_and_wait(ask("Deploy?"), WaitOptions::new()).await.unwrap();
    assert!(result.approved() && result.ask.details.is_none() && !result.approved_for("./deploy.sh", None));
}
