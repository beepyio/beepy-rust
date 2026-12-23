// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! The parts of the API, each with its calls. A [`Beepy`](crate::Beepy) client gives them.

mod asks;
mod channels;
mod key;
mod posts;
mod runs;

pub use asks::Asks;
pub use channels::Channels;
pub use key::Key;
pub use posts::Posts;
pub use runs::Runs;
