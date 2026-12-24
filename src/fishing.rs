//! Times are milliseconds on the same monotonic clock as the captured frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Idle,
    Clearing,
    FirstCast,
    Waiting,
    Delay,
    Recast,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "停止中",
            Self::Clearing => "監視中 ・ 以前の字幕が消えるまで待機",
            Self::FirstCast => "最初の1投待ち ・ 手動で投げてください",
            Self::Waiting => "食いつき待ち",
            Self::Delay => "投げ直し待ち",
            Self::Recast => "投げ直しを確認中",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    Use,
    Stop(&'static str),
}

#[derive(Default, Debug)]
struct Edge {
    shown: bool,
    hits: u8,
    absent: Option<u64>,
}

impl Edge {
    fn see(
        &mut self,
        present: bool,
        at: u64,
        repeat_while_shown: bool,
        confirm_immediately: bool,
    ) -> bool {
        if present {
            self.absent = None;
            self.hits = self.hits.saturating_add(1);
            let required_hits = if confirm_immediately { 1 } else { 2 };
            if self.hits >= required_hits && (repeat_while_shown || !self.shown) {
                self.shown = true;
                return true;
            }
        } else {
            self.hits = 0;
            if at.saturating_sub(*self.absent.get_or_insert(at)) >= 300 {
                self.shown = false
            }
        }
        false
    }
    fn clear(&self, at: u64) -> bool {
        !self.shown && self.absent.is_some_and(|t| at.saturating_sub(t) >= 300)
    }
}

pub const CAST: usize = 0;
pub const BITE: usize = 1;
pub const REEL: usize = 2;
pub const BREAK: usize = 3;

pub struct Fishing {
    pub state: State,
    pub cycles: u32,
    edges: [Edge; 4],
    entered: u64,
    sent: u64,
    last: u64,
    delay: u64,
}

impl Default for Fishing {
    fn default() -> Self {
        Self {
            state: State::Idle,
            cycles: 0,
            edges: Default::default(),
            entered: 0,
            sent: 0,
            last: 0,
            delay: 800,
        }
    }
}

impl Fishing {
    pub fn begin(now: u64, delay: u64) -> Self {
        Self {
            state: State::Clearing,
            entered: now,
            last: now,
            delay,
            ..Self::default()
        }
    }
    pub fn confirmed(&self, index: usize) -> bool {
        self.edges[index].shown
    }
    pub fn stop(&mut self, why: &'static str) -> Action {
        self.state = State::Idle;
        Action::Stop(why)
    }
    fn transition(&mut self, state: State, now: u64) -> Action {
        self.state = state;
        self.entered = now;
        Action::None
    }
    fn send(&mut self, state: State, now: u64) -> Action {
        self.sent = now;
        self.transition(state, now);
        Action::Use
    }
    pub fn deadline(&mut self, now: u64) -> Action {
        let elapsed = now.saturating_sub(self.entered);
        match self.state {
            State::Recast if elapsed > 1500 => {
                self.stop("投げ字幕がありません。浮き・入力設定・字幕範囲を確認してください。")
            }
            State::Waiting if elapsed >= 90_000 => {
                self.stop("90秒間食いつきがありません。竿と字幕範囲を確認してください。")
            }
            State::Clearing if elapsed > 15_000 => {
                self.stop("字幕の消失を確認できません。浮きと画面を確認してください。")
            }
            _ => Action::None,
        }
    }
    /// All four flags describe *one* successfully recognized frame, never a cache union.
    pub fn observe(&mut self, at: u64, now: u64, lines: [bool; 4]) -> Action {
        use State::*;
        let due = self.deadline(now);
        if due != Action::None {
            return due;
        }
        if self.state == Idle || at <= self.last || at <= self.sent || at > now || now - at > 350 {
            return Action::None;
        }
        self.last = at;
        // Check the previous absence before see() clears it. At a 300 ms
        // capture interval the first eligible frame can already show the cast.
        if self.state == Clearing
            && lines == [true, false, false, false]
            && self.edges.iter().all(|edge| edge.clear(at))
        {
            self.transition(FirstCast, now);
        }
        let [cast, bite, reel, broken] = std::array::from_fn(|i| {
            let expected = match self.state {
                FirstCast | Recast => i == CAST,
                Waiting => i == BITE,
                _ => false,
            };
            // A single break candidate suppresses this frame. A still-visible
            // cast must be eligible again while we are waiting for it.
            self.edges[i].see(lines[i], at, i == BITE || expected, expected)
        });
        if broken {
            return self.stop("アイテム破損の可能性があります。竿を確認してください。");
        }
        if lines[BREAK] {
            return Action::None;
        }
        match self.state {
            Clearing if self.edges.iter().all(|e| e.clear(at)) => self.transition(FirstCast, now),
            FirstCast if cast => self.transition(Waiting, now),
            Waiting if cast || reel => self.stop("予期しない投げ・回収を検出しました。"),
            Waiting if bite && self.edges[REEL].clear(at) => self.send(Delay, now),
            Delay if cast => self.stop("予定外の投げ字幕を検出したため停止しました。"),
            Delay => self.maybe_recast(at, now),
            Recast if cast => {
                self.cycles += 1;
                self.transition(Waiting, now)
            }
            _ => Action::None,
        }
    }
    fn maybe_recast(&mut self, at: u64, now: u64) -> Action {
        if now.saturating_sub(self.sent) < self.delay {
            return Action::None;
        }
        if !self.edges[CAST].clear(at) {
            return self.stop("以前の投げ字幕が残っているため停止しました。");
        }
        self.send(State::Recast, now)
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
        f.observe(t, t, a)
    }
    fn waiting() -> Fishing {
        let mut f = Fishing::begin(0, 800);
        for (t, a) in [
            (5, EMPTY),
            (305, EMPTY),
            (400, THROW),
            (500, THROW),
            (600, EMPTY),
            (910, EMPTY),
        ] {
            assert_eq!(step(&mut f, t, a), Action::None);
        }
        assert_eq!(f.state, State::Waiting);
        f
    }
    fn after_bite_input() -> Fishing {
        let mut f = waiting();
        assert_eq!(step(&mut f, 1000, EMPTY), Action::None);
        assert_eq!(step(&mut f, 1100, HIT), Action::Use);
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
        f.stop("stop");
        for t in [1200, 1900, 2000] {
            assert_eq!(step(&mut f, t, HIT), Action::None);
        }
    }
    #[test]
    fn stopping_cancels_the_scheduled_recast() {
        let mut f = after_bite_input();
        step(&mut f, 1200, TAKE);
        step(&mut f, 1300, TAKE);
        f.stop("stop");
        assert_eq!(step(&mut f, 1900, TAKE), Action::None);
    }
    #[test]
    fn stale_repeated_first_and_broken() {
        let mut f = Fishing::begin(0, 800);
        for t in [5, 400, 800, 900] {
            assert_eq!(step(&mut f, t, HIT), Action::None)
        }
        assert_eq!(f.state, State::Clearing);
        let mut f = waiting();
        assert_eq!(step(&mut f, 1000, HIT), Action::Use);
        assert_eq!(f.observe(1000, 1100, HIT), Action::None);
        assert_eq!(f.observe(1200, 1551, HIT), Action::None);
        for t in [1600, 1700] {
            step(&mut f, t, [false, false, false, true]);
        }
        assert_eq!(f.state, State::Idle);
    }
    #[test]
    fn recast_waits_full_delay_and_waiting_times_out() {
        let mut f = after_bite_input();
        assert_eq!(step(&mut f, 1899, EMPTY), Action::None);
        assert_eq!(step(&mut f, 1900, EMPTY), Action::Use);
        assert!(matches!(waiting().deadline(90500), Action::Stop(_)));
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
    fn persistent_bite_is_reconfirmed_on_each_frame() {
        let mut f = waiting();
        assert_eq!(step(&mut f, 1000, EMPTY), Action::None);
        assert_eq!(step(&mut f, 1100, HIT), Action::Use);
        for (t, lines) in [
            (1200, [false, true, true, false]),
            (1300, [false, true, true, false]),
        ] {
            assert_eq!(step(&mut f, t, lines), Action::None);
        }
        assert_eq!(step(&mut f, 1900, [false, true, true, false]), Action::Use);
        assert_eq!(step(&mut f, 2000, [true, true, false, false]), Action::None);
        assert_eq!(step(&mut f, 2100, [true, true, false, false]), Action::None);
        assert_eq!(f.state, State::Waiting);
        assert_eq!(step(&mut f, 2200, HIT), Action::None);
        assert_eq!(step(&mut f, 2300, HIT), Action::Use);
    }
    #[test]
    fn cast_on_first_frame_after_clear_interval_is_not_lost() {
        let mut f = Fishing::begin(0, 800);
        for t in [15, 180, 280] {
            assert_eq!(step(&mut f, t, EMPTY), Action::None);
        }
        assert_eq!(step(&mut f, 330, THROW), Action::None);
        assert_eq!(f.state, State::Waiting);
        assert_eq!(step(&mut f, 390, THROW), Action::None);
        assert_eq!(f.state, State::Waiting);
    }
    #[test]
    fn existing_cast_at_start_and_short_dropouts_do_not_arm() {
        let mut f = Fishing::begin(0, 800);
        for (t, flags) in [
            (5, THROW),
            (60, THROW),
            (200, EMPTY),
            (410, THROW),
            (480, THROW),
        ] {
            assert_eq!(step(&mut f, t, flags), Action::None);
            assert_eq!(f.state, State::Clearing);
        }
    }
    #[test]
    fn transient_break_candidate_does_not_consume_a_cast() {
        let mut f = Fishing::begin(0, 800);
        for t in [5, 305] {
            step(&mut f, t, EMPTY);
        }
        let ambiguous = [true, false, false, true];
        assert_eq!(step(&mut f, 400, ambiguous), Action::None);
        assert_eq!(f.state, State::FirstCast);
        assert_eq!(step(&mut f, 450, THROW), Action::None);
        assert_eq!(f.state, State::Waiting);

        let mut f = after_bite_input();
        assert_eq!(step(&mut f, 1900, EMPTY), Action::Use);
        assert_eq!(step(&mut f, 2000, ambiguous), Action::None);
        assert!(matches!(step(&mut f, 2050, ambiguous), Action::Stop(_)));
        assert_eq!(f.cycles, 0);
    }
    #[test]
    fn wanted_event_completes_on_first_recognized_frame() {
        let mut f = Fishing::begin(0, 800);
        for t in [5, 305] {
            assert_eq!(step(&mut f, t, EMPTY), Action::None);
        }
        assert_eq!(f.state, State::FirstCast);
        assert_eq!(step(&mut f, 400, THROW), Action::None);
        assert_eq!(f.state, State::Waiting);
        assert_eq!(step(&mut f, 500, HIT), Action::Use);
        assert_eq!(f.state, State::Delay);
    }
    #[test]
    fn unconfirmed_recast_and_old_results_are_cancelled() {
        let mut f = after_bite_input();
        step(&mut f, 1200, TAKE);
        step(&mut f, 1300, TAKE);
        assert_eq!(step(&mut f, 1900, TAKE), Action::Use);
        assert!(matches!(f.deadline(3401), Action::Stop(_)));
        assert_eq!(step(&mut f, 3410, THROW), Action::None);
        let mut f = after_bite_input();
        assert_eq!(f.observe(1050, 1150, TAKE), Action::None);
        assert_eq!(step(&mut f, 1240, TAKE), Action::None);
        assert_eq!(f.state, State::Delay);
    }
}
