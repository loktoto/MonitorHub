//! Optional sustained temperature alerts with hysteresis recovery.
//!
//! The alert is advisory only: it never changes fan speed, clocks or test
//! behaviour. It requires a fresh, trusted reading and a sustained breach so a
//! single sensor spike cannot flip the state. Missing readings are not zeros.

use std::time::{Duration, Instant};

const RECOVERY_HOLD: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Warning,
    Critical,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Severity::Warning => "WARNING",
            Severity::Critical => "CRITICAL",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Threshold {
    pub celsius: f32,
    pub hold: Duration,
    pub severity: Severity,
}

impl Threshold {
    /// Rejects values that cannot represent a useful, sustained temperature limit.
    pub fn is_valid(self) -> bool {
        self.celsius.is_finite()
            && (30.0..=125.0).contains(&self.celsius)
            && self.hold >= Duration::from_secs(1)
            && self.hold <= Duration::from_secs(120)
    }
}

/// Tracks a run's consecutive hot telemetry samples independently of rendering.
#[derive(Default)]
pub struct ThermalStop {
    latest_sample: Option<Instant>,
    hot_since: Option<Instant>,
}

impl ThermalStop {
    pub fn observe(
        &mut self,
        sample_at: Instant,
        temperature: Option<f32>,
        rule: Threshold,
        fresh_for: Duration,
    ) -> bool {
        if self.latest_sample.is_some_and(|at| sample_at <= at) {
            return false;
        }
        if self
            .latest_sample
            .is_some_and(|at| sample_at.duration_since(at) >= fresh_for)
        {
            self.hot_since = None;
        }
        self.latest_sample = Some(sample_at);
        if !rule.is_valid() || !temperature.is_some_and(|v| v.is_finite() && v >= rule.celsius) {
            self.hot_since = None;
            return false;
        }
        let since = *self.hot_since.get_or_insert(sample_at);
        sample_at.duration_since(since) >= rule.hold
    }
}

#[derive(Default)]
pub struct Monitor {
    rule: Option<Threshold>,
    latest_sample: Option<Instant>,
    breached_since: Option<Instant>,
    active_since: Option<Instant>,
    recovered_since: Option<Instant>,
    peak_celsius: Option<f32>,
}

impl Monitor {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn active_since(&self) -> Option<Instant> {
        self.active_since
    }

    pub fn peak_celsius(&self) -> Option<f32> {
        self.peak_celsius
    }

    fn reset_streaks(&mut self) {
        self.breached_since = None;
        self.active_since = None;
        self.recovered_since = None;
    }

    /// Returns true when a fresh telemetry sample completes a hot streak.
    pub fn observe(
        &mut self,
        sample_at: Option<Instant>,
        temperature: Option<f32>,
        rule: Threshold,
        fresh_for: Duration,
    ) -> bool {
        if self.rule != Some(rule) {
            self.rule = Some(rule);
            self.latest_sample = None;
            self.reset_streaks();
        }
        let Some(sample_at) = sample_at else {
            self.reset_streaks();
            return false;
        };
        if let Some(previous) = self.latest_sample {
            if sample_at <= previous {
                return false;
            }
            if sample_at.duration_since(previous) >= fresh_for {
                self.reset_streaks();
            }
        }
        self.latest_sample = Some(sample_at);

        let temperature = temperature.filter(|value| value.is_finite());
        if let Some(value) = temperature.filter(|value| *value > 0.0) {
            self.peak_celsius = Some(self.peak_celsius.map_or(value, |peak| peak.max(value)));
        }
        let Some(value) = temperature.filter(|_| rule.is_valid()) else {
            self.reset_streaks();
            return false;
        };
        if value >= rule.celsius {
            self.recovered_since = None;
            let breached = *self.breached_since.get_or_insert(sample_at);
            if self.active_since.is_none() && sample_at.duration_since(breached) >= rule.hold {
                self.active_since = Some(sample_at);
                return true;
            }
        } else {
            self.breached_since = None;
            if self.active_since.is_some() {
                let recovered = *self.recovered_since.get_or_insert(sample_at);
                if sample_at.duration_since(recovered) >= RECOVERY_HOLD {
                    self.active_since = None;
                    self.recovered_since = None;
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule() -> Threshold {
        Threshold {
            celsius: 80.0,
            hold: Duration::from_secs(3),
            severity: Severity::Warning,
        }
    }

    #[test]
    fn thermal_stop_requires_distinct_hot_samples_without_a_gap() {
        let start = Instant::now();
        let mut stop = ThermalStop::default();
        let fresh_for = Duration::from_secs(2);
        let mut observe = |second, temperature| {
            stop.observe(
                start + Duration::from_secs(second),
                temperature,
                rule(),
                fresh_for,
            )
        };
        assert!(!observe(0, Some(90.0)));
        assert!(!observe(0, Some(90.0)));
        assert!(!observe(1, Some(90.0)));
        assert!(!observe(3, Some(90.0)));
        assert!(!observe(4, None));
        assert!(!observe(5, Some(90.0)));
        assert!(!observe(6, Some(70.0)));
        assert!(!observe(7, Some(90.0)));
        assert!(!observe(8, Some(90.0)));
        assert!(!observe(9, Some(90.0)));
        assert!(observe(10, Some(90.0)));
    }

    #[test]
    fn short_spikes_do_not_trigger_but_sustained_heat_does() {
        let now = Instant::now();
        let mut monitor = Monitor::default();
        let mut observe = |second, temperature| {
            monitor.observe(
                Some(now + Duration::from_secs(second)),
                Some(temperature),
                rule(),
                Duration::from_secs(2),
            )
        };
        assert!(!observe(0, 95.0));
        assert!(!observe(1, 20.0));
        assert!(!observe(2, 95.0));
        assert!(!observe(3, 95.0));
        assert!(!observe(4, 95.0));
        assert!(!observe(4, 100.0));
        assert!(!observe(3, 10.0));
        assert!(observe(5, 95.0));
        assert_eq!(monitor.peak_celsius(), Some(95.0));
    }

    #[test]
    fn missing_samples_pause_the_streak_and_clear_an_active_alert() {
        let now = Instant::now();
        let mut monitor = Monitor::default();
        let fresh_for = Duration::from_secs(2);
        for second in 0..4 {
            monitor.observe(
                Some(now + Duration::from_secs(second)),
                Some(90.0),
                rule(),
                fresh_for,
            );
        }
        assert!(monitor.active_since().is_some());
        assert!(!monitor.observe(None, None, rule(), fresh_for));
        assert!(!monitor.observe(Some(now + rule().hold), Some(90.0), rule(), fresh_for));
        assert!(monitor.active_since().is_none());
    }

    #[test]
    fn a_sampling_gap_starts_a_new_streak() {
        let now = Instant::now();
        let mut monitor = Monitor::default();
        let fresh_for = Duration::from_secs(3);
        for second in [0, 1, 4, 5, 6] {
            assert!(!monitor.observe(
                Some(now + Duration::from_secs(second)),
                Some(95.0),
                rule(),
                fresh_for,
            ));
        }
        assert!(monitor.observe(
            Some(now + Duration::from_secs(7)),
            Some(95.0),
            rule(),
            fresh_for,
        ));
    }

    #[test]
    fn changing_the_limit_restarts_an_existing_streak() {
        let now = Instant::now();
        let mut monitor = Monitor::default();
        let fresh_for = Duration::from_secs(4);
        monitor.observe(Some(now), Some(95.0), rule(), fresh_for);
        let changed = Threshold {
            celsius: 90.0,
            ..rule()
        };
        assert!(!monitor.observe(Some(now + rule().hold), Some(95.0), changed, fresh_for));
        assert!(monitor.observe(Some(now + rule().hold * 2), Some(95.0), changed, fresh_for));
    }

    #[test]
    fn cold_samples_clear_after_a_recovery_delay() {
        let now = Instant::now();
        let mut monitor = Monitor::default();
        let fresh_for = Duration::from_secs(2);
        for second in 0..4 {
            monitor.observe(
                Some(now + Duration::from_secs(second)),
                Some(90.0),
                rule(),
                fresh_for,
            );
        }
        for second in [4, 4, 5] {
            monitor.observe(
                Some(now + Duration::from_secs(second)),
                Some(70.0),
                rule(),
                fresh_for,
            );
        }
        assert!(monitor.active_since().is_some());
        monitor.observe(
            Some(now + Duration::from_secs(6)),
            Some(70.0),
            rule(),
            fresh_for,
        );
        assert!(monitor.active_since().is_none());
    }

    #[test]
    fn invalid_rules_cannot_fire() {
        let now = Instant::now();
        let mut monitor = Monitor::default();
        let mut bad = rule();
        bad.celsius = f32::NAN;
        assert!(!monitor.observe(Some(now), Some(200.0), bad, Duration::from_secs(2)));
        assert!(monitor.active_since().is_none());
    }
}
