//! Battle presentation on the game thread, after the stock input/update call.

use super::geo::Code;
use super::menu::{BOX, BOX_LAYER, ROW, TEXT_COLOUR, TEXT_LAYER, game_call};
use super::{BASE, read_copy, read_word, write_copy};
use crate::battle::{Frame, Sequence, Skip, TileHook, Turn, remaining_factor, skippable};
use crate::geo::{self, Speed, Switch, switch_bytes};
use std::io::Read as _;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

const FILE: &str = "enemy-speed.txt";
const HEADER: &str = "disgaea1-enemy-speed 1";
static FACTOR: AtomicU32 = AtomicU32::new(0);
/// The renderer drew a pass since the last tick. Some passes run no
/// renderer and no swap (about a third in the hidden lab), so a fade level
/// set on one tick is only on the display once a later pass has drawn it.
static DRAWN: AtomicBool = AtomicBool::new(false);

pub(super) fn speed() -> Speed {
    Speed::from_factor(FACTOR.load(Ordering::Relaxed)).unwrap_or(Speed::DEFAULT)
}

fn load() -> Speed {
    let mut text = String::new();
    let result = super::geo::folder()
        .and_then(|folder| std::fs::File::open(folder.join(FILE)))
        .and_then(|file| file.take(geo::MAX_FILE + 1).read_to_string(&mut text));
    if result.is_ok()
        && let Ok(value) = geo::parse_speed_file(&text, HEADER)
    {
        return value;
    }
    Speed::DEFAULT
}

pub(super) fn step_setting(left: u8) {
    let factor = geo::changed(speed(), left).factor();
    FACTOR.store(factor, Ordering::Relaxed);
    let saved = super::geo::folder().and_then(|folder| {
        let staged = folder.join(format!("{FILE}.new"));
        std::fs::write(&staged, format!("{HEADER}\nspeed {factor}\n"))?;
        std::fs::rename(staged, folder.join(FILE))
    });
    if let Err(error) = saved {
        super::note(format_args!("enemy speed could not be saved: {error}"));
    }
}

const RENDER: usize = 0x10_9300;
const CALL: usize = 0x10_8ea0;
const VOLUME: usize = 0x4b_e4f0;

#[derive(Default)]
pub(super) struct Battle {
    skip: Skip,
    turn: Turn,
    pad: bool,
    installed: bool,
    refused: bool,
    hidden: Option<usize>,
    volume: Option<usize>,
    sequence: Sequence,
    tile: TileHook,
}

fn action(base: usize) -> Option<usize> {
    if read_word(base + 0x27_729c)? != 11 {
        return None;
    }
    let index = read_word(base + 0x1d_7c8c)?;
    let count = read_word(base + 0x1d_9cd0)?;
    if index >= count || count > 64 {
        return None;
    }
    let record = base + 0x1d_b920 + index * 0x388;
    let state = read_word(record + 0x37e)? & 255;
    let side = usize::from(read_word(base + 0x48_9618)? == 200);
    if read_word(base + 0x25_db5b + side)? & 255 != 0
        || read_word(record + 0x16e)? & 0xffff != 0
        || state != 1
        || read_word(base + 0x31_fd34)? == 0
    {
        return None;
    }
    Some(index)
}

// The renderer takes no arguments. The frame-start copy at RVA 0x201d0
// has already latched the request for this pass. Never suppress the first
// visible pass after the action, even when the queue advances without a gap.
extern "C" fn render() {
    let base = BASE.load(Ordering::Acquire);
    let mut latched = [0];
    if read_word(base + 0x1b_ae70).is_some_and(|g| read_copy(g + 0x59, &mut latched))
        && latched[0] != 0
    {
        return;
    }
    DRAWN.store(true, Ordering::Relaxed);
    // SAFETY: the guarded direct call originally targeted this no-argument
    // routine. Its caller reloads ESI and ECX and discards EAX on return.
    unsafe { game_call(base + RENDER, 0, 0, &[]) };
    super::story::rendered();
}

pub(super) fn call(at: usize, target: usize) -> Vec<u8> {
    let mut bytes = vec![0xe8];
    bytes.extend(target.wrapping_sub(at + 5).to_le_bytes());
    bytes
}

static OMIT_FLIP: AtomicBool = AtomicBool::new(false);
static PLAY: AtomicUsize = AtomicUsize::new(0);

fn set_flip_policy(frame: &Frame) {
    OMIT_FLIP.store(*frame == Frame::ResolveGeo, Ordering::Release);
}

// Only the chain's 0x136 call at RVA 0x466f5. A muted call still allocates
// a voice, starving the next scene of sound. Otherwise tail-call stock with
// ECX, EDX and all three caller-cleaned stack words untouched. The caller
// overwrites EAX at 0x466fa and doesn't use the flags or the return value.
#[unsafe(naked)]
unsafe extern "C" fn flip() {
    core::arch::naked_asm!(
        "cmp byte ptr [{omit}], 0",
        "jne 2f",
        "jmp dword ptr [{play}]",
        "2:",
        "ret",
        omit = sym OMIT_FLIP,
        play = sym PLAY,
    )
}

fn switch_flip(base: usize, on: bool) -> bool {
    const FLIP: usize = 0x4_66f5;
    PLAY.store(base + geo::SOUND, Ordering::Release);
    let stock = call(base + FLIP, base + geo::SOUND);
    let hook = call(base + FLIP, (flip as *const ()).addr());
    let (from, to) = if on { (stock, hook) } else { (hook, stock) };
    match switch_bytes(&mut Code(base), &[(FLIP, from, to)]) {
        Ok(()) => true,
        Err(Switch::Broken(_)) => std::process::abort(),
        Err(error) => {
            super::note(format_args!("geo skip sound guard refused: {error:?}"));
            false
        }
    }
}

/// The shared presentation group: each site's stock bytes, then the patched ones.
fn plan(base: usize) -> [(usize, Vec<u8>, Vec<u8>); 2] {
    // Keep the transient vertex arena reset on passes without presentation.
    [
        (0x10_8bb9, vec![0x75, 0x22], vec![0x90, 0x90]),
        (
            CALL,
            call(base + CALL, base + RENDER),
            call(base + CALL, (render as *const ()).addr()),
        ),
    ]
}

fn install(base: usize) -> bool {
    if !std::env::current_exe()
        .and_then(std::fs::read)
        .is_ok_and(|bytes| sha256::sha256(&bytes) == super::lab::EXE_HASH)
    {
        super::note(format_args!(
            "battle presentation refused: unexpected executable"
        ));
        return false;
    }
    match switch_bytes(&mut Code(base), &plan(base)) {
        Ok(()) => true,
        Err(Switch::Broken(_)) => std::process::abort(),
        Err(error) => {
            super::note(format_args!("battle presentation refused: {error:?}"));
            false
        }
    }
}

/// Put the presentation group back to stock once nothing uses it.
fn uninstall(base: usize) -> bool {
    let back = plan(base).map(|(rva, stock, patched)| (rva, patched, stock));
    match switch_bytes(&mut Code(base), &back) {
        Ok(()) => true,
        Err(Switch::Broken(_)) => std::process::abort(),
        Err(error) => {
            super::note(format_args!("battle presentation left in place: {error:?}"));
            false
        }
    }
}

impl Battle {
    /// Resolve independent skip options alongside the admitted speed mods.
    pub(super) fn tick(
        &mut self,
        base: usize,
        applied: impl Fn(&str) -> bool,
        enemy: bool,
        geo: bool,
    ) -> bool {
        let enabled = applied("skip-skill/skip-skill");
        let story = applied("skip-cutscene/skip-cutscene");
        let chain = self.sequence.advance(super::geo::geo_words(base), || {
            read_word(base + geo::CHAIN_STATE)
        });
        let geo = geo && self.tile != TileHook::Refused;
        if self.refused || (!enabled && !enemy && !geo && !story && !self.installed) {
            return false;
        }
        if !self.installed {
            self.installed = install(base);
            if !self.installed {
                self.refused = true;
                return false;
            }
        }
        // Only after the shared group's executable check. This site is not
        // required or installed for Skip This Skill or Enemy Turn Speed.
        let (geo, unused) = self
            .tile
            .sync(enabled, enemy, geo, |on| switch_flip(base, on));
        let input = read_word(base + 0x31_fd0c)
            .zip(read_word(base + 0x30_1c50))
            .map(|(buttons, keys)| (buttons & 0xffff, keys & 0x0200_0000 != 0));
        if let Some((buttons, enter)) = input
            && (buttons != 0 || enter)
        {
            // Stock keyboard and joystick press counters (RVA 0x3ab80,
            // 0x3acb0 and 0x3ae90) are updated by the same input poll.
            let mut pad = [0; 128];
            self.pad = !enter
                && read_word(base + 0x1d_7c40)
                    .is_some_and(|settings| settings != 0 && read_copy(settings + 0x4ac, &mut pad))
                && pad != [0; 128];
        }
        // A story owns its scripted battle/Geo actions. Its own late hook
        // makes the hide decision after both script buckets and the TALK VM.
        let narrative = super::story::sync(base, story, self.pad);
        // A Geo sequence of a battle scene (state 11, as `action` reads it),
        // never while a scene script holds the player's input (the scripted
        // Geo tutorial) and never when the lock cannot be read.
        let sequence = skippable(
            geo && !narrative,
            chain,
            read_word(base + geo::SCRIPT_LOCK),
            read_word(base + 0x27_729c),
        );
        let skill = if enabled && !narrative {
            action(base)
        } else {
            None
        };
        let frame = self.playback(
            narrative,
            skill,
            sequence,
            input.map(|(buttons, enter)| buttons & 0x4000 != 0 || enter),
            DRAWN.swap(false, Ordering::Relaxed),
        );
        if enemy && FACTOR.load(Ordering::Relaxed) == 0 {
            FACTOR.store(load().factor(), Ordering::Relaxed);
        }
        let enemy_phase = enemy
            && !narrative
            && read_word(base + 0x27_729c) == Some(11)
            && read_word(base + 0x48_9618) == Some(200);
        let step = enemy_phase
            .then(|| read_word(base + geo::ENEMY_STEP))
            .flatten()
            .and_then(|step| u32::try_from(step).ok());
        let (geo, chained) = super::geo::enemy_pacing();
        let factor = remaining_factor(
            step,
            speed().factor(),
            super::walk::active_factor(),
            geo,
            chained,
        );
        let hide = self
            .turn
            .hide(enemy_phase, factor, &frame, std::time::Instant::now());
        self.set_hidden(base, hide);
        set_flip_policy(&frame);
        self.set_muted(base, frame.resolving());
        match frame {
            Frame::Prompt => prompt(base, self.pad, sequence, |target, x, y, stack| {
                // SAFETY: the admitted update draws the same native box and
                // persistent string layout as menu::draw on the game thread.
                unsafe { game_call(target, x, y, stack) };
            }),
            Frame::Fade(level) => {
                // SAFETY: ScreenFade (RVA 0xb6a17) passes level in ECX
                // and the duration in EDX. Apply this frame's opacity now.
                unsafe { game_call(base + 0xc_f610, usize::from(level), 0, &[]) };
            }
            Frame::Idle | Frame::Resolve | Frame::ResolveGeo => {}
        }
        // The last user turned off and nothing is hidden, muted or fading:
        // the two sites go back to stock until one is turned on again. A
        // group that cannot come out stays in, inert, for the launch.
        if unused
            && !story
            && frame == Frame::Idle
            && self.hidden.is_none()
            && self.volume.is_none()
        {
            if uninstall(base) {
                self.installed = false;
            } else {
                self.refused = true;
            }
        }
        enemy
    }

    fn playback(
        &mut self,
        narrative: bool,
        skill: Option<usize>,
        sequence: bool,
        down: Option<bool>,
        drawn: bool,
    ) -> Frame {
        if narrative {
            // A zero-duration native ScreenFade persists until explicitly
            // cleared (cf673..cf693). Release it once, without driving the
            // battle fade over any subsequent scripted story fade.
            let leaving = self.skip.step(None, down, drawn);
            self.skip = Skip::default();
            return if matches!(leaving, Frame::Fade(_)) {
                Frame::Fade(0)
            } else {
                Frame::Idle
            };
        }
        self.skip
            .step(self.sequence.action(skill, sequence), down, drawn)
    }

    fn set_hidden(&mut self, base: usize, hide: bool) {
        if hide && self.hidden.is_none() {
            let Some(g) = read_word(base + 0x1b_ae70).filter(|&g| g != 0) else {
                return;
            };
            let mut old = [0];
            if read_copy(g + 0x58, &mut old) && old == [0] {
                self.hidden = Some(g + 0x58);
                if !write_copy(g + 0x58, &[1]) {
                    self.set_hidden(base, false);
                }
            }
        } else if !hide
            && let Some(address) = self.hidden
            && write_copy(address, &[0])
        {
            self.hidden = None;
        }
    }

    fn set_muted(&mut self, base: usize, mute: bool) {
        if mute {
            if let Some(current) = read_word(base + VOLUME) {
                self.volume.get_or_insert(current);
                if current != 0 {
                    // Keep the original and retry next pass if the write didn't stick.
                    let _muted = write_copy(base + VOLUME, &[0; 4]);
                }
            }
        } else if let Some(volume) = self.volume
            && write_copy(base + VOLUME, &volume.to_le_bytes())
        {
            self.volume = None;
        }
    }
}

const PROMPT_HEIGHT: usize = 23;

/// A skill keeps its original place on the 480x272 grid. The Geo box
/// stays put even when the returning cursor opens a help strip and lifts
/// the Bonus Gauge to y 220. Leave one clear row above that raised bar.
fn prompt(
    base: usize,
    pad: bool,
    sequence: bool,
    mut draw: impl FnMut(usize, usize, usize, &[usize]),
) {
    let top = if sequence {
        220 - PROMPT_HEIGHT - 1
    } else {
        241
    };
    // The native confirm token from message 528 (Base Panel) or a keycap.
    let label: &[u8] = if pad {
        b"\x81\x9b\x81\x40\x82\x72\x82\x8b\x82\x89\x82\x90\0"
    } else {
        b"\x81\x6d\x82\x6a\x81\x6e\x81\x40\x82\x72\x82\x8b\x82\x89\x82\x90\0"
    };
    let row = [
        68,
        TEXT_LAYER,
        base + TEXT_COLOUR,
        label.as_ptr().addr(),
        c"".as_ptr().addr(),
        0.85_f32.to_bits() as usize,
    ];
    draw(
        base + BOX,
        403,
        top,
        &[BOX_LAYER, 68, PROMPT_HEIGHT, usize::MAX],
    );
    draw(base + ROW, 403, top + 5, &row);
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::arch::naked_asm;

    #[test]
    fn story_handoff_clears_a_live_skill_or_geo_fade_before_the_prompt() {
        use crate::story::{Frame as Story, Skip as StorySkip};
        use std::time::{Duration, Instant};
        let mut image = vec![0u8; VOLUME + 4];
        let base = image.as_mut_ptr().addr();
        let mut graphics = [0u8; 0x61];
        assert!(write_copy(
            base + 0x1b_ae70,
            &graphics.as_mut_ptr().addr().to_le_bytes()
        ));
        for geo in [false, true] {
            let mut battle = Battle::default();
            if geo {
                assert!(battle.sequence.advance(Some((150, 0)), || Some(1)));
            }
            let mut pass = |down| battle.playback(false, Some(7), geo, Some(down), true);
            assert_eq!(pass(false), Frame::Prompt);
            for level in 1..=8 {
                assert_eq!(
                    pass(true),
                    Frame::Fade(if level == 8 { 127 } else { level * 16 })
                );
            }
            let resolving = pass(true);
            assert_eq!(
                resolving,
                if geo {
                    Frame::ResolveGeo
                } else {
                    Frame::Resolve
                }
            );
            assert!(write_copy(base + VOLUME, &73usize.to_le_bytes()));
            battle.set_muted(base, resolving.resolving());
            battle.set_hidden(base, true);
            assert_eq!((graphics[0x58], read_word(base + VOLUME)), (1, Some(0)));
            let handoff = battle.playback(true, None, false, Some(true), true);
            assert_eq!(handoff, Frame::Fade(0), "native opacity left at 127");
            let hide = battle.turn.hide(false, 4, &handoff, Instant::now());
            battle.set_hidden(base, hide);
            battle.set_muted(base, handoff.resolving());
            assert_eq!((graphics[0x58], read_word(base + VOLUME)), (0, Some(73)));
            assert_eq!(
                battle.playback(true, Some(7), geo, Some(true), true),
                Frame::Idle
            );
            let mut story = StorySkip::default();
            let mut update =
                |down, drawn| story.step(true, Some(down), drawn, [0; 4], Duration::ZERO);
            assert_eq!(update(true, Story::Idle), Story::Prompt);
            assert_eq!(update(true, Story::Prompt), Story::Prompt);
            assert_eq!(update(false, Story::Prompt), Story::Prompt);
            assert_eq!(update(true, Story::Prompt), Story::Fade(1));
            assert_eq!(
                battle.playback(false, Some(7), geo, Some(true), true),
                Frame::Prompt
            );
        }
    }

    #[test]
    fn a_story_the_player_watches_is_never_paced_or_skipped_as_battle() {
        use super::super::story::{TALK, watch};
        let _serial = super::super::walk::WAIT_TEST.lock().unwrap();
        let mut image = vec![0u8; VOLUME + 4];
        let base = image.as_mut_ptr().addr();
        let mut graphics = [0u8; 0x61];
        let write = |at: usize, v: usize| assert!(write_copy(base + at, &v.to_le_bytes()));
        for (at, value) in [
            (0x1b_ae70, graphics.as_mut_ptr().addr()),
            (0x27_729c, 11),
            (0x48_9618, 200), // the enemy's turn
            (geo::ENEMY_STEP, 1),
            (TALK + 0x38, 1),
            (TALK + 0x3c, base + 0x1000),
            (TALK + 0x40, 104),
            (TALK + 0x4c, 104),
            (TALK + 0x5c, base + 0x1020),
            (TALK + 0x60, base + 0x1024),
            (0x1004, 104),
        ] {
            write(at, value);
        }
        let old = FACTOR.swap(4, Ordering::Relaxed);
        // Whether some pass of twelve, a tick apart, is kept off the screen.
        let paced = |mods: &[&str], enemy: bool, talking: usize| {
            write(TALK + 0x50, talking);
            let mut battle = Battle {
                installed: true,
                ..Battle::default()
            };
            let story = mods.contains(&"skip-cutscene/skip-cutscene");
            watch(story);
            let hid = (0..12).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(6));
                battle.tick(base, |name| mods.contains(&name), enemy, false);
                battle.hidden.is_some()
            });
            battle.set_hidden(base, false);
            watch(false);
            hid
        };
        let story = "skip-cutscene/skip-cutscene";
        let skill = "skip-skill/skip-skill";
        // The story option alone, or with any other, leaves a story alone
        // before a press, and the enemy's turn is fast again after it.
        for mods in [&[story][..], &[story, skill]] {
            for enemy in [false, true] {
                assert!(!paced(mods, enemy, 1), "{mods:?} {enemy}");
                assert_eq!(paced(mods, enemy, 0), enemy, "{mods:?}");
            }
        }
        // With the story option off the enemy speed keeps its own rule.
        for talking in [0, 1] {
            assert!(paced(&[], true, talking) && paced(&[skill], true, talking));
        }
        FACTOR.store(old, Ordering::Relaxed);
    }

    #[test]
    fn the_geo_box_clears_the_raised_gauge_by_one_grid_row() {
        // In the 952×536 lab pictures y 213 and 241 map to rows 418 and
        // 474. The help strip lifts the bar to pixel 432 on both the
        // 1405 opener and the 3304 cursor return, not the usual 480.
        let pixel = |y: usize| 2 * y - 8;
        let base = 0x40_0000;
        for pad in [false, true] {
            for (geo, expected) in [(true, 196), (false, 241)] {
                let mut calls = Vec::new();
                prompt(base, pad, geo, |target, x, y, stack| {
                    calls.push((target, x, y, stack.to_vec()));
                });
                assert_eq!(calls.len(), 2);
                let (target, x, top, ref args) = calls[0];
                assert_eq!((target, x), (base + BOX, 403));
                assert_eq!(args.as_slice(), &[BOX_LAYER, 68, 23, usize::MAX]);
                if geo {
                    assert_eq!(pixel(top + args[2]) + 2, 432);
                }
                assert_eq!(top, expected);
                let (target, x, y, ref row) = calls[1];
                assert_eq!((target, x, y), (base + ROW, 403, expected + 5));
                assert_eq!(&row[..3], &[68, TEXT_LAYER, base + TEXT_COLOUR]);
            }
        }
    }

    #[unsafe(naked)]
    unsafe extern "C" fn stock() {
        naked_asm!(
            "mov eax, 2",
            "cmp ecx, 0x136",
            "jne 2f",
            "cmp edx, 0x28",
            "jne 2f",
            "cmp dword ptr [esp + 4], 0x6d60",
            "jne 2f",
            "cmp dword ptr [esp + 8], 0x1234",
            "jne 2f",
            "cmp dword ptr [esp + 12], 1",
            "jne 2f",
            "mov eax, 1",
            "2:",
            "ret",
        );
    }

    #[unsafe(naked)]
    unsafe extern "C" fn probe() -> usize {
        naked_asm!(
            "xor eax, eax", "mov edx, 0x28",
            "push 1", "push 0x1234", "push 0x6d60", "mov ecx, 0x136",
            "call {flip}", "add esp, 12", "ret",
            flip = sym flip,
        );
    }

    #[test]
    fn the_flip_stub_preserves_the_native_call_except_during_hidden_geo() {
        use Frame::{Fade, Idle, Prompt, Resolve, ResolveGeo};
        assert_eq!(call(0x4_66f5, geo::SOUND), [0xe8, 0x96, 0x79, 9, 0]);
        PLAY.store((stock as *const ()).addr(), Ordering::Release);
        let observed = [
            Idle,
            Prompt,
            Fade(127),
            Resolve,
            ResolveGeo,
            Fade(112),
            Idle,
        ]
        .map(|frame| {
            set_flip_policy(&frame);
            // SAFETY: probe supplies stock's two registers and three stack
            // words and removes those words after either return path.
            unsafe { probe() }
        });
        PLAY.store(0, Ordering::Release);
        assert_eq!(observed, [1, 1, 1, 1, 0, 1, 1]);
    }
}
