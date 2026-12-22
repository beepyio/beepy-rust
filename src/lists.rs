// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! The lists of values. All are open: the API may add a value at any time, and it is kept as it came.

use serde::{Serialize, Serializer};
use serde_json::Value;

use crate::read::Read;

macro_rules! open_list {
    ($(#[$about:meta])* $list:ident { $($(#[$what:meta])* $name:ident = $value:literal,)* }) => {
        $(#[$about])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum $list {
            $($(#[$what])* $name,)*
            /// A value this release has no name for.
            Unknown(String),
        }

        impl $list {
            /// The value as the API writes it.
            #[must_use]
            pub fn as_str(&self) -> &str {
                match self {
                    $(Self::$name => $value,)*
                    Self::Unknown(value) => value,
                }
            }
        }

        /// Any value of the API, also one this release has no name for.
        impl From<&str> for $list {
            fn from(value: &str) -> Self {
                match value {
                    $($value => Self::$name,)*
                    _ => Self::Unknown(value.to_owned()),
                }
            }
        }

        impl Serialize for $list {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl Read for $list {
            fn empty() -> Self {
                Self::Unknown(String::new())
            }

            fn read(value: Value, _: &mut bool) -> Option<Self> {
                value.as_str().map(Self::from)
            }
        }
    };
}

open_list! {
    /// How loud a post or an ask is.
    Priority {
        /// `low`
        Low = "low",
        /// `normal`
        Normal = "normal",
        /// `urgent`
        Urgent = "urgent",
    }
}

open_list! {
    /// What a post or an ask means. It never changes the delivery.
    Tone {
        /// `neutral`
        Neutral = "neutral",
        /// `info`
        Info = "info",
        /// `success`
        Success = "success",
        /// `warning`
        Warning = "warning",
        /// `error`
        Error = "error",
    }
}

open_list! {
    /// Whether a post still needs somebody.
    PostStatus {
        /// `open`
        Open = "open",
        /// `resolved`
        Resolved = "resolved",
    }
}

open_list! {
    /// Where an ask stands.
    AskStatus {
        /// `pending`: nobody answered yet.
        Pending = "pending",
        /// `answered`
        Answered = "answered",
        /// `expired`: nobody answered in time.
        Expired = "expired",
        /// `cancelled`: it was taken back.
        Cancelled = "cancelled",
    }
}

open_list! {
    /// Where a run stands.
    RunStatus {
        /// `running`
        Running = "running",
        /// `succeeded`
        Succeeded = "succeeded",
        /// `failed`
        Failed = "failed",
        /// `cancelled`
        Cancelled = "cancelled",
        /// `stale`: nothing was heard of it for too long.
        Stale = "stale",
    }
}

open_list! {
    /// How a run ended.
    RunResult {
        /// `succeeded`
        Succeeded = "succeeded",
        /// `failed`
        Failed = "failed",
        /// `cancelled`
        Cancelled = "cancelled",
    }
}

open_list! {
    /// What the body of a post or an ask is.
    BodyType {
        /// `text`
        Text = "text",
        /// `json`
        Json = "json",
        /// `xml`
        Xml = "xml",
        /// `form`
        Form = "form",
        /// `log`
        Log = "log",
        /// `markdown`
        Markdown = "markdown",
        /// `diff`
        Diff = "diff",
        /// `ndjson`: a JSON value on each line.
        Ndjson = "ndjson",
        /// `code`
        Code = "code",
        /// `csv`
        Csv = "csv",
    }
}

open_list! {
    /// How a channel takes posts.
    ChannelType {
        /// `api`
        Api = "api",
        /// `webhook`
        Webhook = "webhook",
        /// `form`
        Form = "form",
        /// `email`
        Email = "email",
        /// `agent`
        Agent = "agent",
        /// `connect`
        Connect = "connect",
        /// `app`
        App = "app",
    }
}

open_list! {
    /// Whether anybody gets what a key sends.
    KeyMode {
        /// `live`
        Live = "live",
        /// `test`: nobody gets it.
        Test = "test",
    }
}

open_list! {
    /// How a wait for an answer ended: the status of the ask, or `Open`.
    WaitEnd {
        /// `answered`
        Answered = "answered",
        /// `expired`: nobody answered in time.
        Expired = "expired",
        /// `cancelled`: the ask was taken back.
        Cancelled = "cancelled",
        /// `open`: the time limit of the wait passed, and the ask can still be answered.
        Open = "open",
    }
}
