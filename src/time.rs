// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::time::{Duration, Instant, SystemTime};

/// Where the SDK sleeps and reads the time. The time limit of a request is not here: it is always real.
pub(crate) enum Clock {
    /// The time since the client was made, which no change of the system clock moves.
    Real(Instant),
    #[cfg(feature = "testing")]
    Fake(std::sync::Arc<crate::testing::Script>),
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
            #[cfg(feature = "testing")]
            Self::Fake(script) => script.now(),
            #[cfg(beepy_kit)]
            Self::Kit(time) => time.now(),
        }
    }

    pub(crate) async fn sleep(&self, wait: Duration) {
        match self {
            Self::Real(_) => tokio::time::sleep(wait).await,
            #[cfg(feature = "testing")]
            Self::Fake(script) => script.sleep(wait).await,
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

/// Writes seconds since 1970 as the API writes a time, such as `2026-12-03T04:22:40Z`.
#[cfg(feature = "testing")]
pub(crate) fn date_time(seconds: u64) -> String {
    let (days, second) = (seconds / 86_400, seconds % 86_400);
    // Counts in years that begin in March, so that a leap day is the last day of its year.
    let days = days + 719_468; // from March 1 of the year 0
    let (era, day) = (days / 146_097, days % 146_097); // of 400 years
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (month, next_year) = if month < 10 { (month + 3, 0) } else { (month - 9, 1) };
    let year = era * 400 + year + next_year;
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", second / 3600, second / 60 % 60, second % 60)
}

#[cfg(all(test, feature = "testing"))]
mod tests {
    use super::date_time;

    #[test]
    fn a_time_is_written_as_the_api_does() {
        for (seconds, text) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_399, "2000-02-28T23:59:59Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (951_868_800, "2000-03-01T00:00:00Z"),
            (1_796_271_760, "2026-12-03T04:22:40Z"),
            (1_830_297_599, "2027-12-31T23:59:59Z"),
            (1_835_395_200, "2028-02-29T00:00:00Z"),
            (4_107_542_400, "2100-03-01T00:00:00Z"),
        ] {
            assert_eq!(date_time(seconds), text);
        }
    }
}
