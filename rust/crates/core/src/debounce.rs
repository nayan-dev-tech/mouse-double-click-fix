//! Lock-free, monotonic-clock state machine for left mouse button debouncing.
//! Designed for zero allocations and zero I/O inside a Win32 WH_MOUSE_LL callback.

pub const MIN_DEBOUNCE_MS: u32 = 10;
pub const MAX_DEBOUNCE_MS: u32 = 5000;

pub fn clamp_ms(ms: u32) -> u32 {
    ms.clamp(MIN_DEBOUNCE_MS, MAX_DEBOUNCE_MS)
}

pub struct DebounceEngine {
    enabled: bool,
    debounce_ms: u32,
    has_allowed_event: bool,
    has_allowed_up: bool,
    is_down: bool,
    suppressing_down: bool,
    last_allowed_down_ns: u64,
    last_allowed_up_ns: u64,
    blocked_count: u64,
}

impl DebounceEngine {
    pub fn new(debounce_ms: u32, enabled: bool) -> Self {
        Self {
            enabled,
            debounce_ms: clamp_ms(debounce_ms),
            has_allowed_event: false,
            has_allowed_up: false,
            is_down: false,
            suppressing_down: false,
            last_allowed_down_ns: 0,
            last_allowed_up_ns: 0,
            blocked_count: 0,
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.suppressing_down = false;
        }
    }

    pub fn debounce_ms(&self) -> u32 {
        self.debounce_ms
    }

    pub fn set_debounce_ms(&mut self, ms: u32) {
        self.debounce_ms = clamp_ms(ms);
    }

    pub fn blocked_count(&self) -> u64 {
        self.blocked_count
    }

    pub fn reset_counter(&mut self) {
        self.blocked_count = 0;
    }

    /// Evaluates a left mouse button event at monotonic timestamp `now_ns`.
    /// Returns `true` if the event should be suppressed (blocked).
    pub fn should_block(&mut self, is_down: bool, now_ns: u64) -> bool {
        if !self.enabled {
            if is_down {
                self.is_down = true;
                self.suppressing_down = false;
                self.last_allowed_down_ns = now_ns;
                self.has_allowed_event = true;
            } else {
                self.is_down = false;
                self.suppressing_down = false;
                self.last_allowed_up_ns = now_ns;
                self.has_allowed_up = true;
                self.has_allowed_event = true;
            }
            return false;
        }

        let window_ns = u64::from(self.debounce_ms) * 1_000_000;

        if is_down {
            if self.has_allowed_event {
                let since_down = now_ns.saturating_sub(self.last_allowed_down_ns);
                let since_up = if self.has_allowed_up {
                    now_ns.saturating_sub(self.last_allowed_up_ns)
                } else {
                    u64::MAX
                };

                if since_down < window_ns || since_up < window_ns {
                    if !self.is_down {
                        self.suppressing_down = true;
                    }
                    self.blocked_count = self.blocked_count.saturating_add(1);
                    return true;
                }
            }

            self.is_down = true;
            self.suppressing_down = false;
            self.last_allowed_down_ns = now_ns;
            self.has_allowed_event = true;
            false
        } else {
            if self.suppressing_down {
                self.suppressing_down = false;
                return true;
            }

            self.is_down = false;
            self.last_allowed_up_ns = now_ns;
            self.has_allowed_up = true;
            self.has_allowed_event = true;
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(v: u64) -> u64 {
        v * 1_000_000
    }

    #[test]
    fn normal_click_passes() {
        let mut e = DebounceEngine::new(500, true);
        assert!(!e.should_block(true, ms(0)));
        assert!(!e.should_block(false, ms(80)));
        assert_eq!(e.blocked_count(), 0);
    }

    #[test]
    fn bounce_clicks_blocked_without_extending_window() {
        let mut e = DebounceEngine::new(500, true);
        assert!(!e.should_block(true, ms(0)));
        assert!(!e.should_block(false, ms(80)));

        // Rapid bounce 1
        assert!(e.should_block(true, ms(115)));
        assert!(e.should_block(false, ms(140)));
        assert_eq!(e.blocked_count(), 1);

        // Second bounce near end of window
        assert!(e.should_block(true, ms(450)));
        assert!(e.should_block(false, ms(490)));
        assert_eq!(e.blocked_count(), 2);

        // Valid click >= 500ms after down (0) and up (80)
        assert!(!e.should_block(true, ms(585)));
        assert!(!e.should_block(false, ms(650)));
        assert_eq!(e.blocked_count(), 2);
    }

    #[test]
    fn post_drag_release_bounce_blocked() {
        let mut e = DebounceEngine::new(500, true);
        assert!(!e.should_block(true, ms(2000)));
        assert!(!e.should_block(false, ms(3500)));

        // Bounce right after releasing long drag
        assert!(e.should_block(true, ms(3520)));
        assert!(e.should_block(false, ms(3540)));
        assert_eq!(e.blocked_count(), 1);

        // Still blocked 499ms after release
        assert!(e.should_block(true, ms(3999)));
        assert!(e.should_block(false, ms(4010)));
        assert_eq!(e.blocked_count(), 2);

        // Allowed 500ms after release
        assert!(!e.should_block(true, ms(4000)));
        assert!(!e.should_block(false, ms(4040)));
    }

    #[test]
    fn stray_duplicate_down_does_not_swallow_real_up() {
        let mut e = DebounceEngine::new(500, true);
        assert!(!e.should_block(true, ms(5000)));
        assert!(e.should_block(true, ms(5020)));
        assert!(!e.should_block(false, ms(5100)));
        assert_eq!(e.blocked_count(), 1);
    }

    #[test]
    fn disable_and_reenable_behavior() {
        let mut e = DebounceEngine::new(500, true);
        assert!(!e.should_block(true, ms(0)));
        assert!(!e.should_block(false, ms(50)));

        e.set_enabled(false);
        assert!(!e.should_block(true, ms(70)));
        assert!(!e.should_block(false, ms(90)));

        e.set_enabled(true);
        assert!(e.should_block(true, ms(120)));
        assert!(e.should_block(false, ms(140)));
        assert_eq!(e.blocked_count(), 1);
    }

    #[test]
    fn clamp_enforces_bounds() {
        assert_eq!(clamp_ms(0), MIN_DEBOUNCE_MS);
        assert_eq!(clamp_ms(500), 500);
        assert_eq!(clamp_ms(99_999), MAX_DEBOUNCE_MS);
    }

    #[test]
    fn reset_counter_zeroes() {
        let mut e = DebounceEngine::new(500, true);
        assert!(!e.should_block(true, ms(0)));
        assert!(!e.should_block(false, ms(20)));
        assert!(e.should_block(true, ms(40)));
        assert!(e.should_block(false, ms(60)));
        assert_eq!(e.blocked_count(), 1);
        e.reset_counter();
        assert_eq!(e.blocked_count(), 0);
    }
}
