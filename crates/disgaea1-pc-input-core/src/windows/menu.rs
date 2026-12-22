//! The mod list, drawn each frame with the game's own menu calls.
//!
//! The game's Settings screen changes a value in place because its update
//! (RVA 0x80630) redraws every row from memory each frame through three
//! calls: a box (RVA 0xf6a40), a label with a right-aligned value (RVA
//! 0xdd2c0) and a cursor sprite (RVA 0x10e9e0). This module draws a list the
//! same way. The main loop (RVA 0x3ccc0) calls the per-frame update (RVA
//! 0x8c480) once a frame, at RVA 0x3ccd7; a menu launch detours that one call
//! and runs the list after the stock update returns, from the frame a script
//! sets the open flag until the list closes, clears it and sets the done flag
//! the script waits for. Every frame also puts each option's flag back to
//! its applied state, and a flipped row saves the options to
//! `mods\loader-options.txt` beside the game, as a value changed on the
//! Settings screen takes effect with no further step. The list takes the
//! pointer, Enter, Esc and Backspace through the game's own input helpers,
//! called as its dialogue menus call them ([`GameHelpers`]). What each frame
//! reads, writes and decides is in [`modmenu`]; the addresses and call
//! layouts were read from the game's code and checked in a debugger on the
//! stock game.

use super::{BASE, Redirect, read_copy, read_word, redirect_call, runtime, write_copy};
use crate::geo;
use crate::modmenu::{
    self, Area, FIRST_ROW, Frame, Helpers, LEFT, List, Memory, Menu, Places, ROW_HEIGHT, Session,
    Sound, TOP, WIDTH,
};
use crate::settings::Rows;
use crate::walk;
use std::arch::asm;
use std::io::Read as _;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const FLAG: &str = "--disgaea1-mods-menu";
/// The main loop's call to the per-frame update, and that update.
const CALL: usize = 0x3_ccd7;
const UPDATE: usize = 0x8_c480;
/// `box(ecx x, edx y; layer, width, height, -1)`.
pub(super) const BOX: usize = 0xf_6a40;
/// `row(ecx x, edx y; width, layer, colour, label, value, f32 scale)`.
pub(super) const ROW: usize = 0xd_d2c0;
/// `cursor(ecx sprite, edx tint; f32 x, f32 y, layer, 16, 16, source rectangle)`.
const CURSOR: usize = 0x10_e9e0;
/// `sound(ecx id, edx volume; 0, unread, 0)`, the volume from the word the
/// game's menus pass. The Settings screen's calls are at RVA 0x808e0 (cursor
/// move), 0x8114b (value change) and 0x81417 (leaving); the ids are in
/// [`Sound::id`].
const SOUND: usize = 0xd_e090;
const SOUND_VOLUME: usize = 0x27_7274;
pub(super) const BOX_LAYER: usize = 0xbef8;
pub(super) const TEXT_LAYER: usize = 0xc7a7;
const CURSOR_LAYER: usize = 0xc7a9;
/// The normal text colour and the cursor's white tint.
pub(super) const TEXT_COLOUR: usize = 0x1a_d538;
const CURSOR_TINT: usize = 0x1a_d534;
/// The two cursor sprites and their source rectangles; the settings byte at
/// +0x22 picks the second, as the Settings screen does (RVA 0x7e38e).
const CURSORS: [(usize, [usize; 4]); 2] = [
    (0x34_bfd0, [0x3c, 0x60, 0x10, 0x10]),
    (0x34_d048, [0x5a, 0x5a, 0x2a, 0x28]),
];
/// A pointer to the settings record, and a pointer to the string table whose
/// slots +0x314 and +0x318 are the game's own "ON" and "OFF".
const SETTINGS: usize = 0x1d_7c40;
const STRINGS: usize = 0x2e_6f58;
const ON: usize = 0x314;
const OFF: usize = 0x318;
/// A game string is read this far for its NUL before it is handed back.
const STRING_LIMIT: usize = 32;
/// The scenario flag bitmap, the 16 input bytes and the menu gate byte the
/// Settings screen tests (`cmp byte ptr [0x88990f], 2` at RVA 0x806d2).
const PLACES: Places = Places {
    flags: 0x21_9330,
    input: 0x37_8d98,
    gate: 0x48_990f,
};
/// The game's input helpers the list calls as its menus do ([`Helpers`]),
/// each `(ecx, edx; stack words)` with the caller removing the words, each
/// returning its answer in AL: hover `sub_10f3d0(x0, y0; x1, y1, flag)` and
/// click `sub_10fe30(x0, y0; x1, y1, flag)` (the Settings screen's calls at
/// RVA 0x8075d and 0x8097f, the dialogue menu's at RVA 0xbfc46 through
/// `sub_10fb90` and 0xbfced), Enter `sub_10f790()` (RVA 0x8098b) and back
/// `sub_10f950(cl flag)` (RVA 0x813c8, 0xbfd98).
const HOVER: usize = 0x10_f3d0;
const CLICK: usize = 0x10_fe30;
const ENTER: usize = 0x10_f790;
const BACK: usize = 0x10_f950;
/// The flag the dialogue menus pass, so the pointer counts only while the
/// player's Settings > Mouse is on (the byte at +0x20 of the settings
/// record, read by the helpers at RVA 0x10f3ec, 0x10f5ac, 0x10f9a9). The
/// Settings screen passes 1, taking the pointer whatever that row says.
const MOUSE_SETTING: usize = 0;
/// The pointer the helpers read the focus state through (`[0x5d7c70]`,
/// bytes +0x305438 and +0x30543a), read before any helper is called.
const INPUT_STATE: usize = 0x1d_7c70;
/// The keys down as the input poll left them (written at RVA 0x39871), and
/// Enter's bit in it, the bit `ENTER` tests among the new presses.
const KEYS_DOWN: usize = 0x30_1c50;
const ENTER_KEY: usize = 0x0200_0000;
const BACK_LABEL: &[u8] = &[0x82, 0x61, 0x82, 0x81, 0x82, 0x83, 0x82, 0x8b, 0];
const EMPTY: &[u8] = &[0];

/// Where a flipped row saves the options, beside the packs in the game's `mods`
/// folder: written whole as `<name>.new`, then renamed over the old file.
const MODS: &str = "mods";
const SAVED: &str = "loader-options.txt";
/// Frames whose put-back flags are logged; later ones are not.
const RESTORES_LOGGED: usize = 16;

#[derive(PartialEq, Eq)]
enum SpeedState {
    Ready,
    Restoring,
    Refused,
}

enum State {
    Unread,
    Refused,
    Ready {
        menu: Menu,
        session: Session,
        /// Frames that put flags back so far, up to `RESTORES_LOGGED`.
        restores: usize,
        /// A shared patch group refused this process.
        speed_state: SpeedState,
        battle: super::battle::Battle,
    },
}

static STATE: Mutex<State> = Mutex::new(State::Unread);
/// The stack pointer `game_call` restores after a game call returns.
static SAVED_STACK: AtomicUsize = AtomicUsize::new(0);
/// EAX as the last game call returned it.
static RETURNED: AtomicUsize = AtomicUsize::new(0);

pub(super) fn requested() -> bool {
    std::env::args_os().skip(1).any(|arg| arg == FLAG)
}

/// Point the main loop's update call at `frame` before the game runs. The
/// menu file is read at the first frame, outside the loader lock.
pub(super) fn install(base: usize) -> Result<(), &'static str> {
    match redirect_call(base + CALL, base + UPDATE, (frame as *const ()).addr()) {
        Ok(()) => Ok(()),
        Err(Redirect::Unexpected) => Err("unexpected per-frame update call"),
        Err(Redirect::Protect) => Err("cannot make the per-frame update call writable"),
        Err(Redirect::Write) => Err("could not install the per-frame update call"),
    }
}

extern "C" fn frame() -> usize {
    let base = BASE.load(Ordering::Acquire);
    // SAFETY: install matched this call's stock target, which takes no
    // arguments and loads every register it reads (RVA 0x8c480..0x8c4a5).
    let update: unsafe extern "C" fn() -> usize = unsafe { std::mem::transmute(base + UPDATE) };
    super::story::before_update(base);
    // SAFETY: the same call the main loop made, on the same thread. The loop
    // reloads ECX and EDX right after it (RVA 0x3ccdc and 0x3cce1).
    let returned = unsafe { update() };
    if let Ok(mut state) = STATE.lock() {
        tick(base, &mut state);
    }
    returned
}

/// The game's memory at its load address.
struct Game(usize);

impl Memory for Game {
    fn read(&mut self, address: usize, bytes: &mut [u8]) -> bool {
        read_copy(self.0 + address, bytes)
    }

    fn write(&mut self, address: usize, bytes: &[u8]) -> bool {
        write_copy(self.0 + address, bytes)
    }
}

/// The game's input helpers at its load address.
struct GameHelpers(usize);

impl GameHelpers {
    /// The helpers read the settings record and the input state through
    /// these two pointers without testing them; both are set before the
    /// title, but an unset one answers nothing rather than calling.
    fn ready(&self) -> bool {
        let set = |address| read_word(self.0 + address).is_some_and(|value| value != 0);
        set(SETTINGS) && set(INPUT_STATE)
    }

    /// One helper's AL, or false when the helpers are not ready.
    fn call(&self, target: usize, ecx: usize, edx: usize, stack: &[usize]) -> bool {
        // SAFETY: an admitted build, on the game's main thread, after the
        // stock per-frame update has returned, with both pointers the helper
        // dereferences set. The argument layout is the one the Settings
        // screen's and the dialogue menu's call sites use (`HOVER`'s
        // documentation); each helper only reads the input state but for
        // the click and back helpers' own press records, which the game's
        // menus update the same way.
        self.ready() && unsafe { game_call(self.0 + target, ecx, edx, stack) } & 0xff != 0
    }

    fn area(&self, target: usize, area: Area) -> bool {
        let word = |value: u16| usize::from(value);
        self.call(
            target,
            word(area.left),
            word(area.top),
            &[word(area.right), word(area.bottom), MOUSE_SETTING],
        )
    }
}

impl Helpers for GameHelpers {
    fn hovered(&mut self, area: Area) -> bool {
        self.area(HOVER, area)
    }

    fn clicked(&mut self, area: Area) -> bool {
        self.area(CLICK, area)
    }

    fn entered(&mut self) -> bool {
        self.call(ENTER, 0, 0, &[])
    }

    fn backed(&mut self) -> bool {
        self.call(BACK, MOUSE_SETTING, 0, &[])
    }

    fn enter_down(&mut self) -> Option<bool> {
        read_word(self.0 + KEYS_DOWN).map(|keys| keys & ENTER_KEY != 0)
    }
}

fn tick(base: usize, state: &mut State) {
    if matches!(state, State::Unread) {
        *state = match load() {
            Ok(menu) => {
                log(format_args!(
                    "mod menu ready: {} options",
                    menu.options.len()
                ));
                State::Ready {
                    session: Session::new(&menu),
                    menu,
                    restores: 0,
                    speed_state: SpeedState::Ready,
                    battle: super::battle::Battle::default(),
                }
            }
            Err(error) => {
                log(format_args!("mod menu refused: {error}"));
                State::Refused
            }
        };
    }
    let State::Ready {
        menu,
        session,
        restores,
        speed_state,
        battle,
    } = state
    else {
        return;
    };
    let mut game = Game(base);
    let mut helpers = GameHelpers(base);
    let mut result = session.frame(&mut game, &mut helpers, &PLACES, menu);
    super::geo::finish_frame(base);
    super::walk::finish_frame(base);
    // The independent applied states, after this frame's flip.
    let applied = || {
        menu.options
            .iter()
            .map(|option| option.key.as_str())
            .zip(session.applied().iter().copied())
    };
    let enemy = battle.tick(
        base,
        |key| applied().any(|entry| entry == (key, true)),
        *speed_state == SpeedState::Ready
            && applied().any(|entry| entry == ("enemy-speed/enemy-speed", true)),
        *speed_state == SpeedState::Ready && geo::enabled(applied()) && super::geo::admitted(),
    );
    if *speed_state == SpeedState::Ready {
        let geo = super::geo::tick(base, geo::enabled(applied()));
        let walk = super::walk::tick(base, walk::enabled(applied()));
        if !super::geo::sync_shared(base)
            || !super::settings::tick(base, Rows::new(geo, walk).with_enemy(enemy))
        {
            *speed_state = SpeedState::Restoring;
        }
    }
    if *speed_state == SpeedState::Restoring {
        super::settings::hold_stock();
        super::geo::tick(base, false);
        super::walk::tick(base, false);
        let shared = super::geo::sync_shared(base);
        let settings = super::settings::tick(base, Rows::new(false, false));
        if shared && settings && !super::walk::removing() {
            *speed_state = SpeedState::Refused;
        }
    }
    let drawn = |list: &List| draw(base, menu, list, session.applied());
    if result == Frame::Draw && !session.list().is_some_and(drawn) {
        log(format_args!("mod menu could not draw; closed"));
        result = session.abandon(&mut game, &PLACES, menu);
    }
    for sound in session.sounds() {
        play(base, sound);
    }
    if session.restored() > 0 && *restores < RESTORES_LOGGED {
        *restores += 1;
        log(format_args!(
            "mod menu put back {} option flags",
            session.restored()
        ));
    }
    if session.changed() {
        log(format_args!("mod menu applied: {:?}", session.applied()));
        // A save that fails leaves the applied state in force until the
        // game exits; the next flipped row saves again.
        match save(menu, session.applied()) {
            Ok(()) => log(format_args!("mod menu saved the options")),
            Err(error) => log(format_args!(
                "mod menu could not save the options: {error}; they hold until the game exits"
            )),
        }
    }
    if result == Frame::Unwritten {
        log(format_args!(
            "mod menu could not write the game's flags; retrying"
        ));
    }
}

/// Write the options file whole beside the packs.
fn save(menu: &Menu, applied: &[bool]) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let folder = exe
        .parent()
        .ok_or_else(|| std::io::Error::other("the game has no folder"))?
        .join(MODS);
    let staged = folder.join(format!("{SAVED}.new"));
    std::fs::write(&staged, modmenu::saved(menu, applied))?;
    std::fs::rename(&staged, folder.join(SAVED))
}

/// Play one of the game's menu sounds at the volume its own menus use. An
/// unreadable volume plays nothing.
fn play(base: usize, sound: Sound) {
    let Some(volume) = read_word(base + SOUND_VOLUME) else {
        return;
    };
    // SAFETY: an admitted build, on the game's main thread, after the stock
    // per-frame update has returned. The argument layout is the one the
    // Settings screen's call sites use inside that update; the procedure
    // reads its first and third stack words only (RVA 0xde0d3, 0xde132).
    unsafe { game_call(base + SOUND, sound.id(), volume, &[0, 0, 0]) };
}

fn load() -> Result<Menu, String> {
    let mut args = std::env::args_os().skip(1).skip_while(|arg| arg != FLAG);
    let (Some(_), Some(path)) = (args.next(), args.next()) else {
        return Err("expected the menu file path".into());
    };
    let path = std::path::PathBuf::from(path);
    if !path.is_absolute() {
        return Err("the menu file needs an absolute Windows path".into());
    }
    let mut text = String::new();
    std::fs::File::open(&path)
        .and_then(|file| file.take(modmenu::MAX_FILE + 1).read_to_string(&mut text))
        .map_err(|e| format!("cannot read the menu file: {e}"))?;
    modmenu::parse(&text)
}

fn log(message: std::fmt::Arguments<'_>) {
    if let Some(runtime) = runtime() {
        runtime.log(message);
    }
}

/// The address a string-table slot holds, if a NUL-terminated string of at
/// most `STRING_LIMIT` bytes reads back from it.
fn game_string(table: usize, slot: usize) -> Option<usize> {
    let text = read_word(table.checked_add(slot)?).filter(|&text| text != 0)?;
    let mut byte = [0];
    for offset in 0..STRING_LIMIT {
        if !read_copy(text.checked_add(offset)?, &mut byte) {
            return None;
        }
        if byte[0] == 0 {
            return Some(text);
        }
    }
    None
}

/// One frame of the list: the box, a row per option with the game's own "ON"
/// or "OFF" for its applied state, Back, and the cursor. Nothing is drawn,
/// and false is returned, unless the string table, both strings and the
/// settings record read back.
fn draw(base: usize, menu: &Menu, list: &List, applied: &[bool]) -> bool {
    let strings = read_word(base + STRINGS).filter(|&table| table != 0);
    let text = |slot| strings.and_then(|table| game_string(table, slot));
    let settings = read_word(base + SETTINGS).filter(|&settings| settings != 0);
    let (Some(on), Some(off), Some(settings)) = (text(ON), text(OFF), settings) else {
        return false;
    };
    let mut new_cursor = [0];
    if !settings
        .checked_add(0x22)
        .is_some_and(|address| read_copy(address, &mut new_cursor))
    {
        return false;
    }
    let (Ok(rows), Ok(cursor)) = (u16::try_from(list.rows()), u16::try_from(list.cursor)) else {
        return false;
    };
    let pointer = |bytes: &[u8]| bytes.as_ptr().addr();
    let float = |value: u16| f32::from(value).to_bits() as usize;
    let options = menu.options.iter().zip(applied);
    let options =
        options.map(|(option, &applied)| (pointer(&option.label), if applied { on } else { off }));
    let back = [(pointer(BACK_LABEL), pointer(EMPTY))];
    let x = usize::from(LEFT);
    let mut y = usize::from(FIRST_ROW);
    // SAFETY: an admitted build, on the game's main thread, after the stock
    // per-frame update has returned. Every argument layout is the one the
    // Settings screen's call sites use inside that update, as a debugger on
    // the stock game showed. The
    // strings outlive the frame: the labels live in STATE until exit, the
    // rest are statics or the game's own.
    unsafe {
        let height = usize::from(rows * ROW_HEIGHT + 8);
        game_call(
            base + BOX,
            x,
            usize::from(TOP),
            &[BOX_LAYER, usize::from(WIDTH), height, usize::MAX],
        );
        for (label, value) in options.chain(back) {
            let colour = base + TEXT_COLOUR;
            let row = [
                usize::from(WIDTH),
                TEXT_LAYER,
                colour,
                label,
                value,
                float(1),
            ];
            game_call(base + ROW, x, y, &row);
            y += usize::from(ROW_HEIGHT);
        }
        let (sprite, rectangle) = CURSORS[usize::from(new_cursor[0] != 0)];
        let mut stack = [
            float(LEFT - 10),
            float(FIRST_ROW + cursor * ROW_HEIGHT),
            CURSOR_LAYER,
            16,
            16,
            0,
            0,
            0,
            0,
        ];
        stack[5..].copy_from_slice(&rectangle);
        game_call(base + CURSOR, base + sprite, base + CURSOR_TINT, &stack);
    }
    true
}

/// Call a game procedure that takes ECX, EDX and stack words the caller
/// removes (the convention at every call site read: RVA 0x7c952, 0x7c9d1,
/// 0x7e3d2, 0x808e0). `stack[0]` is the word nearest the return address.
///
/// The stack pointer is restored from a static, not by adding the words
/// back and not through a register: that holds whatever the callee leaves
/// on the stack or in the callee-saved registers. Caller cleanup was read at
/// the four call sites above, not in every procedure they reach. Returns
/// EAX as the procedure left it.
///
/// # Safety
/// `target` is a procedure of the admitted image with this convention and
/// these arguments, called on the game's main thread. Not reentrant.
pub(super) unsafe fn game_call(target: usize, ecx: usize, edx: usize, stack: &[usize]) -> usize {
    // SAFETY: every register is saved and restored around the call, and the
    // stack pointer is put back from SAVED_STACK whatever the callee did
    // with the pushed words. The callee may use the x87 and SSE registers
    // the C convention lets it. The caller upholds the rest.
    unsafe {
        asm!(
            "pushad",
            "mov dword ptr [{saved}], esp",
            "2:",
            "test {count}, {count}",
            "jz 3f",
            "dec {count}",
            "push dword ptr [{words} + {count} * 4]",
            "jmp 2b",
            "3:",
            "call {target}",
            "mov dword ptr [{returned}], eax",
            "mov esp, dword ptr [{saved}]",
            "popad",
            saved = sym SAVED_STACK,
            returned = sym RETURNED,
            count = in(reg) stack.len(),
            words = in(reg) stack.as_ptr(),
            target = in(reg) target,
            in("ecx") ecx,
            in("edx") edx,
            clobber_abi("C"),
        );
    }
    RETURNED.load(Ordering::Relaxed)
}
