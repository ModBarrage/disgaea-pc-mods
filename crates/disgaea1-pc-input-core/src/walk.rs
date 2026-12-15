//! Battle walk speed, its own saved value, and the native-frame schedule.

use crate::geo::{self, Edit, Hook, Site, Speed, Switch};
use crate::modmenu::Memory;
use std::sync::atomic::{AtomicU32, Ordering};

pub(crate) const KEY: &str = "walk-speed/walk-speed";
pub(crate) const HEADER: &str = "disgaea1-walk-speed 1";
pub(crate) const STEPPER: usize = 0x4_75c0;

const fn call_site(rva: usize, hook: Hook) -> Site {
    Site {
        rva,
        edit: Edit::Call {
            target: STEPPER,
            hook,
        },
    }
}

pub(crate) const SITES: [Site; 3] = [
    call_site(0x5_d60e, Hook::WalkStep),
    call_site(0x4_d2b4, Hook::WalkEnemyStep),
    call_site(0x5_82e8, Hook::WalkStep),
];
pub(crate) const WAIT_LOAD: Site = Site {
    rva: 0xb_cfe7,
    edit: Edit::Code {
        stock: &[0x89, 0x71, 0x20, 0x89, 0x41, 0x10],
        hook: Hook::WalkWaitLoad,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Unread,
    Ready { fast: bool },
    Removing,
    Refused,
}

impl State {
    pub(crate) fn after_switch(self, want: bool, result: &Result<(), Switch>) -> Self {
        match (self, result) {
            (Self::Removing, Ok(())) => Self::Refused,
            (_, Ok(())) => Self::Ready { fast: want },
            (Self::Ready { fast: true } | Self::Removing, Err(_)) if !want => Self::Removing,
            _ => Self::Refused,
        }
    }
}

pub(crate) fn set_terrain(
    memory: &mut impl Memory,
    actor: usize,
    height: u32,
    tile: u8,
) -> Result<(), Switch> {
    let height_at = actor + 0x164;
    let tile_at = actor + 0x26c;
    let mut old_height = [0; 4];
    let mut old_tile = [0];
    if !memory.read(height_at, &mut old_height) {
        return Err(Switch::Unexpected(height_at));
    }
    if !memory.read(tile_at, &mut old_tile) {
        return Err(Switch::Unexpected(tile_at));
    }
    if old_height == height.to_le_bytes() && old_tile[0] == tile {
        return Ok(());
    }
    geo::switch_bytes(
        memory,
        &[
            (
                height_at,
                old_height.to_vec(),
                height.to_le_bytes().to_vec(),
            ),
            (tile_at, old_tile.to_vec(), vec![tile]),
        ],
    )
}

/// Apply a shared countdown step and return the unused part attributable to
/// Walk Speed. The baseline decrement and a Geo-only debit never carry.
pub(crate) fn wait_debit(left: u32, step: u32, walk: u32) -> (u32, u32) {
    (
        left.saturating_sub(step),
        step.min(walk).saturating_sub(left),
    )
}

/// The VM spends one native frame loading a Wait. The remaining native
/// walk steps and any tail of the immediately preceding Wait belong to the
/// newly loaded countdown.
pub(crate) fn wait_load(duration: u32, walk: u32, tail: u32) -> (u32, u32) {
    let credit = walk.saturating_sub(1) + tail;
    (
        duration.saturating_sub(credit),
        credit.saturating_sub(duration),
    )
}

struct WaitTail {
    context: usize,
    pc: usize,
    steps: u32,
    fresh: bool,
}

pub(crate) struct WaitTails(Vec<WaitTail>);

impl WaitTails {
    pub(crate) const fn new() -> Self {
        Self(Vec::new())
    }

    pub(crate) fn remember(&mut self, context: usize, pc: usize, steps: u32) {
        self.0.retain(|tail| tail.context != context);
        self.0.push(WaitTail {
            context,
            pc,
            steps,
            fresh: true,
        });
    }

    pub(crate) fn take(&mut self, context: usize, pc: usize) -> u32 {
        let Some(at) = self.0.iter().position(|tail| tail.context == context) else {
            return 0;
        };
        let tail = self.0.swap_remove(at);
        if tail.pc == pc { tail.steps } else { 0 }
    }

    pub(crate) fn finish_frame(&mut self, locked: bool) {
        self.0
            .retain_mut(|tail| locked && std::mem::replace(&mut tail.fresh, false));
    }
}

pub(crate) fn enabled<'a>(mut applied: impl Iterator<Item = (&'a str, bool)>) -> bool {
    applied.any(|(key, on)| on && key == KEY)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Setting {
    Timed(Speed),
    Teleport,
}

impl Setting {
    // The two native coordinate arrays have 64 slots each. Allow 128
    // updates per slot (flat travel takes 15, uphill flight 45), keeping
    // a stalled animation from spinning forever on the game thread.
    const TELEPORT_BUDGET: u32 = 64 * 128;

    pub(crate) fn budget(self) -> u32 {
        match self {
            Self::Timed(speed) => speed.factor(),
            Self::Teleport => Self::TELEPORT_BUDGET,
        }
    }

    pub(crate) fn load(source: &AtomicU32) -> Self {
        match source.load(Ordering::Relaxed) {
            Self::TELEPORT_BUDGET => Self::Teleport,
            budget => Self::Timed(Speed::from_factor(budget).unwrap_or(Speed::DEFAULT)),
        }
    }

    pub(crate) fn camera_factor(self) -> u32 {
        self.budget().min(Speed::Four.factor())
    }

    pub(crate) fn changed(self, left: u8) -> Self {
        match (self, left == 2) {
            (Self::Timed(Speed::Four), false) | (Self::Timed(Speed::One), true) => Self::Teleport,
            (Self::Teleport, true) => Self::Timed(Speed::Four),
            (Self::Teleport, false) => Self::Timed(Speed::One),
            (Self::Timed(speed), _) => Self::Timed(geo::changed(speed, left)),
        }
    }

    pub(crate) fn value(self) -> &'static str {
        match self {
            Self::Timed(Speed::One) => "1",
            Self::Timed(Speed::Two) => "2",
            Self::Timed(Speed::Four) => "4",
            Self::Teleport => "teleport",
        }
    }

    // The caller owns encounter boundaries. On a teleport it also
    // supplies the final update of the last segment before drawing.
    pub(crate) fn pending(self, encounter: bool, left: u16, path: impl FnOnce() -> bool) -> bool {
        if encounter {
            left > 1
        } else {
            left > u16::from(self == Self::Teleport) || path()
        }
    }

    pub(crate) fn label(self) -> &'static [u8] {
        match self {
            Self::Timed(speed) => speed.label(),
            Self::Teleport => &[
                0x82, 0x73, 0x82, 0x85, 0x82, 0x8c, 0x82, 0x85, 0x82, 0x90, 0x82, 0x8f, 0x82, 0x92,
                0x82, 0x94, 0,
            ],
        }
    }
}

pub(crate) fn parse_file(text: &str) -> Result<Setting, String> {
    if text.lines().eq([HEADER, "speed teleport"]) {
        return Ok(Setting::Teleport);
    }
    geo::parse_speed_file(text, HEADER).map(Setting::Timed)
}

pub(crate) fn file_text(setting: Setting) -> String {
    format!("{HEADER}\nspeed {}\n", setting.value())
}

pub(crate) fn encounter_budget(
    speed: Speed,
    previous: bool,
    left: u16,
    index: u16,
    carry: u32,
) -> u32 {
    let factor = speed.factor();
    if previous && left == 0 && carry >> 8 == u32::from(index) {
        factor + (carry & 0xff).min(factor - 1)
    } else {
        factor
    }
}

pub(crate) fn encounter_carry(budget: u32, stood: u32, left: u16, length: u16, index: u16) -> u32 {
    if left == 1 && length != 0 && stood < budget {
        u32::from(index) << 8 | (budget - stood)
    } else {
        0
    }
}

/// Run the battle stepper and pay for extra native actor updates only while
/// this walk has work left. One actor update still belongs to the outer frame.
pub(crate) fn pace(
    budget: u32,
    mut step: impl FnMut() -> usize,
    mut pending: impl FnMut() -> bool,
    mut advance: impl FnMut() -> bool,
) -> (usize, u32) {
    let mut result = step();
    let mut stood = 1;
    while stood < budget && pending() {
        if !advance() {
            break;
        }
        result = step();
        stood += 1;
    }
    (result, stood)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn routes_preserve_each_native_step_even_when_teleporting() {
        let selected = Setting::Timed(Speed::Four).changed(0);
        let active = AtomicU32::new(selected.budget());
        let teleport = Setting::load(&active);
        assert_eq!(teleport.camera_factor(), 4);
        for (speed, length, updates, encounter, expected) in [
            (Setting::Timed(Speed::One), 4, 15, false, 60),
            (Setting::Timed(Speed::Two), 4, 15, false, 30),
            (Setting::Timed(Speed::Four), 4, 15, false, 15),
            (teleport, 4, 15, false, 1),
            (teleport, 8, 15, false, 1),
            (teleport, 63, 45, false, 1),
            (teleport, 4, 15, true, 4),
        ] {
            let tiles = Cell::new(length);
            let left = Cell::new(0);
            let advances = Cell::new(0);
            let mut actual = 0;
            let step = || {
                if tiles.get() != 0 && left.get() == 0 {
                    tiles.set(tiles.get() - 1);
                    left.set(updates);
                }
                usize::from(tiles.get() == 0)
            };
            let pending = || tiles.get() != 0 || left.get() != 0;
            let advance = || {
                if left.get() > 0 {
                    left.set(left.get() - 1);
                    advances.set(advances.get() + 1);
                }
                true
            };
            while pending() {
                let (_, stood) = pace(
                    speed.budget(),
                    step,
                    || speed.pending(encounter, left.get(), || tiles.get() != 0),
                    advance,
                );
                if encounter {
                    assert_eq!((stood, left.get()), (15, 1));
                } else if speed == Setting::Teleport {
                    assert_eq!(
                        (stood, tiles.get(), left.get()),
                        (u32::from(length * updates), 0, 1)
                    );
                }
                advance();
                actual += 1;
            }
            assert_eq!(advances.get(), length * updates);
            assert_eq!(actual, expected, "{speed:?}");
        }
    }

    #[test]
    fn stalled_teleport_yields_to_the_game_thread() {
        let mut advances = 0;
        let (_, stood) = pace(
            Setting::Teleport.budget(),
            || 0,
            || true,
            || {
                advances += 1;
                assert!(advances < 8192);
                true
            },
        );
        assert_eq!((stood, advances), (8192, 8191));
    }

    #[test]
    fn teleport_yields_at_encounters_and_skips_extra_updates_without_a_path() {
        let speed = Setting::Teleport;
        assert!(!speed.pending(false, 0, || false));
        assert!(speed.pending(false, 1, || true));
        assert!(!speed.pending(true, 1, || true));
        assert!(!speed.pending(true, 0, || true));
        assert!(speed.pending(true, 2, || true));
        assert!(speed.pending(true, 2, || false));
        assert!(!speed.pending(true, 1, || false));
        let (result, stood) = pace(
            speed.budget(),
            || 1,
            || speed.pending(false, 0, || false),
            || panic!("no approved path"),
        );
        assert_eq!((result, stood), (1, 1));
    }

    #[test]
    fn teleport_wraps_only_on_walk_and_round_trips() {
        let mut setting = Setting::Timed(Speed::One);
        for expected in [
            Setting::Timed(Speed::Two),
            Setting::Timed(Speed::Four),
            Setting::Teleport,
            Setting::Timed(Speed::One),
        ] {
            assert_eq!(setting.changed(0), expected);
            assert_eq!(expected.changed(2), setting);
            assert_eq!(Setting::load(&AtomicU32::new(expected.budget())), expected);
            setting = expected;
        }
        let text = "disgaea1-walk-speed 1\nspeed teleport\n";
        assert_eq!(file_text(Setting::Teleport), text);
        assert_eq!(parse_file(text), Ok(Setting::Teleport));
        assert!(parse_file(&format!("{text}speed 4\n")).is_err());
        assert!(geo::parse_file("disgaea1-geo-speed 1\nspeed teleport\n").is_err());
        assert_eq!(geo::changed(Speed::Four, 0), Speed::One);
        assert_eq!(
            Setting::Teleport.label(),
            b"\x82s\x82\x85\x82\x8c\x82\x85\x82\x90\x82\x8f\x82\x92\x82\x94\0"
        );
    }

    #[test]
    fn encounter_tiles_yield_at_the_boundary_and_repay_the_unused_steps() {
        for (speed, expected) in [(Speed::Two, [8, 7, 8, 7]), (Speed::Four, [4, 4, 4, 3])] {
            for length in [4_u16, 8] {
                let tiles = Cell::new(length);
                let left = Cell::new(0_u16);
                let mut frames = Vec::new();
                let mut elapsed = 0;
                let mut carry = 0;
                while tiles.get() != 0 || left.get() != 0 {
                    let index = length - tiles.get() + 1;
                    let budget = encounter_budget(speed, true, left.get(), index, carry);
                    let (_, stood) = pace(
                        budget,
                        || {
                            if left.get() == 0 {
                                tiles.set(tiles.get() - 1);
                                left.set(15);
                            }
                            0
                        },
                        || left.get() > 1,
                        || {
                            left.set(left.get() - 1);
                            true
                        },
                    );
                    carry = encounter_carry(
                        budget,
                        stood,
                        left.get(),
                        tiles.get(),
                        length - tiles.get() + 1,
                    );
                    left.set(left.get() - 1);
                    elapsed += 1;
                    if left.get() == 0 {
                        frames.push(elapsed);
                        elapsed = 0;
                    }
                }
                assert_eq!(frames, expected.repeat(usize::from(length / 4)));
                assert_eq!(carry, 0, "arrival cannot give a new walk credit");
            }
        }
        let carry = encounter_carry(4, 2, 1, 3, 4);
        assert_eq!(encounter_budget(Speed::Four, true, 0, 4, carry), 6);
        assert_eq!(encounter_budget(Speed::Four, false, 0, 4, carry), 4);
        assert_eq!(encounter_budget(Speed::Four, true, 0, 1, carry), 4);
    }

    #[test]
    fn walk_patch_admits_the_three_literal_stock_calls() {
        for (site, (rva, original, expected)) in SITES.iter().zip([
            (0x5_d60e, [0xe8, 0xad, 0x9f, 0xfe, 0xff], Hook::WalkStep),
            (
                0x4_d2b4,
                [0xe8, 0x07, 0xa3, 0xff, 0xff],
                Hook::WalkEnemyStep,
            ),
            (0x5_82e8, [0xe8, 0xd3, 0xf2, 0xfe, 0xff], Hook::WalkStep),
        ]) {
            let (stock, new) = site.bytes(0xb4_0000, &|hook| {
                assert_eq!(hook, expected);
                0x17_0000
            });
            assert_eq!(site.rva, rva);
            assert_eq!(stock, original);
            assert_ne!(stock, new);
        }
        let (stock, new) = WAIT_LOAD.bytes(0xb4_0000, &|hook| {
            assert_eq!(hook, Hook::WalkWaitLoad);
            0x17_0000
        });
        assert_eq!(stock, [0x89, 0x71, 0x20, 0x89, 0x41, 0x10]);
        assert_eq!(new[0], 0xe8);
        assert_eq!(new[5], 0x90);
    }

    #[test]
    fn fixed_waits_keep_native_walk_steps_at_both_edges() {
        assert_eq!(wait_load(30, 2, 0), (29, 0));
        assert_eq!(wait_debit(3, 2, 2), (1, 0));
        assert_eq!(wait_debit(1, 2, 2), (0, 1));
        assert_eq!(wait_load(120, 2, 1), (118, 0));
        assert_eq!(wait_debit(1, 4, 4), (0, 3));
        assert_eq!(wait_load(120, 4, 3), (114, 0));
        assert_eq!(wait_debit(1, 4, 1), (0, 0), "Geo-only debit");
        assert_eq!(wait_load(120, 1, 0), (120, 0), "stock Wait load");
    }

    #[test]
    fn fixed_wait_credit_requires_the_next_opcode_in_the_same_live_context() {
        let mut tails = WaitTails::new();
        tails.remember(10, 20, 3);
        tails.remember(11, 20, 2);
        assert_eq!(tails.take(12, 20), 0);
        assert_eq!(tails.take(10, 24), 0);
        assert_eq!(
            tails.take(10, 20),
            0,
            "a different opcode discards the tail"
        );
        tails.finish_frame(true);
        assert_eq!(tails.take(11, 20), 2, "one whole frame may intervene");
        assert_eq!(tails.take(11, 20), 0, "the credit cannot repeat");

        tails.remember(10, 24, 1);
        tails.remember(10, 28, 2);
        tails.finish_frame(true);
        tails.finish_frame(true);
        assert_eq!(tails.take(10, 28), 0, "old credit expires");
        tails.remember(10, 24, 1);
        tails.finish_frame(false);
        assert_eq!(
            tails.take(10, 24),
            0,
            "an unlocked frame expires all credit"
        );
    }

    #[test]
    fn speeds_round_trip_in_their_own_file() {
        assert!(enabled(
            [
                ("geo-speed/geo-speed", false),
                ("walk-speed/walk-speed", true)
            ]
            .into_iter()
        ));
        assert!(!enabled(
            [
                ("geo-speed/geo-speed", true),
                ("walk-speed/walk-speed", false)
            ]
            .into_iter()
        ));
        for (factor, speed) in [(1, Speed::One), (2, Speed::Two), (4, Speed::Four)] {
            let text = format!("disgaea1-walk-speed 1\nspeed {factor}\n");
            assert_eq!(file_text(Setting::Timed(speed)), text);
            assert_eq!(parse_file(&text), Ok(Setting::Timed(speed)));
        }
        for bad in [
            "disgaea1-geo-speed 1\nspeed 2\n",
            "disgaea1-walk-speed 1\nspeed 3\n",
            "disgaea1-walk-speed 1\nspeed 2\nspeed 4\n",
        ] {
            assert!(parse_file(bad).is_err());
        }
    }
}
