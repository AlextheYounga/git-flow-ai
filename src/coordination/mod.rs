pub(crate) mod activity;
pub(crate) mod agents;
pub(crate) mod hook;
pub(crate) mod messages;
pub(crate) mod notice;
pub(crate) mod overlap;

use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX))
}
