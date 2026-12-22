//! How long to wait before asking again on automatic refresh. Mirrors Swift's
//! `AdaptiveRefresh`.
use crate::Instant;

pub const FLOOR: f64 = 120.;
pub const CEILING: f64 = 1800.;
pub const UNWATCHED_CEILING: f64 = 300.;

#[derive(Clone, Debug, PartialEq)]
pub struct Signals {
    pub last_agent_activity: Option<Instant>,
    pub last_change: Option<Instant>,
    pub last_looked: Option<Instant>,
    pub is_panel_visible: bool,
    pub is_constrained: bool,
}

impl Default for Signals {
    fn default() -> Self {
        Self {
            last_agent_activity: None,
            last_change: None,
            last_looked: None,
            is_panel_visible: true,
            is_constrained: false,
        }
    }
}

pub fn interval(signals: &Signals, is_watched: bool, now: Instant) -> f64 {
    if signals.is_constrained {
        return CEILING;
    }
    if !signals.is_panel_visible {
        return CEILING;
    }
    let cap = if is_watched {
        CEILING
    } else {
        UNWATCHED_CEILING
    };
    let ages: Vec<f64> = [
        signals.last_agent_activity,
        signals.last_change,
        signals.last_looked,
    ]
    .into_iter()
    .flatten()
    .map(|at| (now - at).as_seconds_f64())
    .filter(|age| *age >= 0.)
    .collect();
    let Some(quiet) = ages.into_iter().reduce(f64::min) else {
        return cap;
    };
    let wait = if quiet < 5. * 60. {
        FLOOR
    } else if quiet < 60. * 60. {
        300.
    } else if quiet < 4. * 60. * 60. {
        900.
    } else {
        CEILING
    };
    wait.min(cap)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Instant {
        Instant::from_timestamp(1_800_000_000, 0).unwrap_or(Instant::UNIX_EPOCH)
    }

    fn quiet(seconds: f64) -> Signals {
        Signals {
            last_change: Some(now() - chrono::TimeDelta::milliseconds((seconds * 1000.) as i64)),
            ..Signals::default()
        }
    }

    fn interval_for(signals: &Signals, is_watched: bool) -> f64 {
        interval(signals, is_watched, now())
    }

    // RefreshPacingTests.watchedProvidersReachTheCeiling
    #[test]
    fn watched_providers_reach_the_ceiling() {
        assert_eq!(interval_for(&quiet(6. * 3600.), true), CEILING);
    }

    // RefreshPacingTests.unwatchedProvidersAreCapped
    #[test]
    fn unwatched_providers_are_capped() {
        let wait = interval_for(&quiet(6. * 3600.), false);
        assert_eq!(wait, UNWATCHED_CEILING);
        assert!(wait < CEILING);
    }

    // RefreshPacingTests.silenceIsCapped
    #[test]
    fn silence_is_capped() {
        assert_eq!(interval_for(&Signals::default(), false), UNWATCHED_CEILING);
        assert_eq!(interval_for(&Signals::default(), true), CEILING);
    }

    // RefreshPacingTests.theCapOnlyLowers
    #[test]
    fn the_cap_only_lowers() {
        for age in [60., 300., 1_800., 4. * 3600., 24. * 3600.] {
            let watched = interval_for(&quiet(age), true);
            let unwatched = interval_for(&quiet(age), false);
            assert!(unwatched <= watched, "quiet for {age}s");
        }
    }

    // RefreshPacingTests.machineStateOutranksTheCap
    #[test]
    fn machine_state_outranks_the_cap() {
        let mut hidden = quiet(60.);
        hidden.is_panel_visible = false;
        assert_eq!(interval_for(&hidden, false), CEILING);
        let mut constrained = quiet(60.);
        constrained.is_constrained = true;
        assert_eq!(interval_for(&constrained, false), CEILING);
    }
}
