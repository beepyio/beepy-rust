// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::time::Duration;

use beepy::Beepy;

use crate::support::{KEY, Server, is_child_with, network_reason, ok};

/// The proxy of the environment, which this process reads when a client is made.
fn proxy_of(test: &str, port: u16) -> bool {
    let proxy = format!("http://127.0.0.1:{port}");
    let names = ["HTTP_PROXY", "http_proxy", "HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"];
    is_child_with(test, &names.map(|name| (name, proxy.as_str())))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_to_this_machine_uses_no_proxy() {
    // The proxy is a port where nobody listens, so a call that goes there fails.
    if !proxy_of("proxy::a_call_to_this_machine_uses_no_proxy", 9) {
        return;
    }
    let answer = ok(r#"{"id":"p"}"#);
    let four = Server::on("127.0.0.1", answer.as_str(), Duration::ZERO).await;
    let six = Server::on("::1", answer.as_str(), Duration::ZERO).await;
    for (host, port) in
        [("127.0.0.1", four.port), ("localhost", four.port), ("LOCALHOST", four.port), ("[::1]", six.port)]
    {
        let beepy = Beepy::builder(KEY).base_url(&format!("http://{host}:{port}")).max_tries(1).build().unwrap();
        assert_eq!(beepy.posts().get("p").await.unwrap().id, "p", "{host}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_to_another_host_uses_the_proxy_and_hides_the_key_from_it() {
    let test = "proxy::a_call_to_another_host_uses_the_proxy_and_hides_the_key_from_it";
    let proxy = Server::start("HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\n\r\n", Duration::ZERO).await;
    if proxy_of(test, proxy.port) {
        let beepy = Beepy::builder(KEY).base_url("https://api.example.invalid").max_tries(1).build().unwrap();
        network_reason(beepy.posts().get("p").await);
        return;
    }
    let heard = proxy.heard();
    assert_eq!(heard.len(), 1);
    assert!(heard[0].starts_with("CONNECT api.example.invalid:443 ") && !heard[0].contains(KEY), "{}", heard[0]);
}
