//! One fresh confirm during one running battle action. The last black frame
//! stays on the display while the engine resolves the rest of that action.
//! A running Geo sequence (Geo Speed) is one such action, from the first
//! advance of its chain until control returns.

#[derive(Default)]
pub(crate) struct Skip {
    action: Option<usize>,
    down: bool,
    shade: u8,
    leaving: bool,
    /// The hide has begun: a pass drew black, or [`HOLD`] passes did not.
    shown: bool,
    /// Passes the black frame has waited for a pass that draws it.
    held: u8,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Frame {
    Idle,
    Prompt,
    Fade(u8),
    Resolve,
    /// Also omit tile-flip requests: zero volume alone still takes voices.
    ResolveGeo,
}

impl Frame {
    pub(crate) fn resolving(&self) -> bool {
        matches!(self, Self::Resolve | Self::ResolveGeo)
    }
}

/// The flip call is a Geo-only prerequisite, never a skill or turn hook.
#[derive(Default, PartialEq, Eq)]
pub(crate) enum TileHook {
    #[default]
    Stock,
    Hooked,
    Refused,
}

impl TileHook {
    /// Admit Geo skip only with its sound guard. A failed removal leaves
    /// the forwarding call inert and refuses further changes this launch.
    pub(crate) fn sync(
        &mut self,
        skill: bool,
        enemy: bool,
        geo: bool,
        switch: impl FnOnce(bool) -> bool,
    ) -> (bool, bool) {
        // Always attempt restoration when Geo turns off, even if a sibling
        // keeps the shared presentation sites installed.
        let admitted = self.switch_geo(geo, switch);
        (admitted, !skill && !enemy && !admitted)
    }

    fn switch_geo(&mut self, on: bool, switch: impl FnOnce(bool) -> bool) -> bool {
        if *self == Self::Refused {
            return false;
        }
        if on != (*self == Self::Hooked) {
            if !switch(on) {
                *self = Self::Refused;
                return false;
            }
            *self = if on { Self::Hooked } else { Self::Stock };
        }
        on
    }
}

const BLACK: u8 = 8;

/// The most passes the black frame waits to be drawn before the hide begins
/// anyway. The game skips the swap on some passes (a third of them in the
/// hidden lab, never more than three in a row outside a hide, measured).
const HOLD: u8 = 4;

/// The action a running Geo sequence counts as: never a queue index (at
/// most 63), so a skill that leads into a sequence is a change of action.
const GEO: usize = usize::MAX;

/// The first chain phase can still draw the idle HUD with its raised gauge.
/// Wait for the chain to advance before offering Skip or accepting a press.
/// A cascade can return to state zero, so only inspect it at entry.
#[derive(Default)]
pub(crate) struct Sequence {
    member: bool,
    started: bool,
}

impl Sequence {
    /// Return whether the chain owns the action, even on the waiting frame:
    /// a lingering skill must not supply a prompt or take the press instead.
    pub(crate) fn advance(
        &mut self,
        words: Option<(u32, u32)>,
        state: impl FnOnce() -> Option<usize>,
    ) -> bool {
        self.member = crate::geo::sequence_after_frame(self.member, words);
        if !self.member {
            self.started = false;
        } else if !self.started && crate::geo::sequence_after_frame(false, words) {
            // A gauge can continue a chain, but its stale state word can
            // never start the prompt if we missed the chain's advance.
            self.started = state().is_some_and(|s| s != 0);
        }
        self.member
    }

    /// A skippable sequence takes precedence over a skill, even before its
    /// prompt starts. A skipped skill leading into it therefore fades back.
    pub(crate) fn action(&self, skill: Option<usize>, eligible: bool) -> Option<usize> {
        if eligible {
            self.started.then_some(GEO)
        } else {
            skill
        }
    }
}

/// Whether this frame's Geo sequence may be skipped: Geo Speed is `on`
/// (applied and admitted), the battle is in a sequence (`latch`,
/// [`crate::geo::sequence_after_frame`]), no scene script holds the
/// player's input (the script lock reads 0: never in the scripted Geo
/// tutorial) and the scene is a battle (scene state 11). A word that cannot
/// be read is no skip.
pub(crate) const fn skippable(
    on: bool,
    latch: bool,
    lock: Option<usize>,
    scene: Option<usize>,
) -> bool {
    on && latch && matches!(lock, Some(0)) && matches!(scene, Some(11))
}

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
        if !enemy || factor == 1 || matches!(frame, Frame::Fade(_)) || frame.resolving() {
            *self = Self::default();
            return frame.resolving();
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
    /// One pass: `drawn` is whether the game drew a pass since the last
    /// call. A level set here is drawn by the next drawn pass, so the hide
    /// waits until a pass has drawn the black one (or [`HOLD`] passes):
    /// without that a pass that skipped its swap left the last dim step on
    /// the display through the whole hide.
    pub(crate) fn step(&mut self, action: Option<usize>, down: Option<bool>, drawn: bool) -> Frame {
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
            if !self.leaving && action == Some(GEO) {
                // A chain seen during the fade has not offered its prompt.
                // Treat the next pass as its entry, even on a fresh edge.
                self.action = None;
            }
        } else if self.shade == BLACK {
            if self.shown || drawn || self.held == HOLD {
                self.shown = true;
                return if action == Some(GEO) {
                    Frame::ResolveGeo
                } else {
                    Frame::Resolve
                };
            }
            self.held += 1;
        } else {
            self.shade += 1;
        }
        if self.shade != BLACK {
            self.shown = false;
            self.held = 0;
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
        assert_eq!(skip.step(None, Some(false), true), Idle);
        for index in 0..2 {
            assert_eq!(skip.step(Some(index), Some(true), true), Prompt);
            assert_eq!(skip.step(Some(index), None, true), Prompt);
            assert_eq!(skip.step(Some(index), Some(true), true), Prompt);
            assert_eq!(skip.step(Some(index), Some(true), true), Prompt);
            assert_eq!(skip.step(Some(index), Some(false), true), Prompt);
        }
        assert_eq!(skip.step(Some(1), Some(true), true), Fade(16));
    }

    #[test]
    fn held_execute_never_skips_and_a_tap_only_finishes_one_action() {
        let mut skip = Skip::default();
        assert_eq!(skip.step(None, Some(true), true), Idle);
        assert_eq!(skip.step(Some(0), Some(true), true), Prompt);
        assert_eq!(skip.step(Some(0), Some(true), true), Prompt);
        assert_eq!(skip.step(Some(0), Some(false), true), Prompt);
        for i in 1..=8 {
            assert_eq!(
                skip.step(Some(0), Some(i == 1), true),
                Fade((i * 16).min(127))
            );
        }
        for _ in 0..433 {
            assert_eq!(skip.step(Some(0), Some(false), true), Resolve);
        }
        for i in (0..8).rev() {
            assert_eq!(skip.step(Some(1), Some(true), true), Fade(i * 16));
        }
        assert_eq!(skip.step(Some(1), Some(true), true), Prompt);
        assert_eq!(skip.step(None, Some(false), true), Idle);
    }

    #[test]
    fn a_geo_sequence_after_a_skipped_skill_fades_back_and_needs_its_own_press() {
        let mut skip = Skip::default();
        let sequence = Sequence {
            member: true,
            started: true,
        };
        let frame = |skip: &mut Skip, skill, geo, down| {
            skip.step(sequence.action(skill, geo), Some(down), true)
        };
        assert_eq!(frame(&mut skip, Some(3), false, false), Prompt);
        assert_eq!(frame(&mut skip, Some(3), false, true), Fade(16));
        for _ in 0..7 {
            frame(&mut skip, Some(3), false, false);
        }
        assert_eq!(frame(&mut skip, Some(3), false, false), Resolve);
        // Even were the skill's queue entry still active as its chain starts
        // (measured: the queue is empty through every sequence), the
        // sequence takes over and the picture comes back.
        for i in (0..8).rev() {
            assert_eq!(frame(&mut skip, Some(3), true, true), Fade(i * 16));
        }
        // A press held from before is no press.
        assert_eq!(frame(&mut skip, Some(3), true, true), Prompt);
        assert_eq!(frame(&mut skip, None, true, true), Prompt);
        assert_eq!(frame(&mut skip, None, true, false), Prompt);
        assert_eq!(frame(&mut skip, None, true, true), Fade(16));
        for _ in 0..7 {
            frame(&mut skip, None, true, false);
        }
        // One press: black through the chain, its cascades and the gauge,
        // whatever is pressed meanwhile, until the sequence ends.
        for i in 0..600 {
            assert_eq!(frame(&mut skip, None, true, i % 2 == 0), ResolveGeo);
        }
        for i in (0..8).rev() {
            assert_eq!(frame(&mut skip, None, false, false), Fade(i * 16));
        }
        assert_eq!(frame(&mut skip, None, false, false), Idle);
        // With Skip This Skill off the sequence alone is the action.
        assert_eq!(sequence.action(None, true), Some(GEO));
        assert_eq!(sequence.action(Some(63), false), Some(63));
        assert_eq!(sequence.action(None, false), None);
        let waiting = Sequence::default();
        assert_eq!(waiting.action(Some(3), true), None);
        assert_eq!(waiting.action(Some(3), false), Some(3));
    }

    #[test]
    fn a_geo_prompt_must_enter_after_the_skill_fades_back_before_a_fresh_press() {
        for words in [(150, 0), (200, 10)] {
            for held in [false, true] {
                let mut skip = Skip::default();
                let mut sequence = Sequence::default();
                assert_eq!(skip.step(Some(3), Some(false), true), Prompt);
                for i in 0..8 {
                    skip.step(Some(3), Some(i == 0), true);
                }
                assert_eq!(skip.step(Some(3), Some(false), true), Resolve);
                let mut tick = |state, down| {
                    let chain = sequence.advance(Some(words), || Some(state));
                    skip.step(sequence.action(Some(3), chain), Some(down), true)
                };
                assert_eq!(tick(0, held), Fade(112));
                for i in (0..7).rev() {
                    assert_eq!(tick(1, held), Fade(i * 16));
                }
                // Even a fresh press here precedes the first Geo prompt.
                assert_eq!(tick(1, true), Prompt);
                assert_eq!(tick(1, true), Prompt);
                assert_eq!(tick(1, false), Prompt);
                assert_eq!(tick(1, true), Fade(16));
            }
        }
    }

    #[test]
    fn a_skills_successor_in_the_queue_keeps_its_existing_post_fade_edge() {
        let mut skip = Skip::default();
        assert_eq!(skip.step(Some(0), Some(false), true), Prompt);
        for i in 0..8 {
            skip.step(Some(0), Some(i == 0), true);
        }
        assert_eq!(skip.step(Some(0), Some(false), true), Resolve);
        for i in (0..8).rev() {
            assert_eq!(skip.step(Some(1), Some(false), true), Fade(i * 16));
        }
        assert_eq!(skip.step(Some(1), Some(true), true), Fade(16));
    }

    #[test]
    fn a_geo_gauge_cannot_start_admission_or_give_a_waiting_sequence_to_a_skill() {
        for (chain, gauge) in [((150, 0), (160, 0)), ((200, 10), (200, 11))] {
            for state in [Some(0), None] {
                let mut sequence = Sequence::default();
                assert!(sequence.advance(Some(chain), || state));
                for stale in [0, 1] {
                    let member = sequence.advance(Some(gauge), || Some(stale));
                    assert!(member, "a contiguous gauge is still part of the chain");
                    assert_eq!(sequence.action(Some(3), member), None);
                }
                assert!(!sequence.advance(None, || None));
                assert!(!sequence.advance(Some(gauge), || Some(1)));
            }
        }
    }

    #[test]
    fn only_hidden_geo_passes_must_drop_tile_voices() {
        let run = |action| {
            let mut skip = Skip::default();
            assert_eq!(skip.step(Some(action), Some(false), true), Prompt);
            for i in 0..8 {
                assert_eq!(
                    skip.step(Some(action), Some(i == 0), true),
                    Fade(((i + 1) * 16).min(127))
                );
            }
            let hidden = skip.step(Some(action), Some(false), true);
            assert_eq!(skip.step(None, Some(false), true), Fade(112));
            hidden
        };
        let skill = run(3);
        let geo = run(GEO);
        assert_eq!(skill, Resolve);
        assert_eq!(geo, ResolveGeo);
        for frame in [geo, skill] {
            assert!(frame.resolving());
            assert!(Turn::default().hide(true, 4, &frame, std::time::Instant::now()));
        }
    }

    #[test]
    fn the_tile_hook_follows_geo_only_and_stays_inert_after_refusal() {
        for (skill, enemy) in [(true, false), (false, true), (true, true), (false, false)] {
            let mut hook = TileHook::default();
            let mut edits = Vec::new();
            for on in [false, true, true, false, false, true] {
                assert_eq!(
                    hook.sync(skill, enemy, on, |install| {
                        edits.push(install);
                        true
                    }),
                    (on, !skill && !enemy && !on)
                );
            }
            assert_eq!(edits, [true, false, true]);
            for (mut hook, on) in [(hook, false), (TileHook::Stock, true)] {
                let refused = (false, !skill && !enemy);
                assert_eq!(
                    hook.sync(skill, enemy, on, |install| {
                        assert_eq!(install, on);
                        false
                    }),
                    refused
                );
                for enabled in [false, true] {
                    let result =
                        hook.sync(skill, enemy, enabled, |_| panic!("retried a refused edit"));
                    assert_eq!(result, refused);
                    let sequence = Sequence {
                        member: true,
                        started: true,
                    };
                    assert_eq!(sequence.action(Some(3), result.0), Some(3));
                }
            }
        }
    }

    #[test]
    fn the_raised_gauge_has_neither_prompt_nor_press_before_the_first_chain_step() {
        for (chain, gauge) in [((150, 0), (160, 0)), ((200, 10), (200, 11))] {
            let mut skip = Skip::default();
            let mut sequence = Sequence::default();
            let mut tick = |words, state, down| {
                let chain = sequence.advance(words, || state);
                let action = sequence.action(None, skippable(true, chain, Some(0), Some(11)));
                skip.step(action, Some(down), true)
            };
            assert_eq!(tick(Some(chain), Some(0), false), Idle);
            assert_eq!(tick(Some(chain), None, true), Idle);
            assert_eq!(tick(Some(chain), Some(1), true), Prompt);
            assert_eq!(tick(Some(chain), Some(0), true), Prompt);
            assert_eq!(tick(Some(chain), Some(2), false), Prompt);
            assert_eq!(tick(Some(chain), Some(0), false), Prompt);
            assert_eq!(tick(Some(gauge), Some(0), false), Prompt);
            assert_eq!(tick(Some(gauge), Some(0), true), Fade(16));
            assert_eq!(tick(None, None, false), Fade(0));
            assert_eq!(tick(Some(gauge), Some(0), false), Idle);
            assert_eq!(tick(Some(chain), Some(0), true), Idle);
            assert_eq!(tick(Some(chain), Some(1), false), Prompt);
            assert_eq!(tick(Some(chain), Some(0), true), Fade(16));
        }
    }

    #[test]
    fn a_sequence_is_skippable_only_in_an_unlocked_battle_with_geo_speed_on() {
        assert!(skippable(true, true, Some(0), Some(11)));
        // Geo Speed off, refused or not yet admitted; no sequence.
        assert!(!skippable(false, true, Some(0), Some(11)));
        assert!(!skippable(true, false, Some(0), Some(11)));
        // A scene script holds the input (the scripted Geo tutorial), or the
        // lock cannot be read.
        assert!(!skippable(true, true, Some(1), Some(11)));
        assert!(!skippable(true, true, None, Some(11)));
        // Not a battle scene, or the scene cannot be read.
        assert!(!skippable(true, true, Some(0), Some(10)));
        assert!(!skippable(true, true, Some(0), None));
    }

    #[test]
    fn ending_during_fade_reverses_without_a_jump() {
        let mut skip = Skip::default();
        assert_eq!(skip.step(Some(0), Some(false), true), Prompt);
        assert_eq!(skip.step(Some(0), Some(true), true), Fade(16));
        assert_eq!(skip.step(Some(0), Some(false), true), Fade(32));
        assert_eq!(skip.step(None, Some(false), true), Fade(16));
        assert_eq!(skip.step(None, Some(false), true), Fade(0));
        assert_eq!(skip.step(None, Some(true), true), Idle);
    }

    #[test]
    fn the_hide_waits_for_a_pass_that_draws_the_black_frame() {
        // Every pass drawn: black on the eighth pass, the hide on the ninth,
        // as before (a skill's timing at 1x is unchanged).
        let to_black = |undrawn: &[usize]| {
            let mut skip = Skip::default();
            assert_eq!(skip.step(Some(0), Some(false), true), Prompt);
            let mut frames = Vec::new();
            let mut down = true;
            for pass in 1..=16 {
                frames.push(skip.step(Some(0), Some(down), !undrawn.contains(&pass)));
                down = false;
            }
            frames
        };
        let fade = |n: u8| (1..=n).map(|i| Fade((i * 16).min(127)));
        let all: Vec<_> = fade(8).chain((0..8).map(|_| Resolve)).collect();
        assert_eq!(to_black(&[]), all);
        // Undrawn passes before the black one change nothing.
        assert_eq!(to_black(&[3, 5, 8]), all);
        // The pass after black skipped its swap: black is set again until a
        // pass draws it, and the hide then holds whatever is undrawn.
        let held: Vec<_> = fade(8)
            .chain([Fade(127), Fade(127)])
            .chain((0..6).map(|_| Resolve))
            .collect();
        assert_eq!(to_black(&[9, 10, 12, 13, 14]), held);
        // A game that never draws hides after HOLD passes.
        let never: Vec<_> = fade(8)
            .chain((0..HOLD).map(|_| Fade(127)))
            .chain((0..8 - HOLD).map(|_| Resolve))
            .collect();
        assert_eq!(to_black(&(1..=16).collect::<Vec<_>>()), never);
        // Leaving while black is held fades straight back.
        let mut skip = Skip::default();
        skip.step(Some(0), Some(false), true);
        for i in 0..8 {
            skip.step(Some(0), Some(i == 0), true);
        }
        assert_eq!(skip.step(Some(0), Some(false), false), Fade(127));
        assert_eq!(skip.step(None, Some(false), false), Fade(112));
    }

    #[test]
    fn a_second_skip_waits_for_its_own_black_frame() {
        // One state machine across two skips (a skill, then its Geo chain):
        // the first spends part of its hold and resolves; the second, after
        // the fade back, waits its whole hold again.
        let mut skip = Skip::default();
        let sequence = Sequence {
            member: true,
            started: true,
        };
        let frame = |skip: &mut Skip, geo, down, drawn| {
            skip.step(sequence.action(Some(3), geo), Some(down), drawn)
        };
        assert_eq!(frame(&mut skip, false, false, true), Prompt);
        for i in 0..8 {
            frame(&mut skip, false, i == 0, true);
        }
        for _ in 0..2 {
            assert_eq!(frame(&mut skip, false, false, false), Fade(127));
        }
        assert_eq!(frame(&mut skip, false, false, true), Resolve);
        assert_eq!(frame(&mut skip, false, false, false), Resolve);
        for i in (0..8).rev() {
            assert_eq!(frame(&mut skip, true, false, false), Fade(i * 16));
        }
        assert_eq!(frame(&mut skip, true, false, true), Prompt);
        for i in 1..=8 {
            assert_eq!(
                frame(&mut skip, true, i == 1, true),
                Fade((i * 16).min(127))
            );
        }
        for _ in 0..HOLD {
            assert_eq!(frame(&mut skip, true, false, false), Fade(127));
        }
        assert_eq!(frame(&mut skip, true, false, false), ResolveGeo);
    }
}
