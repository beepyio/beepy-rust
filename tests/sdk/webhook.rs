// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::time::{Duration, SystemTime};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use beepy::{Error, Webhook, WebhookEvent, WebhookHeaders, kit};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{Value, json};
use sha2::Sha256;

use crate::support::DECIMAL;

const NOW: u64 = 1_796_271_790;
pub const EVENT: &[u8] = br#"{"type":"post.confirmed","timestamp":"2026-12-03T04:22:40Z","data":{}}"#;

/// Made up: 32 characters in a row, from `A` on.
fn secret_key() -> Vec<u8> {
    (b'A'..).take(32).collect()
}

pub fn secret() -> String {
    format!("whsec_{}", BASE64.encode(secret_key()))
}

fn signature(key: &[u8], id: &str, timestamp: &str, payload: &[u8]) -> String {
    let mut signer = Hmac::<Sha256>::new_from_slice(key).unwrap();
    signer.update(format!("{id}.{timestamp}.").as_bytes());
    signer.update(payload);
    format!("v1,{}", BASE64.encode(signer.finalize().into_bytes()))
}

pub fn signed(timestamp: &str, payload: &[u8]) -> WebhookHeaders {
    let signature = signature(&secret_key(), "msg_1", timestamp, payload);
    WebhookHeaders { id: "msg_1".into(), timestamp: timestamp.into(), signature }
}

fn webhook() -> Webhook {
    kit::webhook_at(Webhook::new(&secret()).unwrap(), Duration::from_secs(NOW))
}

fn event(payload: &[u8]) -> Result<WebhookEvent, Error> {
    webhook().verify(payload, &signed(&NOW.to_string(), payload))
}

fn reason<T: std::fmt::Debug>(result: Result<T, Error>) -> String {
    match result {
        Err(Error::Webhook(error)) => error.reason,
        other => panic!("no webhook error: {other:?}"),
    }
}

#[test]
fn the_time_of_an_event_is_compared_with_the_real_clock() {
    let now = SystemTime::UNIX_EPOCH.elapsed().unwrap().as_secs();
    let webhook = Webhook::new(&secret()).unwrap();
    assert_eq!(webhook.verify(EVENT, &signed(&now.to_string(), EVENT)).unwrap().type_, "post.confirmed");
    for other in [now - 400, now + 400, 0] {
        let result = webhook.verify(EVENT, &signed(&other.to_string(), EVENT));
        assert_eq!(reason(result), "timestamp_out_of_tolerance", "{other}");
    }
}

#[test]
fn a_tolerance_of_your_own_counts() {
    let webhook = webhook().tolerance(Duration::from_millis(1500)).unwrap();
    for (sent_at, is_fine) in [(NOW - 2, false), (NOW - 1, true), (NOW + 1, true), (NOW + 2, false)] {
        assert_eq!(webhook.verify(EVENT, &signed(&sent_at.to_string(), EVENT)).is_ok(), is_fine, "{sent_at}");
    }
    let error = webhook.tolerance(Duration::ZERO).unwrap_err();
    assert!(matches!(&error, Error::Config(_)) && error.to_string().starts_with("tolerance: "), "{error:?}");
    assert!(!format!("{error:?}").contains(&BASE64.encode(secret_key())), "{error:?}");
}

#[test]
fn a_time_is_plain_digits() {
    for timestamp in ["+1796271790", " 1796271790", "1796271790.0", "1796271790 ", "0x6b11", "1\u{0661}", "-1"] {
        assert_eq!(reason(webhook().verify(EVENT, &signed(timestamp, EVENT))), "bad_timestamp", "{timestamp}");
    }
    for timestamp in ["999999999999999", "000001796271790"] {
        let result = webhook().verify(EVENT, &signed(timestamp, EVENT)).map_err(|error| reason::<()>(Err(error)));
        let expected = if timestamp.starts_with('0') { Ok(()) } else { Err("timestamp_out_of_tolerance".to_owned()) };
        assert_eq!(result.map(|_| ()), expected, "{timestamp}");
    }
}

#[test]
fn a_secret_that_signs_nothing_is_refused_and_not_quoted() {
    for secret in ["", " \n", "whsec_", " whsec_ ", "whsec_a-secret", "whsec_====", "whsec_whsec_AAAA", "WHSEC_AAAA"] {
        let error = Webhook::new(secret).unwrap_err();
        assert!(!format!("{error:?} {error}").contains("a-secret"), "{error:?}");
        assert_eq!(reason::<()>(Err(error)), "bad_secret");
    }
}

#[test]
fn no_printed_form_holds_the_secret() {
    let printed = format!("{:?} {:#?}", webhook(), webhook());
    assert!(printed.contains("tolerance: 300s"), "{printed}");
    let numbers = format!("{:?}", secret_key());
    for part in [&BASE64.encode(secret_key())[..8], "ABCDEFGH", numbers.trim_matches(['[', ']'])] {
        assert!(!printed.contains(part), "{printed}");
    }
}

#[test]
fn every_part_of_a_request_is_signed() {
    let good = signed(&NOW.to_string(), EVENT);
    let not_signed = [
        (EVENT.to_vec(), WebhookHeaders { id: "msg_2".into(), ..good.clone() }),
        (EVENT.to_vec(), WebhookHeaders { timestamp: (NOW - 1).to_string(), ..good.clone() }),
        ([EVENT, b" "].concat(), good.clone()),
        (Vec::new(), good.clone()),
    ];
    for (payload, headers) in not_signed {
        assert_eq!(reason(webhook().verify(&payload, &headers)), "no_matching_signature", "{headers:?}");
    }

    let text = good.signature.strip_prefix("v1,").unwrap();
    let short = BASE64.encode(&BASE64.decode(text).unwrap()[..16]);
    for signature in ["v1,".into(), "v1".into(), " ".into(), text.into(), format!("V1,{text}"), format!("v1,{short}")] {
        let headers = WebhookHeaders { signature, ..good.clone() };
        assert_eq!(reason(webhook().verify(EVENT, &headers)), "no_matching_signature", "{headers:?}");
    }
}

#[test]
fn what_is_signed_need_not_be_text() {
    let payload = b"\xff\xfe";
    assert_eq!(reason(event(payload)), "bad_payload"); // the signature is good
}

#[test]
fn large_whole_numbers_come_back_unchanged() {
    let data = r#"{"a":9223372036854775807,"b":[{"c":9007199254740993}]}"#;
    let event = event(format!(r#"{{"type":"x","data":{data}}}"#).as_bytes()).unwrap();
    assert_eq!(json!(event.data).to_string(), data);
    assert_eq!(event.data["a"].as_i64(), Some(i64::MAX));
}

#[test]
fn a_decimal_comes_back_with_the_same_digits() {
    let data = format!(r#"{{"a":{DECIMAL}}}"#);
    let event = event(format!(r#"{{"type":"x","data":{data}}}"#).as_bytes()).unwrap();
    assert_eq!(json!(event.data).to_string(), data);
}

#[test]
fn a_field_of_another_type_reads_as_empty() {
    for payload in [r#"{"type":"x"}"#, r#"{"type":"x","timestamp":7,"data":[1]}"#, r#"{"type":"x","data":null}"#] {
        let event = event(payload.as_bytes()).unwrap();
        assert_eq!((event.timestamp.as_str(), event.data.len(), event.ask, event.run), ("", 0, None, None));
    }
    let payload = json!({"type": "run.ended", "data": {"ask": null, "run": {"id": "r", "seq": "7", "new": 1}}});
    let event = event(payload.to_string().as_bytes()).unwrap();
    let run = event.run.unwrap();
    assert_eq!((run.id.as_str(), run.seq, &run.extra["new"], event.ask), ("r", 0, &json!(1), None));
    assert_eq!(Value::Object(event.data), payload["data"]);
}

#[test]
fn an_answer_that_cannot_be_read_is_no_approval() {
    for options in [json!(["approve", null]), json!(["approve", "deny"]), json!("approve"), json!([["approve"]])] {
        let answer = json!({"answers": {"confirm": {"options": options}}});
        let payload = json!({"type": "ask.answered", "data": {"ask": {"status": "answered", "answer": answer}}});
        let ask = event(payload.to_string().as_bytes()).unwrap().ask.unwrap();
        assert!(!ask.approved(), "{payload}");
    }
}
