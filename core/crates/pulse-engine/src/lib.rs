#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented,
        clippy::indexing_slicing
    )
)]
pub use pulse_model::*;
pub mod adaptive_refresh;
pub mod agent_activity;
pub mod agent_turn;
pub mod balance_ring;
pub mod budget_estimate;
pub mod burn_rate;
pub mod compression;
pub mod connection_diagnostic;
pub mod console_history;
pub mod elsewhere_watch;
pub mod money;
pub mod outage_memory;
pub mod prices;
pub mod prompt_cache;
pub mod pulse_extension;
pub mod quota_history;
pub mod recap_notice;
pub mod recorded_http;
pub mod reset_reminders;
pub mod reset_watch;
pub mod response_log;
pub mod service_history;
pub mod service_status;
pub mod tokens;
pub mod usage_alerts;
pub mod usage_cache;
pub mod usage_ledger;
pub mod usage_report;
pub mod usage_store;
pub mod usage_store_pacing;
pub mod window_primer;
pub use money::*;
pub use prices::*;
pub use tokens::*;

/// Foundation's default Codable date is measured from 2001, unlike API timestamps.
pub mod swift_date {
    use super::Instant;
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn unix(seconds: f64) -> Option<Instant> {
        if !seconds.is_finite() {
            return None;
        }
        let whole = seconds.floor();
        let nanos = ((seconds - whole) * 1e9).round() as u32;
        Instant::from_timestamp(
            (whole as i64).checked_add(i64::from(nanos / 1_000_000_000))?,
            nanos % 1_000_000_000,
        )
    }
    /// A Foundation date, seconds since 2001. Split before the epochs are
    /// added, which would round the fraction away: a `Date` read here and
    /// written back is the same `Date`.
    pub fn reference(seconds: f64) -> Option<Instant> {
        if !seconds.is_finite() {
            return None;
        }
        let at = unix(seconds)?;
        Instant::from_timestamp(
            at.timestamp().checked_add(978307200)?,
            at.timestamp_subsec_nanos(),
        )
    }
    pub fn serialize<S: Serializer>(at: &Instant, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_f64(
            (at.timestamp() - 978307200) as f64 + f64::from(at.timestamp_subsec_nanos()) / 1e9,
        )
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Instant, D::Error> {
        reference(f64::deserialize(d)?).ok_or_else(|| serde::de::Error::custom("date out of range"))
    }
}
