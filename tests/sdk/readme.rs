// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! The code blocks of the README, unchanged: once all in one program, and once in the examples.

use std::env;
use std::error::Error;
use std::io::Write as _;
use std::process::{Command, Stdio};
use std::time::SystemTime;

use crate::support::{KEY, Server, answer, is_child_with, ok};
use crate::webhook::{EVENT, secret, signed};

const README: &str = include_str!("../../README.md");
const THIS_FILE: &str = include_str!("readme.rs");
const EXAMPLES: [&str; 6] = [
    include_str!("../../examples/send.rs"),
    include_str!("../../examples/ask.rs"),
    include_str!("../../examples/details.rs"),
    include_str!("../../examples/run.rs"),
    include_str!("../../examples/webhook.rs"),
    include_str!("../../examples/testing.rs"),
];

#[rustfmt::skip]
#[allow(unused_variables, unused_imports)] // the tests of the reader need `Error`
async fn the_whole_readme(secret: String, raw_body: Vec<u8>, id: String, timestamp: String, signature: String) -> Result<(), Box<dyn Error>> {
    use beepy::{AskCreate, AskDetailsInput, AskOption, AskQuestion, Beepy, Error, PostCreate, RunEnd, RunResult, RunStart, RunUpdate, WaitOptions, Webhook, WebhookHeaders};
    use std::time::Duration;

    let beepy = Beepy::from_env()?;

    let post = beepy.posts().create(PostCreate::new("Deploy finished").text("api v2.4.1 is live")).await?;

    let ask = AskCreate::new("Ship v2.4.1 to production?", vec![AskQuestion::new("confirm")
        .option(AskOption::new("approve", "Approve").recommended(true))
        .option(AskOption::new("deny", "Deny"))])
        .kind("deploy")
        .expires_in(600);
    let result = beepy.asks().create_and_wait(ask, WaitOptions::new().timeout(Duration::from_secs(600))).await?;
    if result.approved() { /* deploy */ }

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

    let run = beepy.runs().start(RunStart::new("backup:2026-12-22", "Nightly backup").step_count(3)).await?;
    beepy.runs().update(&run.id, RunUpdate::new().step_index(2).step_label("Upload")).await?;
    beepy.runs().end(&run.id, RunEnd::new(RunResult::Succeeded)).await?;

    let event = Webhook::new(&secret)?.verify(&raw_body, &WebhookHeaders { id, timestamp, signature })?;

    match beepy.posts().create(PostCreate::new("Deploy finished")).await {
        Ok(post) => println!("{}", post.id),
        Err(beepy::Error::Api(error)) if error.code == "validation_failed" => eprintln!("{:?}", error.problem),
        Err(error) => return Err(error.into()),
    }

    Ok(())
}

/// The Rust blocks of the README, their lines without the space around them.
fn blocks() -> Vec<String> {
    let parts = README.split("```rust\n").skip(1);
    parts.map(|part| trimmed(part.split_once("\n```").unwrap().0)).collect()
}

fn trimmed(source: &str) -> String {
    source.lines().map(str::trim).collect::<Vec<_>>().join("\n")
}

#[test]
fn the_code_of_the_readme_is_the_code_that_runs() {
    let blocks = blocks();
    assert_eq!(blocks.len(), 8);
    assert_eq!(README.matches("```").count(), 2 * (blocks.len() + 1)); // and how to install it
    let examples = EXAMPLES.map(trimmed);
    let [.., with_tests] = &examples; // its own tests run it
    for (number, block) in blocks.iter().enumerate() {
        assert!(trimmed(THIS_FILE).contains(block) || with_tests.contains(block), "not run:\n{block}");
        // The first one imports what all of them need; an example imports only its own.
        assert!(number == 0 || examples.iter().any(|example| example.contains(block)), "in no example:\n{block}");
    }
}

/// A reader who copies a block needs no other import than the one at the top of the README.
#[test]
fn the_readme_imports_what_its_code_uses() {
    let imported = |source: &str| -> Vec<String> {
        let (_, names) = source.split_once("use beepy::{").unwrap();
        names.split_once("};").unwrap().0.split(',').map(|name| name.trim().to_owned()).collect()
    };
    let in_readme = imported(README);
    for example in EXAMPLES {
        for name in imported(example) {
            assert!(in_readme.contains(&name), "{name}");
        }
    }
}

fn created(body: &str) -> String {
    answer("201 Created", "", body)
}

fn post() -> [String; 1] {
    [created(r#"{"id":"post-1","title":"Deploy finished","outcome":"created"}"#)]
}

fn ask(title: &str, chosen: &str) -> [String; 2] {
    let answered = format!(
        r#"{{"id":"ask-1","status":"answered","answer":{{"answers":{{"confirm":{{"options":["{chosen}"]}}}}}}}}"#
    );
    let pending = format!(
        r#"{{"id":"ask-1","title":"{title}","status":"pending","questions":[{{"key":"confirm","options":[{{"key":"approve","label":"Approve"}},{{"key":"deny","label":"Deny"}}]}}]}}"#
    );
    [created(&pending), ok(&answered)]
}

fn ask_with_details(runs: &str) -> [String; 2] {
    let details = format!(
        r#""details":{{"runs":"{runs}","runs_kind":"command","where":"api-prod · /srv/api","changes":"2 tables","permanent":false,"tied":true,"hidden_parts":0}}"#
    );
    ask("Deploy to production?", "approve").map(|answer| {
        let (_, body) = answer.split_once("\r\n\r\n").unwrap();
        ok(&body.replacen('{', &format!("{{{details},"), 1))
    })
}

fn run() -> [String; 3] {
    let run = r#"{"id":"run-1","status":"running"}"#;
    [created(run), answer("202 Accepted", "", ""), ok(r#"{"id":"run-1","status":"succeeded"}"#)]
}

fn refused() -> [String; 1] {
    let problem =
        r#"{"code":"validation_failed","title":"X","errors":[{"field":"title","code":"too_long","message":"X"}]}"#;
    [answer("422 Unprocessable Content", "", problem)]
}

/// The first line of each request, and the body of each that has one.
fn requests(server: &Server) -> Vec<(String, String)> {
    let heard = server.heard();
    let parts = heard.iter().map(|request| request.split_once("\r\n\r\n").unwrap());
    parts.map(|(head, body)| (head.lines().next().unwrap().replace(" HTTP/1.1", ""), body.to_owned())).collect()
}

fn expected(requests: &[(&str, &str)]) -> Vec<(String, String)> {
    requests.iter().map(|&(line, body)| (line.to_owned(), body.to_owned())).collect()
}

const COMMAND: &str = "./deploy.sh --env production";
const POST: (&str, &str) = ("POST /v1/posts", r#"{"title":"Deploy finished","text":"api v2.4.1 is live"}"#);
const POST_AGAIN: (&str, &str) = ("POST /v1/posts", r#"{"title":"Deploy finished"}"#);
const ASK: [(&str, &str); 2] = [
    (
        "POST /v1/asks",
        r#"{"title":"Ship v2.4.1 to production?","questions":[{"key":"confirm","options":[{"key":"approve","label":"Approve","recommended":true},{"key":"deny","label":"Deny"}]}],"kind":"deploy","expires_in":600}"#,
    ),
    ("GET /v1/asks/ask-1/wait", ""),
];
const DETAILS: [(&str, &str); 2] = [
    (
        "POST /v1/asks",
        r#"{"title":"Deploy to production?","questions":[{"key":"confirm","options":[{"key":"approve","label":"Approve","recommended":true},{"key":"deny","label":"Deny"}]}],"kind":"deploy","details":{"runs":"./deploy.sh --env production","runs_kind":"command","where":"api-prod · /srv/api","changes":"2 tables","tied":true,"hidden_parts":0},"expires_in":600}"#,
    ),
    ("GET /v1/asks/ask-1/wait", ""),
];
const RUN: [(&str, &str); 3] = [
    ("POST /v1/runs", r#"{"run_key":"backup:2026-12-22","title":"Nightly backup","step_count":3}"#),
    ("PATCH /v1/runs/run-1", r#"{"step_index":2,"step_label":"Upload"}"#),
    ("POST /v1/runs/run-1/end", r#"{"result":"succeeded"}"#),
];

fn now() -> String {
    SystemTime::UNIX_EPOCH.elapsed().unwrap().as_secs().to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_whole_readme_runs_as_one_program() {
    let server = Server::in_turn(
        &[&post()[..], &ask("Ship v2.4.1 to production?", "approve"), &ask_with_details(COMMAND), &run(), &refused()]
            .concat(),
    )
    .await;
    let variables = [("BEEPY_API_KEY", KEY), ("BEEPY_API_URL", &server.url())];
    if is_child_with("readme::the_whole_readme_runs_as_one_program", &variables) {
        let headers = signed(&now(), EVENT);
        the_whole_readme(secret(), EVENT.to_vec(), headers.id, headers.timestamp, headers.signature).await.unwrap();
        return;
    }
    assert_eq!(requests(&server), expected(&[&[POST][..], &ASK, &DETAILS, &RUN, &[POST_AGAIN]].concat()));
}

/// Runs an example with these answers of the API, and returns what it printed.
async fn printed(server: &Server, example: &str, arguments: &[&str], input: &[u8]) -> (bool, String, String) {
    let mut command = Command::new(env!("CARGO"));
    command.args(["run", "--quiet", "--example", example]);
    if cfg!(feature = "testing") {
        command.args(["--features", "testing"]); // as this test, so that nothing is built twice
    }
    command.arg("--").args(arguments);
    command.env("BEEPY_API_KEY", KEY).env("BEEPY_API_URL", server.url()).env("BEEPY_WEBHOOK_SECRET", secret());
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = tokio::task::spawn_blocking(move || child.wait_with_output()).await.unwrap().unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (output.status.success(), text(output.stdout), text(output.stderr))
}

#[tokio::test]
async fn the_example_send_runs() {
    let server = Server::in_turn(&[post(), refused()].concat()).await;
    let (is_fine, out, err) = printed(&server, "send", &[], b"").await;
    assert!(is_fine && out == "post-1\n" && err.contains("too_long"), "{out}{err}");
    assert_eq!(requests(&server), expected(&[POST, POST_AGAIN]));

    // Every other error ends it.
    let forbidden = answer("403 Forbidden", "", r#"{"code":"insufficient_scope","title":"X"}"#);
    let (is_fine, _, err) = printed(&Server::in_turn(&[post()[0].clone(), forbidden]).await, "send", &[], b"").await;
    assert!(!is_fine && err.contains("insufficient_scope") && !err.contains(KEY), "{err}");
}

#[tokio::test]
async fn the_example_ask_runs() {
    let server = Server::in_turn(&ask("Ship v2.4.1 to production?", "deny")).await;
    let (is_fine, out, err) = printed(&server, "ask", &[], b"").await;
    assert!(is_fine && out == "answered\n", "{out}{err}");
    assert_eq!(requests(&server), expected(&ASK));
}

#[tokio::test]
async fn the_example_details_runs() {
    let server = Server::in_turn(&ask_with_details(COMMAND)).await;
    let (is_fine, out, err) = printed(&server, "details", &[], b"").await;
    assert!(is_fine && out == "true\n", "{out}{err}");
    assert_eq!(requests(&server), expected(&DETAILS));

    let server = Server::in_turn(&ask_with_details("./deploy.sh")).await;
    let (is_fine, out, err) = printed(&server, "details", &[], b"").await;
    assert!(!is_fine && out.is_empty() && err.contains("details_not_shown"), "{out}{err}");
}

#[cfg(feature = "testing")]
#[tokio::test]
async fn the_example_testing_runs() {
    for (chosen, is_approved) in [("approve", "true\n"), ("deny", "false\n")] {
        let server = Server::in_turn(&ask("Ship v2.4.1?", chosen)).await;
        let (is_fine, out, err) = printed(&server, "testing", &[], b"").await;
        assert!(is_fine && out == is_approved, "{out}{err}");
    }
}

#[tokio::test]
async fn the_example_run_runs() {
    let server = Server::in_turn(&run()).await;
    let (is_fine, _, err) = printed(&server, "run", &[], b"").await;
    assert!(is_fine, "{err}");
    assert_eq!(requests(&server), expected(&RUN));
}

#[tokio::test]
async fn the_example_webhook_runs() {
    let server = Server::in_turn(&post()).await;
    let headers = signed(&now(), EVENT);
    let arguments = [headers.id.as_str(), &headers.timestamp, &headers.signature];
    let (is_fine, out, err) = printed(&server, "webhook", &arguments, EVENT).await;
    assert!(is_fine && out == "msg_1 post.confirmed\n", "{out}{err}");
    for (arguments, reason) in [(&arguments[..], "no_matching_signature"), (&[], "missing_header")] {
        let (is_fine, out, err) = printed(&server, "webhook", arguments, b"{}").await;
        assert!(!is_fine && out.is_empty() && err.contains(reason), "{out}{err}");
    }
    assert_eq!(requests(&server), []); // it needs no API
}
