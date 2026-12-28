//! Times are milliseconds on the same monotonic clock as the captured frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Idle,
    FirstCast,
    Waiting,
    Reel,
    Delay,
    Recast,
}

impl State {
    pub fn expected(self) -> Option<usize> {
        match self {
            Self::FirstCast | Self::Recast => Some(CAST),
            Self::Waiting => Some(BITE),
            Self::Reel => Some(REEL),
            Self::Idle | Self::Delay => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "停止中",
            Self::FirstCast => "最初の1投待ち ・ 手動で投げてください",
            Self::Waiting => "食いつき待ち",
            Self::Reel => "回収字幕待ち",
            Self::Delay => "投げ直し待ち",
            Self::Recast => "投げ字幕待ち",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    Use,
    Stop(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Timeouts {
    /// Zero waits indefinitely. A finite timeout stops, never assumes a cast.
    pub first_cast: u64,
    pub bite: u64,
    pub reel: u64,
    pub recast: u64,
    pub bite_absence: u64,
}
impl Default for Timeouts {
    fn default() -> Self {
        Self {
            first_cast: 0,
            bite: 90_000,
            reel: 1500,
            recast: 1500,
            bite_absence: 300,
        }
    }
}

struct UsedBite {
    text: String,
    absent_since: Option<u64>,
}

pub const CAST: usize = 0;
pub const BITE: usize = 1;
pub const REEL: usize = 2;
pub const BREAK: usize = 3;

pub struct Fishing {
    pub state: State,
    pub cycles: u32,
    entered: u64,
    last: u64,
    last_sent: u64,
    delay: u64,
    timeouts: Timeouts,
    // Only a real bite can authorize a recast. On timeout we follow the
    // same caption order passively, without issuing either input.
    reeled_at: Option<u64>,
    break_candidate: bool,
    used_bites: Vec<UsedBite>,
    // Index of the single row that caused a transition on this frame.
    pub confirmed_row: Option<usize>,
}

impl Default for Fishing {
    fn default() -> Self {
        Self {
            state: State::Idle,
            cycles: 0,
            entered: 0,
            last: 0,
            last_sent: 0,
            delay: 800,
            timeouts: Timeouts::default(),
            reeled_at: None,
            break_candidate: false,
            used_bites: Vec::new(),
            confirmed_row: None,
        }
    }
}

impl Fishing {
    pub fn begin(now: u64, delay: u64) -> Self {
        Self::with_timeouts(now, delay, Timeouts::default())
    }
    pub fn with_timeouts(now: u64, delay: u64, timeouts: Timeouts) -> Self {
        Self {
            state: State::FirstCast,
            entered: now,
            last: now,
            delay,
            timeouts,
            ..Self::default()
        }
    }
    pub fn stop(&mut self) {
        self.state = State::Idle;
        self.reeled_at = None;
        self.confirmed_row = None;
        self.used_bites.clear();
        self.break_candidate = false;
    }
    fn transition(&mut self, state: State, now: u64) -> Action {
        self.state = state;
        self.entered = now;
        Action::None
    }
    fn send(&mut self, state: State, now: u64) -> Action {
        self.last_sent = now;
        self.transition(state, now);
        Action::Use
    }

    /// Each row contains the normalized text and its four caption matches.
    /// Process a frame in just one state, even if all captions are visible.
    pub fn observe(&mut self, at: u64, now: u64, rows: &[(&str, [bool; 4])]) -> Action {
        use State::*;
        self.confirmed_row = None;
        if self.state == Idle
            || at <= self.last
            || at <= self.last_sent
            || at > now
            || now - at > 350
        {
            return Action::None;
        }
        self.last = at;
        // Track presence across *all* states, without acting on an unrelated
        // caption. A momentary OCR dropout must not turn a used bite into a new one.
        self.used_bites.retain_mut(|used| {
            if used
                .absent_since
                .is_some_and(|since| at.saturating_sub(since) >= self.timeouts.bite_absence)
            {
                return false;
            }
            if rows.iter().any(|(text, _)| *text == used.text) {
                used.absent_since = None;
            } else {
                used.absent_since.get_or_insert(at);
            }
            true
        });
        if let Some(index) = rows.iter().position(|(_, hit)| hit[BREAK]) {
            if self.break_candidate {
                self.stop();
                self.confirmed_row = Some(index);
                return Action::Stop("アイテム破損の可能性があります。竿を確認してください。");
            }
            self.break_candidate = true;
            return Action::None;
        }
        self.break_candidate = false;
        self.confirmed_row = self.state.expected().and_then(|event| {
            rows.iter().position(|(text, hit)| {
                hit[event]
                    && (event != BITE || !self.used_bites.iter().any(|used| used.text == *text))
            })
        });
        let recognized = self.confirmed_row.is_some();
        let elapsed = now.saturating_sub(self.entered);
        match self.state {
            FirstCast if recognized => self.transition(Waiting, now),
            FirstCast if self.timeouts.first_cast != 0 && elapsed >= self.timeouts.first_cast => {
                self.stop();
                Action::Stop("初投の待ち時間を超えました。投げ字幕を確認して再開してください。")
            }
            Waiting if recognized => {
                let text = rows[self.confirmed_row.unwrap()].0;
                self.used_bites.push(UsedBite {
                    text: text.to_owned(),
                    absent_since: None,
                });
                self.reeled_at = Some(now);
                self.send(Reel, now)
            }
            Waiting if elapsed >= self.timeouts.bite => self.transition(Reel, now),
            Reel | Delay => match self.reeled_at {
                // A missed reel caption must not cancel the one scheduled throw.
                Some(t) if now.saturating_sub(t) >= self.delay => self.send(Recast, now),
                Some(_) if self.state == Reel && (recognized || elapsed >= self.timeouts.reel) => {
                    self.transition(Delay, now)
                }
                None if recognized || elapsed >= self.timeouts.reel => self.transition(Recast, now),
                _ => Action::None,
            },
            Recast if recognized || elapsed >= self.timeouts.recast => {
                if self.reeled_at.take().is_some() && recognized {
                    self.cycles += 1;
                }
                self.transition(Waiting, now)
            }
            _ => Action::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const EMPTY: [bool; 4] = [false; 4];
    const THROW: [bool; 4] = [true, false, false, false];
    const HIT: [bool; 4] = [false, true, false, false];
    const TAKE: [bool; 4] = [false, false, true, false];
    fn step(f: &mut Fishing, t: u64, a: [bool; 4]) -> Action {
        let word = if a[BITE] { "bite" } else { "" };
        f.observe(t, t, &[(word, a)])
    }
    fn waiting() -> Fishing {
        let mut f = Fishing::begin(0, 800);
        assert_eq!(step(&mut f, 400, THROW), Action::None);
        assert_eq!(f.state, State::Waiting);
        f
    }
    #[test]
    fn configurable_timeouts_respect_first_cast_and_passive_recovery() {
        let limits = Timeouts {
            first_cast: 1000,
            bite: 2000,
            reel: 300,
            recast: 400,
            bite_absence: 100,
        };
        let mut f = Fishing::with_timeouts(100, 800, limits);
        assert_eq!(step(&mut f, 1099, HIT), Action::None);
        assert!(matches!(step(&mut f, 1100, HIT), Action::Stop(_)));
        assert_eq!(f.state, State::Idle);
        let mut f = Fishing::with_timeouts(100, 800, limits);
        for (time, lines, expected) in [
            (1100, THROW, State::Waiting),
            (3099, EMPTY, State::Waiting),
            (3100, EMPTY, State::Reel),
            (3399, EMPTY, State::Reel),
            (3400, EMPTY, State::Recast),
            (3799, EMPTY, State::Recast),
            (3800, EMPTY, State::Waiting),
        ] {
            assert_eq!(step(&mut f, time, lines), Action::None);
            assert_eq!(f.state, expected);
        }
        assert_eq!(f.cycles, 0);
    }
    #[test]
    fn short_reel_timeout_never_changes_the_scheduled_cast() {
        let mut f = Fishing::with_timeouts(
            0,
            900,
            Timeouts {
                reel: 200,
                recast: 400,
                bite_absence: 100,
                ..Timeouts::default()
            },
        );
        step(&mut f, 100, THROW);
        assert_eq!(step(&mut f, 200, HIT), Action::Use);
        assert_eq!(step(&mut f, 399, HIT), Action::None);
        assert_eq!(f.state, State::Reel);
        assert_eq!(step(&mut f, 400, HIT), Action::None);
        assert_eq!(f.state, State::Delay);
        assert_eq!(step(&mut f, 1099, HIT), Action::None);
        assert_eq!(step(&mut f, 1100, HIT), Action::Use);
        assert_eq!(step(&mut f, 1499, HIT), Action::None);
        assert_eq!(f.state, State::Recast);
        assert_eq!(step(&mut f, 1500, HIT), Action::None);
        assert_eq!(f.state, State::Waiting);
        assert_eq!(step(&mut f, 1600, HIT), Action::None);
        step(&mut f, 1700, EMPTY);
        assert_eq!(step(&mut f, 1800, HIT), Action::Use);
    }
    fn after_bite_input() -> Fishing {
        let mut f = waiting();
        assert_eq!(step(&mut f, 1100, HIT), Action::Use);
        assert_eq!(f.state, State::Reel);
        f
    }
    #[test]
    fn full_cycle_and_duplicate_suppression() {
        let mut f = after_bite_input();
        for (t, a) in [(1200, TAKE), (1300, TAKE), (1600, TAKE), (1899, TAKE)] {
            assert_eq!(step(&mut f, t, a), Action::None)
        }
        assert_eq!(step(&mut f, 1900, TAKE), Action::Use);
        for t in [2000, 2100, 2200, 2300] {
            assert_eq!(step(&mut f, t, THROW), Action::None)
        }
        assert_eq!(f.cycles, 1);
        assert_eq!(f.state, State::Waiting);
    }
    #[test]
    fn start_never_sends_input_and_waits_for_manual_cast() {
        let mut f = Fishing::begin(0, 800);
        for (t, a) in [
            (10, HIT),
            (110, HIT),
            (260, EMPTY),
            (560, EMPTY),
            (700, HIT),
            (800, HIT),
        ] {
            assert_eq!(step(&mut f, t, a), Action::None);
        }
        assert_eq!(f.state, State::FirstCast);
        assert_eq!(step(&mut f, 1000, THROW), Action::None);
        assert_eq!(step(&mut f, 1100, THROW), Action::None);
        assert_eq!(f.state, State::Waiting);
    }
    #[test]
    fn loss_and_stop_never_retry() {
        let mut f = after_bite_input();
        f.stop();
        for t in [1200, 1900, 2000] {
            assert_eq!(step(&mut f, t, HIT), Action::None);
        }
    }
    #[test]
    fn stopping_cancels_the_scheduled_recast() {
        let mut f = after_bite_input();
        step(&mut f, 1200, TAKE);
        step(&mut f, 1300, TAKE);
        f.stop();
        assert_eq!(step(&mut f, 1900, TAKE), Action::None);
    }
    #[test]
    fn first_cast_has_no_timeout_or_initial_clear_gate() {
        let mut f = Fishing::begin(0, 800);
        for t in [5, 90_000, 180_000, 1_000_000] {
            assert_eq!(step(&mut f, t, [false, true, true, false]), Action::None);
            assert_eq!(f.state, State::FirstCast);
            assert_eq!(f.confirmed_row, None);
        }
        step(&mut f, 1_000_010, THROW);
        assert_eq!(f.state, State::Waiting);
        let mut f = Fishing::begin(0, 800);
        step(&mut f, 1, THROW);
        assert_eq!(f.state, State::Waiting);
    }
    #[test]
    fn missed_bite_resynchronizes_without_any_input() {
        let mut f = waiting();
        for (time, expected) in [
            (90_399, State::Waiting),
            (90_400, State::Reel),
            (91_899, State::Reel),
            (91_900, State::Recast),
            (93_399, State::Recast),
            (93_400, State::Waiting),
        ] {
            assert_eq!(step(&mut f, time, EMPTY), Action::None);
            assert_eq!(f.state, expected);
        }
        assert_eq!(f.cycles, 0);
        assert_eq!(step(&mut f, 93_401, HIT), Action::Use);
    }
    #[test]
    fn recovery_accepts_manual_events_but_never_resends() {
        let mut f = waiting();
        for (t, a, expected) in [
            (90_400, THROW, State::Reel),
            (90_500, HIT, State::Reel),
            (90_600, TAKE, State::Recast),
            (90_700, HIT, State::Recast),
            (90_800, THROW, State::Waiting),
        ] {
            assert_eq!(step(&mut f, t, a), Action::None);
            assert_eq!(f.state, expected);
        }
        assert_eq!(f.cycles, 0);
    }
    #[test]
    fn missing_reel_and_cast_do_not_stop_or_repeat() {
        let mut f = after_bite_input();
        assert_eq!(step(&mut f, 1899, HIT), Action::None);
        assert_eq!(step(&mut f, 1900, HIT), Action::Use);
        for t in [2000, 2700, 3399, 3400] {
            assert_eq!(step(&mut f, t, TAKE), Action::None);
        }
        assert_eq!(f.state, State::Waiting);
        assert_eq!(f.cycles, 0);
        assert_eq!(step(&mut f, 3500, HIT), Action::Use);
    }
    #[test]
    fn stale_and_repeated_frames_are_ignored() {
        let mut f = waiting();
        assert_eq!(f.observe(400, 500, &[("bite", HIT)]), Action::None);
        assert_eq!(f.observe(500, 851, &[("bite", HIT)]), Action::None);
        assert_eq!(f.observe(900, 1000, &[("bite", HIT)]), Action::Use);
        assert_eq!(f.observe(950, 1050, &[("bite", TAKE)]), Action::None);
        assert_eq!(f.state, State::Reel);
    }
    #[test]
    fn repeated_cycles_do_not_reuse_a_subtitle() {
        let mut f = waiting();
        for cycle in 0..30 {
            let start = 1000 + cycle * 4000;
            let mut count = 0;
            for (dt, a) in [
                (0, HIT),
                (50, HIT),
                (100, [false, true, true, false]),
                (160, [false, true, true, false]),
                (850, [false, true, true, false]),
                (900, [true, true, true, false]),
                (960, [true, true, true, false]),
                (1200, [true, true, true, false]),
                (1500, EMPTY),
                (1900, EMPTY),
            ] {
                match step(&mut f, start + dt, a) {
                    Action::Use => count += 1,
                    Action::None => (),
                    unexpected => panic!("{unexpected:?}"),
                }
            }
            assert_eq!(count, 2);
            assert_eq!(f.cycles as u64, cycle + 1);
        }
    }
    #[test]
    fn used_bite_cannot_fire_again_while_captions_remain() {
        let mut f = Fishing::begin(0, 800);
        let visible = [true, true, true, false];
        for (time, expected, action, confirmed) in [
            (10, State::Waiting, Action::None, Some(CAST)),
            (20, State::Reel, Action::Use, Some(BITE)),
            (30, State::Delay, Action::None, Some(REEL)),
            (819, State::Delay, Action::None, None),
            (820, State::Recast, Action::Use, None),
            (821, State::Waiting, Action::None, Some(CAST)),
            (822, State::Waiting, Action::None, None),
            (3000, State::Waiting, Action::None, None),
            (7000, State::Waiting, Action::None, None),
        ] {
            let expected_event = f.state.expected();
            assert_eq!(step(&mut f, time, visible), action);
            assert_eq!(f.state, expected);
            assert_eq!(f.confirmed_row.and(expected_event), confirmed);
        }
        assert_eq!(f.cycles, 1);
    }
    #[test]
    fn only_the_used_normalized_line_is_blocked() {
        let mut f = waiting();
        let rows = [("浮きが沈む", HIT), ("魚が跳ねる", HIT), ("投げ", THROW)];
        assert_eq!(f.observe(500, 500, &rows), Action::Use);
        assert_eq!(f.confirmed_row, Some(0));
        assert_eq!(f.observe(1300, 1300, &rows), Action::Use);
        assert_eq!(f.observe(1400, 1400, &rows), Action::None);
        assert_eq!(f.observe(1500, 1500, &rows), Action::Use);
        assert_eq!(f.confirmed_row, Some(1));
        assert_eq!(f.observe(2300, 2300, &rows), Action::Use);
        assert_eq!(f.observe(2400, 2400, &rows), Action::None);
        assert_eq!(f.observe(2500, 2500, &rows), Action::None);
        assert_eq!(f.state, State::Waiting);
    }
    #[test]
    fn brief_dropout_does_not_rearm_a_used_bite() {
        let mut f = after_bite_input();
        step(&mut f, 1900, HIT);
        step(&mut f, 2000, [true, true, false, false]);
        step(&mut f, 2100, EMPTY);
        assert_eq!(step(&mut f, 2399, HIT), Action::None);
        step(&mut f, 2500, EMPTY);
        assert_eq!(step(&mut f, 2800, HIT), Action::Use);
    }
    #[test]
    fn wrong_captions_cannot_stop_or_advance_the_flow() {
        let mut f = waiting();
        for i in 0..4 {
            assert_eq!(
                step(&mut f, 500 + i, [true, false, true, false]),
                Action::None
            );
            assert_eq!(f.state, State::Waiting);
        }
        assert_eq!(step(&mut f, 600, HIT), Action::Use);
        for i in 0..4 {
            assert_eq!(
                step(&mut f, 700 + i, [true, true, false, false]),
                Action::None
            );
            assert_eq!(f.state, State::Reel);
        }
        assert_eq!(step(&mut f, 1400, THROW), Action::Use);
        for i in 0..4 {
            assert_eq!(
                step(&mut f, 1500 + i, [false, true, true, false]),
                Action::None
            );
            assert_eq!(f.state, State::Recast);
        }
        step(&mut f, 1600, THROW);
        assert_eq!(f.state, State::Waiting);
    }
    #[test]
    fn confirmed_break_has_priority_in_every_state() {
        for state in [
            State::FirstCast,
            State::Waiting,
            State::Reel,
            State::Delay,
            State::Recast,
        ] {
            let mut f = after_bite_input();
            f.state = state;
            assert_eq!(step(&mut f, 1900, [true; 4]), Action::None);
            assert!(matches!(step(&mut f, 1950, [true; 4]), Action::Stop(_)));
            assert_eq!(f.confirmed_row, Some(0));
            assert_eq!(f.state, State::Idle);
            assert_eq!(step(&mut f, 2000, THROW), Action::None);
        }
    }
    #[test]
    fn transient_break_does_not_consume_a_cast() {
        let mut f = Fishing::begin(0, 800);
        assert_eq!(step(&mut f, 400, [true, false, false, true]), Action::None);
        assert_eq!(f.state, State::FirstCast);
        assert_eq!(step(&mut f, 450, THROW), Action::None);
        assert_eq!(f.state, State::Waiting);
    }
}
