// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::env;
use std::pin::Pin;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use beepy::kit::{self, Time};
use beepy::{AskCreate, AskQuestion, BeepyBuilder, Error};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::AbortHandle;

/// Made up.
pub const KEY: &str = "bpy_test_example_key";

/// The fields of [`ask_x`] in an answer of the API.
pub const ASK_X: &str = r#""title":"x","questions":[{"key":"confirm"}]"#;

/// A number whose last digit changes when it is not read exactly.
pub const DECIMAL: &str = "985.6906946328695";

/// A small ask.
pub fn ask_x() -> AskCreate {
    AskCreate::new("x", [AskQuestion::new("confirm")])
}

/// A server on this machine that notes what it hears and answers with fixed bytes.
pub struct Server {
    pub port: u16,
    heard: Arc<Mutex<Vec<String>>>,
    accepting: AbortHandle,
}

impl Drop for Server {
    /// Closes the port, so a test with many servers stays within the number of files a process may open.
    fn drop(&mut self) {
        self.accepting.abort();
    }
}

impl Server {
    /// Writes the answer and closes the connection, or keeps it open and silent for `then_silent`.
    pub async fn start(answer: impl AsRef<[u8]>, then_silent: Duration) -> Self {
        Self::on("127.0.0.1", &[answer], then_silent).await
    }

    /// Gives each connection the next answer, and the last one to all that follow.
    pub async fn in_turn(answers: &[String]) -> Self {
        Self::on("127.0.0.1", answers, Duration::ZERO).await
    }

    pub async fn on(host: &str, answers: &[impl AsRef<[u8]>], then_silent: Duration) -> Self {
        let answers: Vec<Vec<u8>> = answers.iter().map(|answer| answer.as_ref().to_vec()).collect();
        let listener = TcpListener::bind((host, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let notes = Arc::clone(&heard);
        let accepting = tokio::spawn(async move {
            for number in 0..usize::MAX {
                let (mut stream, _) = listener.accept().await.unwrap();
                let (notes, answer) = (Arc::clone(&notes), answers[number.min(answers.len() - 1)].clone());
                tokio::spawn(async move {
                    let request = request_on(&mut stream).await;
                    notes.lock().unwrap().push(request);
                    let _ = stream.write_all(&answer).await;
                    tokio::time::sleep(then_silent).await;
                });
            }
        })
        .abort_handle();
        Self { port, heard, accepting }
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
    answer("200 OK", "", body)
}

/// An answer with more headers, each with its line break.
pub fn answer(status: &str, headers: &str, body: &str) -> String {
    let length = if status.starts_with("204") { String::new() } else { format!("content-length: {}\r\n", body.len()) };
    format!("HTTP/1.1 {status}\r\n{headers}{length}connection: close\r\n\r\n{body}")
}

/// Lets the client sleep in no time: only its clock moves.
pub fn without_waiting(builder: BeepyBuilder) -> BeepyBuilder {
    struct NoTime(Mutex<Duration>);
    impl Time for NoTime {
        fn sleep(&self, wait: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
            Box::pin(async move { *self.0.lock().unwrap() += wait })
        }
        fn now(&self) -> Duration {
            *self.0.lock().unwrap()
        }
    }
    kit::with_time(builder, Arc::new(NoTime(Mutex::new(Duration::ZERO))))
}

/// The status and the code of an API error.
pub fn api_error<T: std::fmt::Debug>(result: Result<T, Error>) -> (i64, String) {
    match result {
        Err(Error::Api(error)) => (error.status, error.code),
        other => panic!("no API error: {other:?}"),
    }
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
