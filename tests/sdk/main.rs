// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! What the shared test kit cannot see: options, connections that go wrong, certificates, proxies. It judges the rest.

mod answers;
mod client;
mod connection;
mod details;
mod https;
mod new_ask;
mod proxy;
mod readme;
mod support;
#[cfg(feature = "testing")]
mod testing;
mod webhook;
