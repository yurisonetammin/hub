//! Pure WebView2 page-recovery backoff state machine (OS/Tauri-independent).
use std::time::{Duration, Instant};

pub enum PageEvent {
    Lost(&'static str),
    Loaded(bool),
}

pub const RECOVERY_WAITS: [Duration; 5] = [
    Duration::ZERO,
    Duration::from_secs(5),
    Duration::from_secs(30),
    Duration::from_secs(120),
    Duration::from_secs(600),
];
pub const RECOVERY_SETTLED: Duration = Duration::from_secs(600);
pub const RECOVERY_LOAD_LIMIT: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct PageState {
    pub lost: bool,
    reloading: bool,
    attempt: u64,
    losses: usize,
    up_since: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Finished {
    Back,
    Failed,
    Ignored,
}

impl PageState {
    pub fn lose(&mut self, now: Instant) -> Option<Duration> {
        if self.lost && !self.reloading {
            return None;
        }
        if self
            .up_since
            .is_some_and(|since| now.duration_since(since) >= RECOVERY_SETTLED)
        {
            self.losses = 0;
        }
        let wait = RECOVERY_WAITS[self.losses.min(RECOVERY_WAITS.len() - 1)];
        self.losses += 1;
        self.lost = true;
        self.reloading = false;
        self.up_since = None;
        Some(wait)
    }

    pub fn start_reload(&mut self) -> Option<u64> {
        if !self.lost || self.reloading {
            return None;
        }
        self.reloading = true;
        self.attempt += 1;
        Some(self.attempt)
    }

    pub fn overdue(&self, attempt: u64) -> bool {
        self.lost && self.reloading && self.attempt == attempt
    }

    pub fn finish(&mut self, success: bool, now: Instant) -> Finished {
        if !self.lost {
            if success {
                self.up_since.get_or_insert(now);
            }
            return Finished::Ignored;
        }
        if !self.reloading {
            return Finished::Ignored;
        }
        if !success {
            return Finished::Failed;
        }
        self.lost = false;
        self.reloading = false;
        self.up_since = Some(now);
        Finished::Back
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_losses_follow_exponential_backoff() {
        let start = Instant::now();
        let mut page = PageState::default();
        let mut waits = Vec::new();
        for step in 0..6 {
            let now = start + Duration::from_secs(step);
            waits.push(page.lose(now).unwrap());
            assert!(page.start_reload().is_some());
            assert_eq!(page.finish(false, now), Finished::Failed);
        }
        assert_eq!(waits[..5], RECOVERY_WAITS);
        assert_eq!(waits[5], RECOVERY_WAITS[4]);
    }

    #[test]
    fn duplicate_loss_while_waiting_is_ignored() {
        let now = Instant::now();
        let mut page = PageState::default();
        assert_eq!(page.lose(now), Some(Duration::ZERO));
        assert_eq!(page.lose(now), None);
        assert_eq!(page.start_reload(), Some(1));
        assert_eq!(page.start_reload(), None);
        assert_eq!(page.lose(now), Some(RECOVERY_WAITS[1]));
    }

    #[test]
    fn overdue_only_matches_latest_reload_attempt() {
        let now = Instant::now();
        let mut page = PageState::default();
        page.lose(now);
        let first = page.start_reload().unwrap();
        assert!(page.overdue(first));
        page.lose(now);
        assert!(!page.overdue(first));
        let second = page.start_reload().unwrap();
        assert!(!page.overdue(first));
        assert!(page.overdue(second));
        assert_eq!(page.finish(true, now), Finished::Back);
        assert!(!page.overdue(second));
    }

    #[test]
    fn initial_load_sets_settled_clock_without_triggering_recovery() {
        let start = Instant::now();
        let mut page = PageState::default();
        assert_eq!(page.finish(true, start), Finished::Ignored);
        assert_eq!(page.lose(start), Some(RECOVERY_WAITS[0]));
        page.start_reload();
        assert_eq!(page.finish(true, start), Finished::Back);
        assert_eq!(
            page.lose(start + Duration::from_secs(60)),
            Some(RECOVERY_WAITS[1])
        );
        page.start_reload();
        let back = start + Duration::from_secs(61);
        assert_eq!(page.finish(true, back), Finished::Back);
        assert_eq!(page.lose(back + RECOVERY_SETTLED), Some(RECOVERY_WAITS[0]));
    }
}
