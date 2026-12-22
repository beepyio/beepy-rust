// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! Hands the version of the compiler to the crate, which names it in the `User-Agent`.

use std::env;
use std::process::Command;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let version = compiler_version().unwrap_or_else(|| "0.0".to_owned());
    println!("cargo::rustc-env=BEEPY_RUST_VERSION={version}");
}

/// `1.100` from `rustc 1.100.1 (20ddd0171 2026-11-25)`.
fn compiler_version() -> Option<String> {
    let output = Command::new(env::var_os("RUSTC")?).arg("--version").output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let mut parts = text.split_whitespace().nth(1)?.split('.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next()?.parse().ok()?;
    Some(format!("{major}.{minor}"))
}
