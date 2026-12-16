//! Native Settings Page 1 rows for the enabled speed options.

use super::geo::{Code, Game};
use super::menu::game_call;
use super::{BASE, read_copy, read_word, runtime};
use crate::geo::{self, Hook, Switch};
use crate::modmenu::Memory;
use crate::settings::{self, Enter, Row, Rows};
use std::arch::naked_asm;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

const ROW: usize = 0xd_d2c0;
const TEXT_LAYER: usize = 0xc7a7;
const TEXT_COLOUR: usize = 0x1a_d538;
const GREYED_COLOUR: usize = 0x1a_e3e8;
const WIDTH: usize = 0x26_4740;
const PHASE: usize = 0x27_729c;
const LEFT_INPUT: usize = 0x37_8d9f;
const RIGHT_INPUT: usize = 0x37_8d9d;
const CONFIRM_INPUT: usize = 0x37_8da6;
const LEFT_CLICK: usize = 0x37_8de8;
const KEYS_DOWN: usize = 0x30_1c50;
const ENTER_KEY: usize = 0x0200_0000;
const RIGHT: usize = 0x1c0;
const HELP_POINTERS: usize = 0x4b_e60c;
const NO_HELP: &[u8] = &[0];
const WALK_LABEL: &[u8] = &[
    0x82, 0x76, 0x82, 0x81, 0x82, 0x8c, 0x82, 0x8b, 0x81, 0x40, 0x82, 0x72, 0x82, 0x90, 0x82, 0x85,
    0x82, 0x85, 0x82, 0x84, 0x0,
];
const WALK_HELP: &[u8] = &[
    0x82, 0x72, 0x82, 0x90, 0x82, 0x85, 0x82, 0x85, 0x82, 0x84, 0x81, 0x40, 0x82, 0x8f, 0x82, 0x86,
    0x81, 0x40, 0x82, 0x95, 0x82, 0x8e, 0x82, 0x89, 0x82, 0x94, 0x81, 0x40, 0x82, 0x8d, 0x82, 0x8f,
    0x82, 0x96, 0x82, 0x85, 0x82, 0x8d, 0x82, 0x85, 0x82, 0x8e, 0x82, 0x94, 0x81, 0x40, 0x82, 0x89,
    0x82, 0x8e, 0x81, 0x40, 0x82, 0x82, 0x82, 0x81, 0x82, 0x94, 0x82, 0x94, 0x82, 0x8c, 0x82, 0x85,
    0x0,
];

static ROWS: AtomicU8 = AtomicU8::new(0);
static ENTER: Mutex<Enter> = Mutex::new(Enter::new());
static INERT: AtomicBool = AtomicBool::new(false);
static NEXT_INDEX: AtomicUsize = AtomicUsize::new(settings::STOCK_NEXT);
static NEXT_CASE: AtomicUsize = AtomicUsize::new(0);
static VALUE_CASE: AtomicUsize = AtomicUsize::new(0);

/// The feature modules decide which options are admitted. Change the
/// layout only after the game update has returned, before publishing its rows.
pub(super) fn tick(base: usize, after: Rows) -> bool {
    if let Ok(mut enter) = ENTER.lock() {
        enter.finish_frame(enter_down(base));
    }
    let before = rows();
    if before == after {
        return true;
    }
    NEXT_CASE.store(base + settings::NEXT_CASE, Ordering::Relaxed);
    VALUE_CASE.store(base + settings::VALUE_CASE, Ordering::Relaxed);
    let hooks = |hook| match hook {
        Hook::Draw => (draw as *const ()).addr(),
        Hook::Help => (help as *const ()).addr(),
        Hook::Change => (change as *const ()).addr(),
        Hook::SettingsDispatch => (dispatch as *const ()).addr(),
        _ => unreachable!("only Settings hooks belong to Settings"),
    };
    match settings::switch(&mut LayoutMemory(base), base, &hooks, before, after) {
        Ok(()) => {}
        Err(Switch::Broken(_)) => std::process::abort(),
        Err(error) => {
            log(format_args!("speed settings refused: {error:?}"));
            return false;
        }
    }
    ROWS.store(after.bits(), Ordering::Relaxed);
    NEXT_INDEX.store(after.next(), Ordering::Relaxed);
    log(format_args!("speed settings rows: {after:?}"));
    true
}

struct LayoutMemory(usize);

impl Memory for LayoutMemory {
    fn read(&mut self, address: usize, bytes: &mut [u8]) -> bool {
        read_copy(self.0 + address, bytes)
    }

    fn write(&mut self, address: usize, bytes: &[u8]) -> bool {
        if matches!(address, settings::KEPT_CURSOR | settings::CURSOR) {
            Game(self.0).write(address, bytes)
        } else {
            Code(self.0).write(address, bytes)
        }
    }
}

fn rows() -> Rows {
    Rows::from_bits(ROWS.load(Ordering::Relaxed))
}

pub(super) fn hold_stock() {
    INERT.store(true, Ordering::Relaxed);
}

fn cursor(base: usize) -> Option<usize> {
    (read_word(base + settings::PAGE_RVA) == Some(settings::PAGE))
        .then(|| read_word(base + settings::CURSOR))
        .flatten()
}

fn enter_down(base: usize) -> Option<bool> {
    read_word(base + KEYS_DOWN).map(|keys| keys & ENTER_KEY != 0)
}

fn input(base: usize, rva: usize) -> u8 {
    let mut value = [0];
    read_copy(base + rva, &mut value);
    value[0]
}

fn style(row: Row) -> (&'static [u8], &'static [u8], &'static [u8]) {
    match row {
        Row::Geo => (geo::LABEL, geo::HELP, super::geo::speed().label()),
        Row::Walk => (WALK_LABEL, WALK_HELP, super::walk::speed().label()),
        // Speed up the entire enemy turn, including counterattacks.
        Row::Enemy => (b"\x82\x64\x82\x8e\x82\x85\x82\x8d\x82\x99\x81\x40\x82\x73\x82\x95\x82\x92\x82\x8e\x81\x40\x82\x72\x82\x90\x82\x85\x82\x85\x82\x84\0", b"\x82\x72\x82\x90\x82\x85\x82\x85\x82\x84\x81\x40\x82\x95\x82\x90\x81\x40\x82\x94\x82\x88\x82\x85\x81\x40\x82\x85\x82\x8e\x82\x94\x82\x89\x82\x92\x82\x85\x81\x40\x82\x85\x82\x8e\x82\x85\x82\x8d\x82\x99\x81\x40\x82\x94\x82\x95\x82\x92\x82\x8e\x81\x43\x81\x40\x82\x89\x82\x8e\x82\x83\x82\x8c\x82\x95\x82\x84\x82\x89\x82\x8e\x82\x87\x81\x40\x82\x83\x82\x8f\x82\x95\x82\x8e\x82\x94\x82\x85\x82\x92\x82\x81\x82\x94\x82\x94\x82\x81\x82\x83\x82\x8b\x82\x93\x81\x44\0", super::battle::speed().label()),
    }
}

/// At RVA 0x80bf0, ECX is the cursor. Below index 10 the stock jump table
/// remains in use, with the flags from the original comparison. The
/// native cases read the original game stack, with the return word removed.
#[unsafe(naked)]
unsafe extern "C" fn dispatch() {
    naked_asm!(
        "cmp ecx, 10",
        "jb 2f",
        "lea esp, [esp + 4]",
        "cmp ecx, dword ptr [{next}]",
        "je 3f",
        "jmp dword ptr [{value_case}]",
        "2:",
        "ret",
        "3:",
        "jmp dword ptr [{next_case}]",
        next = sym NEXT_INDEX,
        value_case = sym VALUE_CASE,
        next_case = sym NEXT_CASE,
    );
}

extern "fastcall" fn draw(x: usize) {
    let base = BASE.load(Ordering::Acquire);
    // SAFETY: this is the admitted stock draw with the original register argument.
    let stock: extern "fastcall" fn(usize) = unsafe { std::mem::transmute(base + settings::DRAW) };
    stock(x);
    if read_word(base + settings::PAGE_RVA) != Some(settings::PAGE) {
        return;
    }
    let Some(width) = read_word(base + WIDTH).filter(|width| (1..=RIGHT).contains(width)) else {
        return;
    };
    let x = if x.cast_signed() < 0 {
        RIGHT - width
    } else {
        x
    };
    let colour = if settings::can_change(read_word(base + PHASE)) {
        TEXT_COLOUR
    } else {
        GREYED_COLOUR
    };
    for (index, row) in rows().entries().enumerate() {
        let (label, _, speed) = style(row);
        let y = settings::row_y(settings::STOCK_NEXT + index);
        // SAFETY: the admitted draw helper, called on the game thread with
        // the stock row's argument layout and static full-width strings.
        unsafe {
            game_call(
                base + ROW,
                x,
                y,
                &[
                    width,
                    TEXT_LAYER,
                    base + colour,
                    label.as_ptr().addr(),
                    speed.as_ptr().addr(),
                    1.0_f32.to_bits() as usize,
                ],
            )
        };
    }
}

extern "fastcall" fn help(text: usize, edx: usize) {
    let base = BASE.load(Ordering::Acquire);
    let rows = rows();
    let text = match cursor(base) {
        Some(index) if index >= settings::STOCK_NEXT => {
            if let Some(row) = rows.at(index) {
                style(row).1.as_ptr().addr()
            } else {
                read_word(base + HELP_POINTERS + settings::STOCK_NEXT * 4)
                    .filter(|&word| word != 0)
                    .unwrap_or_else(|| NO_HELP.as_ptr().addr())
            }
        }
        _ => text,
    };
    // SAFETY: forwards the text and the original register argument to the
    // admitted stock help renderer.
    let stock: extern "fastcall" fn(usize, usize) =
        unsafe { std::mem::transmute(base + settings::HELP_LINE) };
    stock(text, edx);
}

extern "fastcall" fn change(sound: usize, volume: usize) {
    let base = BASE.load(Ordering::Acquire);
    if let Some(row) = cursor(base).and_then(|index| rows().at(index)) {
        if INERT.load(Ordering::Relaxed) || !settings::can_change(read_word(base + PHASE)) {
            return;
        }
        let left = input(base, LEFT_INPUT);
        let direct = left == 2
            || input(base, RIGHT_INPUT) == 2
            || input(base, CONFIRM_INPUT) == 2
            || input(base, LEFT_CLICK) != 0;
        if !ENTER.lock().is_ok_and(|mut enter| enter.accept(direct)) {
            return;
        }
        match row {
            Row::Geo => super::geo::step_setting(left),
            Row::Walk => super::walk::step_setting(left),
            Row::Enemy => super::battle::step_setting(left),
        }
    }
    // SAFETY: same registers and the two used stack words as the stock call,
    // on the game thread.
    unsafe { game_call(base + settings::SOUND, sound, volume, &[0, 0, 0]) };
}

fn log(message: std::fmt::Arguments<'_>) {
    if let Some(runtime) = runtime() {
        runtime.log(message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[unsafe(naked)]
    unsafe extern "C" fn next() {
        naked_asm!("mov eax, 2", "ret");
    }

    #[unsafe(naked)]
    unsafe extern "C" fn value() {
        naked_asm!("mov eax, 3", "ret");
    }

    #[unsafe(naked)]
    unsafe extern "C" fn probe(_cursor: usize) -> usize {
        naked_asm!(
            "mov ecx, [esp + 4]",
            "call {dispatch}",
            "setb al",
            "movzx eax, al",
            "ret",
            dispatch = sym dispatch,
        );
    }

    #[test]
    fn the_settings_dispatch_stub_keeps_stock_flags_and_reaches_each_native_case() {
        NEXT_INDEX.store(13, Ordering::Relaxed);
        NEXT_CASE.store((next as *const ()).addr(), Ordering::Relaxed);
        VALUE_CASE.store((value as *const ()).addr(), Ordering::Relaxed);
        // SAFETY: the probe passes ECX to the stub, and both installed
        // case targets return through the original probe caller's stack.
        let observed = unsafe { [probe(9), probe(10), probe(11), probe(12), probe(13)] };
        NEXT_INDEX.store(settings::STOCK_NEXT, Ordering::Relaxed);
        NEXT_CASE.store(0, Ordering::Relaxed);
        VALUE_CASE.store(0, Ordering::Relaxed);
        assert_eq!(observed, [1, 3, 3, 3, 2]);
    }
}
