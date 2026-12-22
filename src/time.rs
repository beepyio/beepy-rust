// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::time::{Duration, Instant, SystemTime};

/// Where the SDK sleeps and reads the time. The time limit of a request is not here: it is always real.
pub(crate) enum Clock {
    /// The time since the client was made, which no change of the system clock moves.
    Real(Instant),
    #[cfg(beepy_kit)]
    Kit(std::sync::Arc<dyn crate::kit::Time>),
}

impl Clock {
    pub(crate) fn real() -> Self {
        Self::Real(Instant::now())
    }

    pub(crate) fn now(&self) -> Duration {
        match self {
            Self::Real(start) => start.elapsed(),
            #[cfg(beepy_kit)]
            Self::Kit(time) => time.now(),
        }
    }

    pub(crate) async fn sleep(&self, wait: Duration) {
        match self {
            Self::Real(_) => tokio::time::sleep(wait).await,
            #[cfg(beepy_kit)]
            Self::Kit(time) => time.sleep(wait).await,
        }
    }
}

/// The time of day, which the time in a webhook event is compared with.
#[derive(Debug, Clone, Copy)]
pub(crate) enum WallClock {
    Real,
    #[cfg(beepy_kit)]
    Kit(Duration),
}

impl WallClock {
    /// The time since 1970. A clock that stands before it reads as 0, far from every event.
    pub(crate) fn now(self) -> Duration {
        match self {
            Self::Real => SystemTime::UNIX_EPOCH.elapsed().unwrap_or_default(),
            #[cfg(beepy_kit)]
            Self::Kit(now) => now,
        }
    }
}
