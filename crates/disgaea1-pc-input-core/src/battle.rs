//! One fresh confirm during one running battle action. The last black frame
//! stays on the display while the engine resolves the rest of that action.

#[derive(Default)]
pub(crate) struct Skip {
    action: Option<usize>,
    down: bool,
    shade: u8,
    leaving: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Frame {
    Idle,
    Prompt,
    Fade(u8),
    Resolve,
}

const BLACK: u8 = 8;

/// Credit in billionths of a logic tick. A slow presentation can take
/// longer than 1/60 s, so account for the actual time between updates.
#[derive(Default)]
pub(crate) struct Turn {
    last: Option<std::time::Instant>,
    credit: u128,
    factor: u32,
    consecutive: u8,
}

/// Walk and Geo already advance multiple substeps on each engine pass.
pub(crate) fn remaining_factor(
    step: Option<u32>,
    turn: u32,
    walk: u32,
    geo: u32,
    chained: bool,
) -> u32 {
    let local = match step {
        None | Some(0) => return 1,
        Some(2) => walk,
        Some(s) if crate::geo::in_sequence(200, s, chained) => geo,
        _ => 1,
    };
    (turn / local).max(1)
}

impl Turn {
    pub(crate) fn hide(
        &mut self,
        enemy: bool,
        factor: u32,
        frame: &Frame,
        now: std::time::Instant,
    ) -> bool {
        const TICK: u128 = 1_000_000_000;
        if !enemy || factor == 1 || matches!(frame, Frame::Fade(_) | Frame::Resolve) {
            *self = Self::default();
            return *frame == Frame::Resolve;
        }
        if self.factor != factor {
            *self = Self {
                factor,
                ..Self::default()
            };
        }
        let Some(last) = self.last.replace(now) else {
            return false;
        };
        let earned = now.duration_since(last).as_nanos() * 60 * u128::from(factor);
        // Do not replay a long pause or a suspended window in one burst.
        self.credit = (self.credit + earned).min(12 * TICK).saturating_sub(TICK);
        if self.consecutive == 11 {
            self.credit = 0;
        }
        if self.credit >= TICK {
            self.consecutive += 1;
            true
        } else {
            self.consecutive = 0;
            false
        }
    }
}

impl Skip {
    pub(crate) fn step(&mut self, action: Option<usize>, down: Option<bool>) -> Frame {
        // Require a known release after an unreadable sample.
        let pressed =
            !std::mem::replace(&mut self.down, down.unwrap_or(true)) && down == Some(true);
        let changed = std::mem::replace(&mut self.action, action) != action;
        if self.shade == 0 {
            if action.is_none() {
                return Frame::Idle;
            }
            if changed || !pressed {
                return Frame::Prompt;
            }
        } else if changed {
            self.leaving = true;
        }
        if self.leaving {
            self.shade -= 1;
            self.leaving = self.shade != 0;
        } else if self.shade == BLACK {
            return Frame::Resolve;
        } else {
            self.shade += 1;
        }
        Frame::Fade(self.shade * 16 - u8::from(self.shade == BLACK))
    }
}

#[cfg(test)]
mod tests {
    use super::{Frame::*, *};

    #[test]
    fn local_and_turn_speeds_never_multiply_or_carry_over_credit() {
        for turn in [1, 2, 4] {
            for local in [1, 2, 4] {
                let expected = turn.max(local);
                assert_eq!(
                    remaining_factor(Some(2), turn, local, 1, false) * local,
                    expected
                );
                assert_eq!(
                    remaining_factor(Some(10), turn, 1, local, false) * local,
                    expected
                );
                assert_eq!(
                    remaining_factor(Some(11), turn, 1, local, true) * local,
                    expected
                );
                for step in [3, 11] {
                    assert_eq!(
                        remaining_factor(Some(step), turn, local, local, false),
                        turn
                    );
                }
                for inactive in [None, Some(0)] {
                    assert_eq!(remaining_factor(inactive, turn, local, local, false), 1);
                }
            }
        }
        let mut turn = Turn::default();
        let start = std::time::Instant::now();
        let later = start + std::time::Duration::from_millis(100);
        assert!(!turn.hide(true, 4, &Idle, start));
        assert!(turn.hide(true, 4, &Idle, later));
        assert!(!turn.hide(true, 2, &Idle, later));
        assert!(!turn.hide(true, 2, &Idle, later));
    }

    #[test]
    fn turns_keep_real_time_across_slow_presents_and_release_on_exit_or_skip() {
        for factor in [1, 2, 4] {
            let mut turn = Turn::default();
            let mut now = std::time::Instant::now();
            assert!(!turn.hide(true, factor, &Idle, now));
            for intervals in [1, 2, 1, 3] {
                now += std::time::Duration::from_nanos(16_666_667 * u64::from(intervals));
                let ticks = if factor == 1 { 1 } else { factor * intervals };
                for n in 1..=ticks {
                    assert_eq!(turn.hide(true, factor, &Idle, now), n < ticks);
                }
            }
            now += std::time::Duration::from_secs(1);
            assert_eq!(turn.hide(true, factor, &Prompt, now), factor != 1);
            assert!(!turn.hide(true, factor, &Fade(16), now));
            assert!(turn.hide(true, factor, &Resolve, now));
            assert!(!turn.hide(true, factor, &Fade(0), now));
            assert!(!turn.hide(false, factor, &Prompt, now));
            assert!(!turn.hide(true, factor, &Idle, now));
        }
    }

    #[test]
    fn an_overloaded_turn_still_presents_at_least_every_twelfth_pass() {
        let mut turn = Turn::default();
        let mut now = std::time::Instant::now();
        assert!(!turn.hide(true, 4, &Idle, now));
        for delay in [17, 1000] {
            now += std::time::Duration::from_millis(delay);
            for i in 1..=36 {
                assert_eq!(turn.hide(true, 4, &Prompt, now), i % 12 != 0);
                now += std::time::Duration::from_millis(if i % 12 == 0 { 17 } else { 5 });
            }
        }
    }

    #[test]
    fn a_press_on_entry_or_on_a_queue_change_is_not_a_skip() {
        let mut skip = Skip::default();
        assert_eq!(skip.step(None, Some(false)), Idle);
        for index in 0..2 {
            assert_eq!(skip.step(Some(index), Some(true)), Prompt);
            assert_eq!(skip.step(Some(index), None), Prompt);
            assert_eq!(skip.step(Some(index), Some(true)), Prompt);
            assert_eq!(skip.step(Some(index), Some(true)), Prompt);
            assert_eq!(skip.step(Some(index), Some(false)), Prompt);
        }
        assert_eq!(skip.step(Some(1), Some(true)), Fade(16));
    }

    #[test]
    fn held_execute_never_skips_and_a_tap_only_finishes_one_action() {
        let mut skip = Skip::default();
        assert_eq!(skip.step(None, Some(true)), Idle);
        assert_eq!(skip.step(Some(0), Some(true)), Prompt);
        assert_eq!(skip.step(Some(0), Some(true)), Prompt);
        assert_eq!(skip.step(Some(0), Some(false)), Prompt);
        for i in 1..=8 {
            assert_eq!(skip.step(Some(0), Some(i == 1)), Fade((i * 16).min(127)));
        }
        for _ in 0..433 {
            assert_eq!(skip.step(Some(0), Some(false)), Resolve);
        }
        for i in (0..8).rev() {
            assert_eq!(skip.step(Some(1), Some(true)), Fade(i * 16));
        }
        assert_eq!(skip.step(Some(1), Some(true)), Prompt);
        assert_eq!(skip.step(None, Some(false)), Idle);
    }

    #[test]
    fn ending_during_fade_reverses_without_a_jump() {
        let mut skip = Skip::default();
        assert_eq!(skip.step(Some(0), Some(false)), Prompt);
        assert_eq!(skip.step(Some(0), Some(true)), Fade(16));
        assert_eq!(skip.step(Some(0), Some(false)), Fade(32));
        assert_eq!(skip.step(None, Some(false)), Fade(16));
        assert_eq!(skip.step(None, Some(false)), Fade(0));
        assert_eq!(skip.step(None, Some(true)), Idle);
    }
}
