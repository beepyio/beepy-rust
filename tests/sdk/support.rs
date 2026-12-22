// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::env;
use std::pin::Pin;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use beepy::kit::{self, Time};
use beepy::{BeepyBuilder, Error};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;

/// Made up.
pub const KEY: &str = "bpy_test_example_key";

/// A server on this machine that notes what it hears and gives every connection the same bytes.
pub struct Server {
    pub port: u16,
    heard: Arc<Mutex<Vec<String>>>,
}

impl Server {
    /// Writes the answer and closes the connection, or keeps it open and silent for `then_silent`.
    pub async fn start(answer: impl Into<Vec<u8>>, then_silent: Duration) -> Self {
        Self::on("127.0.0.1", answer, then_silent).await
    }

    pub async fn on(host: &str, answer: impl Into<Vec<u8>>, then_silent: Duration) -> Self {
        let listener = TcpListener::bind((host, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let (notes, answer) = (Arc::clone(&heard), answer.into());
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let (notes, answer) = (Arc::clone(&notes), answer.clone());
                tokio::spawn(async move {
                    let request = request_on(&mut stream).await;
                    notes.lock().unwrap().push(request);
                    let _ = stream.write_all(&answer).await;
                    tokio::time::sleep(then_silent).await;
                });
            }
        });
        Self { port, heard }
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub fn heard(&self) -> Vec<String> {
        self.heard.lock().unwrap().clone()
    }
}

/// Reads one request, as far as its length says.
pub async fn request_on(stream: &mut (impl AsyncRead + AsyncWrite + Unpin)) -> String {
    let mut request = Vec::new();
    loop {
        let mut part = [0; 4096];
        let read = stream.read(&mut part).await.unwrap_or(0);
        request.extend_from_slice(&part[..read]);
        let text = String::from_utf8_lossy(&request);
        let whole = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
            let length = head.lines().find_map(|line| line.strip_prefix("content-length: "));
            body.len() >= length.map_or(0, |length| length.parse().unwrap())
        });
        if whole || read == 0 {
            return text.into_owned();
        }
    }
}

pub fn ok(body: &str) -> String {
    format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len())
}

/// Lets the client sleep in no time.
pub fn without_waiting(builder: BeepyBuilder) -> BeepyBuilder {
    struct NoTime;
    impl Time for NoTime {
        fn sleep(&self, _: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
            Box::pin(async {})
        }
        fn now(&self) -> Duration {
            Duration::ZERO
        }
    }
    kit::with_time(builder, Arc::new(NoTime))
}

pub fn network_reason<T: std::fmt::Debug>(result: Result<T, Error>) -> String {
    match result {
        Err(Error::Network(error)) => error.reason,
        other => panic!("no network error: {other:?}"),
    }
}

/// Runs a test again in a process of its own with these variables, because a variable belongs to the whole process.
/// Returns true in that process, which then does the work.
pub fn is_child_with(test: &str, variables: &[(&str, &str)]) -> bool {
    const MARK: &str = "BEEPY_TEST_CHILD";
    if env::var_os(MARK).is_some() {
        return true;
    }
    let mut child = Command::new(env::current_exe().unwrap());
    child.args(["--exact", test, "--nocapture"]).env(MARK, "1");
    for name in ["BEEPY_API_KEY", "BEEPY_API_URL", "NO_PROXY", "no_proxy"] {
        child.env_remove(name);
    }
    let output = child.envs(variables.iter().copied()).output().unwrap();
    let printed = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && printed.contains("1 passed"),
        "{printed}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    false
}
