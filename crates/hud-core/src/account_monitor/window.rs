use super::metrics::{WindowBudget, WindowBudgetStatus, WindowSampling};
use super::{
    CompletedCycle, QuotaSample, Reading, WindowHistory, WindowOutlook, DAY, HOUR, RESET_TOLERANCE,
    STALE_AFTER,
};
use crate::agents::types::QuotaWindow;
use crate::protocol::AgentKind;

const BUDGET_SLACK_PCT: f64 = 2.0;

pub(super) fn window_duration(agent: AgentKind, label: &str) -> Option<i64> {
    let lower = label.to_ascii_lowercase();
    let matches = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    if matches(&["5h", "5-hour", "5 hour", "five hour"]) {
        Some(5 * HOUR)
    } else if matches(&["7d", "weekly", "7 day", "7-day"]) {
        Some(7 * DAY)
    } else if matches(&["monthly", "30d", "30-day", "30 day"]) || agent == AgentKind::Cursor {
        Some(30 * DAY)
    } else if matches(&["24h", "daily", "1 day", "1-day"]) {
        Some(DAY)
    } else if let Some(ms) = parse_token_duration_ms(&lower) {
        Some(ms)
    } else if matches!(
        agent,
        AgentKind::Copilot
            | AgentKind::Hermes
            | AgentKind::Trae
            | AgentKind::TraeCn
            | AgentKind::Qoder
            | AgentKind::QoderCn
            | AgentKind::QoderWork
            | AgentKind::Devin
            | AgentKind::ZCode
    ) {
        Some(30 * DAY)
    } else {
        None
    }
}

/// Resolves window duration from label/agent, falling back to reset proximity for
/// legacy unlabeled model windows (e.g. Antigravity `Gemini` / `3rd-party`).
pub(super) fn infer_window_duration(
    agent: AgentKind,
    label: &str,
    resets_at_ms: Option<i64>,
    now_ms: i64,
) -> Option<i64> {
    if let Some(span) = window_duration(agent, label) {
        return Some(span);
    }
    if agent == AgentKind::Antigravity {
        if let Some(reset) = resets_at_ms {
            let rem = reset - now_ms;
            if rem > 0 && rem <= 6 * HOUR {
                return Some(5 * HOUR);
            }
            if rem > 6 * HOUR && rem <= 8 * DAY {
                return Some(7 * DAY);
            }
        }
    }
    None
}

fn parse_token_duration_ms(lower: &str) -> Option<i64> {
    for tok in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
        if let Some(num) = tok.strip_suffix('h') {
            if let Ok(h) = num.parse::<i64>() {
                if (1..=720).contains(&h) {
                    return Some(h * HOUR);
                }
            }
        } else if let Some(num) = tok.strip_suffix('d') {
            if let Ok(d) = num.parse::<i64>() {
                if (1..=90).contains(&d) {
                    return Some(d * DAY);
                }
            }
        }
    }
    None
}

fn used_percentage(window: &QuotaWindow) -> Option<f64> {
    window
        .used_pct
        .or_else(|| window.remaining_pct.map(|remaining| 100.0 - remaining))
        .or_else(|| match (window.used, window.limit) {
            (Some(used), Some(limit)) if limit > 0.0 => Some(100.0 * used / limit),
            _ => None,
        })
        .filter(|percent| percent.is_finite())
        .map(|percent| percent.clamp(0.0, 100.0))
}

impl WindowHistory {
    pub(super) fn observe(
        &mut self,
        window: &QuotaWindow,
        at: i64,
        plan: Option<&str>,
        duration: Option<i64>,
    ) -> bool {
        let Some(used) = used_percentage(window) else {
            return false;
        };
        let prev = self.samples.back().copied();
        if prev.is_some_and(|sample| sample.at >= at) {
            return false;
        }

        let reset_changed = match (self.resets_at_ms, window.resets_at_ms) {
            (Some(old), Some(new)) => (old - new).abs() > RESET_TOLERANCE,
            _ => false,
        };
        let fell = prev.is_some_and(|sample| sample.used - used >= 5.0);
        let ended = self.resets_at_ms.is_some_and(|end| at >= end);
        let plan_changed = self.plan.as_deref() != plan;
        let early_reset = fell
            && reset_changed
            && !ended
            && !plan_changed
            && self
                .resets_at_ms
                .is_some_and(|end| end - at > RESET_TOLERANCE)
            && prev.is_some_and(|sample| at - sample.at <= STALE_AFTER);
        if plan_changed || fell || reset_changed || ended {
            if let (Some(last), Some(end), true) = (prev, self.resets_at_ms, ended && !plan_changed)
            {
                self.previous_cycles.push_back(CompletedCycle {
                    plan: self.plan.clone(),
                    peak_pct: self.current_peak,
                    near_reset: duration.is_some_and(|span| end - last.at <= span / 24),
                    duration_ms: duration,
                });
                while self.previous_cycles.len() > 4 {
                    self.previous_cycles.pop_front();
                }
            }
            self.samples.clear();
            self.current_peak = 0.0;
        }
        if early_reset {
            self.early_reset_at_ms = Some(at);
        }
        self.plan = plan.map(str::to_owned);
        self.resets_at_ms = window.resets_at_ms;
        self.current_peak = self.current_peak.max(used);
        self.samples.push_back(Reading { at, used });
        let retention = duration.map_or(2 * HOUR, |span| span.max(2 * HOUR)).min(35 * DAY);
        self.samples.retain(|sample| sample.at >= at - retention);
        while self.samples.len() > 500 {
            self.samples.pop_front();
        }
        early_reset
    }

    /// Thinned sample series (oldest first), at most ~200 points.
    pub(super) fn series(&self, now: i64) -> Vec<QuotaSample> {
        let samples: Vec<QuotaSample> = self
            .samples
            .iter()
            .filter(|sample| sample.at >= now - 35 * DAY)
            .map(|sample| QuotaSample { at_ms: sample.at, used_pct: sample.used })
            .collect();
        if samples.len() <= 200 {
            return samples;
        }
        let stride = samples.len() as f64 / 200.0;
        (0..200)
            .map(|i| samples[(i as f64 * stride) as usize])
            .collect()
    }

    pub(super) fn outlook(
        &self,
        window: &QuotaWindow,
        now: i64,
        duration: Option<i64>,
    ) -> WindowOutlook {
        let mut view = WindowOutlook {
            early_reset_at_ms: self.early_reset_at_ms.filter(|at| now - at <= DAY),
            window_duration_ms: duration,
            ..Default::default()
        };
        let used_now = used_percentage(window).or_else(|| self.samples.back().map(|s| s.used));
        let cycle_bounds = duration
            .zip(window.resets_at_ms)
            .filter(|&(span, end)| span > 0 && now < end && now >= end - span)
            .map(|(span, end)| (end - span, end, span));

        if let (Some((start, _, span)), Some(used)) = (cycle_bounds, used_now) {
            let expected = (((now - start) as f64 / span as f64) * 100.0).clamp(0.0, 100.0);
            let delta = used - expected;
            let status = if delta > BUDGET_SLACK_PCT {
                WindowBudgetStatus::Ahead
            } else if delta < -BUDGET_SLACK_PCT {
                WindowBudgetStatus::Behind
            } else {
                WindowBudgetStatus::OnTrack
            };
            view.budget = Some(WindowBudget {
                expected_used_pct: expected,
                pace_delta_pct: delta,
                status,
            });
        }

        let Some(last) = self.samples.back() else {
            return view;
        };
        let pace_lookback = match duration {
            Some(span) if span >= 28 * DAY => 7 * DAY,
            Some(span) if span >= 7 * DAY => DAY,
            Some(span) => (span / 5).max(HOUR),
            None => 2 * HOUR,
        };
        let cutoff = last.at - pace_lookback;
        let anchor = self
            .samples
            .iter()
            .rev()
            .find(|s| s.at <= cutoff)
            .or_else(|| self.samples.front());
        let burn = anchor.and_then(|first| {
            let elapsed = last.at - first.at;
            (self.samples.len() >= 2 && elapsed >= 5 * 60_000 && now - last.at <= STALE_AFTER)
                .then(|| (last.used - first.used).max(0.0) / (elapsed as f64 / HOUR as f64))
        });
        // A straight-line cycle forecast fills in while recent readings are too few,
        // once 3% of the cycle has elapsed (matching upstream agenthub WINDOW_BASIS_FROM).
        let cycle = cycle_bounds.and_then(|(start, _, span)| {
            let elapsed = last.at.max(now) - start;
            (elapsed >= span * 3 / 100 && elapsed <= span)
                .then(|| last.used / (elapsed as f64 / HOUR as f64))
        });
        view.cycle_estimate = burn.is_none() && cycle.is_some();
        view.burn_pct_per_hour = burn.or(cycle);

        if last.used >= 99.5 {
            view.projected_pct = Some(100.0);
            view.runs_out_before_reset = true;
        } else if let (Some(rate), Some(end)) = (view.burn_pct_per_hour, window.resets_at_ms) {
            if end > now {
                let hours_left = (end - now) as f64 / HOUR as f64;
                view.projected_pct = Some((last.used + rate * hours_left).clamp(0.0, 100.0));
            }
            if rate > 0.0 && last.used < 100.0 {
                let forecast = last
                    .at
                    .saturating_add(((100.0 - last.used) / rate * HOUR as f64).ceil() as i64);
                view.exhaustion_at_ms = (forecast < end).then_some(forecast.max(now));
                view.runs_out_before_reset = view.exhaustion_at_ms.is_some();
            }
        } else if let Some((_, _, span)) = cycle_bounds {
            let required_secs = (span as f64 * 0.03 / 1000.0).max(300.0);
            let elapsed_secs = self
                .samples
                .front()
                .map_or(0.0, |first| (last.at - first.at).max(0) as f64 / 1000.0);
            view.sampling = Some(WindowSampling {
                elapsed_secs,
                required_secs,
                after_reset: !self.previous_cycles.is_empty(),
            });
        }
        view
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(used: f64, end: i64) -> QuotaWindow {
        QuotaWindow {
            label: "5h Session".into(),
            used_pct: Some(used),
            remaining_pct: None,
            used: None,
            limit: None,
            unit: None,
            resets_at_ms: Some(end),
        }
    }

    #[test]
    fn early_reset_uses_a_fresh_drop_and_a_changed_future_boundary() {
        let mut history = WindowHistory::default();
        let at = HOUR;
        let old_end = at + HOUR;
        let new_end = old_end + HOUR;
        let span = Some(5 * HOUR);
        assert!(!history.observe(&window(65.0, old_end), at, Some("pro"), span));
        assert!(history.observe(&window(1.0, new_end), at + 60_000, Some("pro"), span));
        assert!(!history.observe(&window(1.0, new_end), at + 120_000, Some("pro"), span));
        assert_eq!(history.samples.len(), 2);
        assert!(history.previous_cycles.is_empty());
    }

    #[test]
    fn forecast_prefers_fresh_samples_and_excludes_the_next_cycle() {
        let mut history = WindowHistory::default();
        let end = 5 * HOUR;
        let mut meter = window(20.0, end);
        history.observe(&meter, HOUR, None, Some(end));
        assert!(history.outlook(&meter, HOUR, Some(end)).cycle_estimate);
        meter.used_pct = Some(25.0);
        history.observe(&meter, HOUR + 150_000, None, Some(end));
        meter.used_pct = Some(30.0);
        history.observe(&meter, HOUR + 300_000, None, Some(end));
        let outlook = history.outlook(&meter, HOUR + 300_000, Some(end));
        assert!(!outlook.cycle_estimate);
        assert_eq!(outlook.burn_pct_per_hour, Some(120.0));
        assert_eq!(outlook.exhaustion_at_ms, Some(6_000_000));
    }
}
