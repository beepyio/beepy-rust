// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! The answer to another ask must never count for a new one, also when it comes back in the place of the new one.

use std::time::Duration;

use beepy::{AskCreate, AskOption, AskQuestion, Beepy, WaitOptions};
use serde_json::{Value, json};

use crate::support::{KEY, Server, answer, api_error, ok, without_waiting};

const TITLE: &str = "Ship v2.4.1 to production?";

/// An ask for a decision and a note.
fn ask(title: &str) -> AskCreate {
    let options = [AskOption::new("approve", "Approve"), AskOption::new("deny", "Deny")];
    let confirm = options.into_iter().fold(AskQuestion::new("confirm"), AskQuestion::option);
    AskCreate::new(title, [confirm, AskQuestion::new("note").allow_text(true)])
}

/// Its questions as the API gives them back; nobody compares the texts and labels.
fn questions() -> Value {
    json!([
        {"key": "confirm", "text": "Now?", "options": [{"key": "approve", "label": "Yes"}, {"key": "deny"}]},
        {"key": "note", "allow_text": true},
    ])
}

/// Sends the ask in both ways, and gets back these fields in an ask that is pending or approved.
async fn check(sent: AskCreate, fields: &Value, is_same: bool) {
    let what = format!("{:?} came back as {fields}", sent.title);
    let approved = json!({"answers": {"confirm": {"options": ["approve"]}}});
    for status in ["pending", "answered"] {
        let mut created = json!({"id": "a", "status": status, "answer": approved});
        created.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        let created = answer("201 Created", "", &created.to_string());
        let server = Server::start(&created, Duration::ZERO).await;
        let beepy = without_waiting(Beepy::builder(KEY).base_url(&server.url())).build().unwrap();
        let one = beepy.asks().create(sent.clone()).await;

        let answered = ok(&json!({"id": "a", "status": "answered", "answer": approved}).to_string());
        let server = Server::in_turn(&[created, answered]).await;
        let beepy = without_waiting(Beepy::builder(KEY).base_url(&server.url())).build().unwrap();
        let waited = beepy.asks().create_and_wait(sent.clone(), WaitOptions::new()).await;
        if is_same {
            assert_eq!(one.expect(&what).id, "a");
            assert!(waited.expect(&what).approved(), "{what}");
        } else {
            let another = (201, "http_201".to_owned());
            assert_eq!(api_error(one), another, "{what}");
            assert_eq!(api_error(waited), another, "{what}");
            assert_eq!(server.heard().len(), 1, "{what}"); // it is final
        }
    }
}

#[tokio::test]
async fn it_has_the_same_questions_and_options_in_the_same_order() {
    let [confirm, note] = [questions()[0].clone(), questions()[1].clone()];
    let with_options = |keys: &[&str]| {
        let options: Vec<Value> = keys.iter().map(|key| json!({"key": key})).collect();
        json!([{"key": "confirm", "options": options}, note])
    };
    for (questions, is_same) in [
        (questions(), true),
        (json!([confirm, {"key": "note", "options": []}]), true),
        (json!([confirm, {"key": "note", "options": null}]), true),
        (Value::Null, false),
        (json!([]), false),
        (json!([confirm]), false),
        (json!([confirm, note, {"key": "more"}]), false),
        (json!([note, confirm]), false),
        (json!([confirm, {"key": "Note"}]), false),
        (json!([confirm, {"key": "note "}]), false),
        (json!([confirm, {}]), false),
        (json!([confirm, {"key": "note", "options": [{"key": "a"}]}]), false),
        (with_options(&["approve"]), false),
        (with_options(&["approve", "deny", "later"]), false),
        (with_options(&["approve", "later"]), false),
        (with_options(&["deny", "approve"]), false),
        (with_options(&["approve", "Deny"]), false),
        (with_options(&[]), false),
    ] {
        check(ask(TITLE), &json!({"title": TITLE, "questions": questions}), is_same).await;
    }
    check(ask(TITLE), &json!({"title": TITLE}), false).await;

    // An empty list of options is none, also in what was sent. Without questions there is nothing to compare.
    let mut no_options = AskQuestion::new("note");
    no_options.options = Some(Vec::new());
    check(AskCreate::new("x", [no_options]), &json!({"title": "x", "questions": [{"key": "note"}]}), true).await;
    check(AskCreate::new("x", []), &json!({"title": "x", "questions": []}), false).await;
}

#[tokio::test]
async fn it_has_the_same_title() {
    for (sent, title, is_same) in [
        (TITLE, json!(TITLE), true),
        ("\u{53d1}\u{5e03}\u{5417}\u{ff1f}", json!("\u{53d1}\u{5e03}\u{5417}\u{ff1f}"), true),
        ("\u{53d1}\u{5e03}\u{5417}\u{ff1f}", json!("\u{5403}\u{996d}\u{5417}\u{ff1f}"), false),
        (TITLE, json!("Order lunch?"), false),
        (TITLE, json!("Ship v2.4.2 to production?"), false),
        (TITLE, json!("ship v2.4.1 to production?"), false),
        (TITLE, json!("Ship v2.4.1 to production? No"), false),
        ("\u{e9}", json!("e\u{301}"), false), // no other way to write a letter is looked for
        (TITLE, json!(""), false),
        (TITLE, Value::Null, false),
        ("", json!(""), false),
        (" \u{200b}", json!(" "), false),
    ] {
        check(ask(sent), &json!({"title": title, "questions": questions()}), is_same).await;
    }
    check(ask(TITLE), &json!({"questions": questions()}), false).await;
}

/// The API takes these out of a title or cuts them at its ends. The characters next to them count.
#[tokio::test]
async fn what_the_api_takes_out_of_a_title_is_not_compared() {
    let passed_over = "\0\n\u{1f} \u{7f}\u{85}\u{a0}\u{2000}\u{200f}\u{2028}\u{202f}\u{205f}\u{206f}\u{3000}\u{feff}";
    let compared = "!~\u{a1}\u{ad}\u{1fff}\u{2010}\u{2027}\u{2030}\u{205e}\u{2070}\u{2fff}\u{3001}\u{fefe}\u{ff00}";
    for (characters, is_same) in [(passed_over, true), (compared, false)] {
        for character in characters.chars() {
            let with_it = format!("{character}Ship{character}it?{character}");
            for (sent, title) in [(with_it.as_str(), "Shipit?"), ("Shipit?", with_it.as_str())] {
                check(ask(sent), &json!({"title": title, "questions": questions()}), is_same).await;
            }
        }
    }
}
