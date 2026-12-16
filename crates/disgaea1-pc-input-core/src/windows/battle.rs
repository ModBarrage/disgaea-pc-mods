//! Battle presentation on the game thread, after the stock input/update call.

use super::geo::Code;
use super::menu::{BOX, BOX_LAYER, ROW, TEXT_COLOUR, TEXT_LAYER, game_call};
use super::{BASE, read_copy, read_word, write_copy};
use crate::battle::{Frame, Skip, Turn, remaining_factor};
use crate::geo::{self, Speed, Switch, switch_bytes};
use std::io::Read as _;
use std::sync::atomic::{AtomicU32, Ordering};

const FILE: &str = "enemy-speed.txt";
const HEADER: &str = "disgaea1-enemy-speed 1";
static FACTOR: AtomicU32 = AtomicU32::new(0);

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
    // SAFETY: the guarded direct call originally targeted this no-argument
    // routine. Its caller reloads ESI and ECX and discards EAX on return.
    unsafe { game_call(base + RENDER, 0, 0, &[]) };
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
    let call = |target: usize| {
        let mut bytes = vec![0xe8];
        bytes.extend(target.wrapping_sub(base + CALL + 5).to_le_bytes());
        bytes
    };
    // Keep the transient vertex arena reset on passes without presentation.
    let plan = [
        (0x10_8bb9, vec![0x75, 0x22], vec![0x90, 0x90]),
        (
            CALL,
            call(base + RENDER),
            call((render as *const ()).addr()),
        ),
    ];
    match switch_bytes(&mut Code(base), &plan) {
        Ok(()) => true,
        Err(Switch::Broken(_)) => std::process::abort(),
        Err(error) => {
            super::note(format_args!("battle presentation refused: {error:?}"));
            false
        }
    }
}

impl Battle {
    pub(super) fn tick(&mut self, base: usize, enabled: bool, enemy: bool) -> bool {
        if self.refused || (!enabled && !enemy && !self.installed) {
            return false;
        }
        if !self.installed {
            self.installed = install(base);
            if !self.installed {
                self.refused = true;
                return false;
            }
        }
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
        let current = if enabled { action(base) } else { None };
        let frame = self.skip.step(
            current,
            input.map(|(buttons, enter)| buttons & 0x4000 != 0 || enter),
        );
        if enemy && FACTOR.load(Ordering::Relaxed) == 0 {
            FACTOR.store(load().factor(), Ordering::Relaxed);
        }
        let enemy_phase = enemy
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
        self.set_muted(base, frame == Frame::Resolve);
        match frame {
            Frame::Prompt => prompt(base, self.pad),
            Frame::Fade(level) => {
                // SAFETY: ScreenFade (RVA 0xb6a17) passes level in ECX
                // and the duration in EDX. Apply this frame's opacity now.
                unsafe { game_call(base + 0xc_f610, usize::from(level), 0, &[]) };
            }
            Frame::Idle | Frame::Resolve => {}
        }
        enemy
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

fn prompt(base: usize, pad: bool) {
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
    // SAFETY: same admitted update and persistent string layout as menu::draw.
    unsafe {
        game_call(base + BOX, 403, 241, &[BOX_LAYER, 68, 23, usize::MAX]);
        game_call(base + ROW, 403, 246, &row);
    }
}
