//! Geo effect speed in the running game: the hooks [`geo`] names, the code
//! edits that reach them, and the speed file `mods\geo-speed.txt`.
//!
//! The mod list's frame (`windows::menu`) calls [`tick`] after the stock
//! per-frame update returns, with the applied state of the option
//! `geo-speed/geo-speed`. Code is written only there, when no procedure it
//! edits is running: the Settings row's thirteen edits while the option is
//! on, and the Geo speed group's 29 while it is on at 2x or 4x.
//!
//! The hooks the chain's effects reach ([`Hook::Effect`] and the four after
//! it) are trampolines: they save every register, the flags and the x87 and
//! SSE state, change the call's stack words in place ([`geo::adjust_call`]),
//! put everything back and jump to the stock procedure, which sees the call
//! exactly as the game made it but for that one word.

use super::menu::game_call;
use super::{BASE, FlushInstructionCache, GetCurrentProcess, PAGE_EXECUTE_READWRITE};
use super::{VirtualProtect, read_copy, read_word, runtime};
use crate::geo::{self, HelpLine, Hook, Speed, Switch};
use crate::modmenu::Memory;
use std::io::Read as _;
use std::ptr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

/// `row(ecx x, edx y; width, layer, colour, label, value, f32 scale)`.
const ROW: usize = 0xd_d2c0;
const TEXT_LAYER: usize = 0xc7a7;
/// The normal and the greyed text colour.
const TEXT_COLOUR: usize = 0x1a_d538;
const GREYED_COLOUR: usize = 0x1a_e3e8;
/// The box width the draw stores (RVA 0x7c905).
const WIDTH: usize = 0x26_4740;
/// The scene phase global, and the input byte for left.
const PHASE: usize = 0x27_729c;
const LEFT_INPUT: usize = 0x37_8d9f;
/// The box's right edge.
const RIGHT: usize = 0x1c0;
/// Page 1's help pointers, one per stock row (VA 0x8be60c, RVA 0x7e3fc).
const HELP_POINTERS: usize = 0x4b_e60c;
/// An empty help line, for a help pointer that cannot be read.
const NO_HELP: &[u8] = &[0];
const MODS: &str = "mods";
const FILE: &str = "geo-speed.txt";

/// The speed's factor, which the hooks read; 0 until the file is read.
static FACTOR: AtomicU32 = AtomicU32::new(0);
/// The hit pose's frames at that factor, which the flinch stub loads.
static FLINCH: AtomicU32 = AtomicU32::new(geo::FLINCH);
/// The Settings row's edits are in place.
static ROW_ON: AtomicBool = AtomicBool::new(false);
/// Settings changed the speed; the next tick saves it.
static CHANGED: AtomicBool = AtomicBool::new(false);
/// Extra stock calls of the chain owed to the next frame.
static OWED: AtomicU32 = AtomicU32::new(0);
/// The chain hook ran and the battle has stayed in a Geo phase since
/// ([`geo::in_sequence`]); cleared at the end of the first frame outside
/// ([`geo::chained_after_frame`]).
static CHAINED: AtomicBool = AtomicBool::new(false);
/// The gauge hook's state, which the tick hook reads.
static GAUGE: geo::Gauge = geo::Gauge::new();
/// The stock frames the frame's Geo hooks stood for ([`geo::Waits`]).
static WAITS: geo::Waits = geo::Waits::new();
/// What a scene wait's countdown loses on each call of the scene VM, which
/// the wait stub loads: 1, the stock step, but on the frame after a faster
/// Geo hook ran under the script lock ([`geo::Waits::frame_end`]).
static WAIT_STEP: AtomicU32 = AtomicU32::new(1);
/// The script lock's loaded address ([`geo::SCRIPT_LOCK`]), which the wait
/// stub reads the lock through; stored before the stub can be reached.
static SCRIPT_LOCK_AT: AtomicUsize = AtomicUsize::new(0);
/// Edits that could not be taken out are left in place: the speed held at
/// 1x and the row's value fixed.
static INERT: AtomicBool = AtomicBool::new(false);
/// [`start`] admitted the executable and Geo speed has not been refused
/// since: only then are the long sounds sought, prepared and gated
/// ([`super::sound`]).
static ADMITTED: AtomicBool = AtomicBool::new(false);

enum State {
    Unread,
    Refused,
    Ready {
        /// The Settings row's edits are in place.
        row: bool,
        /// The Geo speed group's edits are in place.
        fast: bool,
    },
}

static STATE: Mutex<State> = Mutex::new(State::Unread);

/// One frame's work, after the stock update, while the option is `enabled`.
pub(super) fn tick(base: usize, enabled: bool) {
    let admitted = enabled && ADMITTED.load(Ordering::Acquire);
    super::sound::frame(base, admitted);
    if CHAINED.load(Ordering::Acquire) {
        CHAINED.store(
            geo::chained_after_frame(true, geo_words(base)),
            Ordering::Release,
        );
    }
    // The long sounds' latch, held open through a Geo sequence at its
    // speed ([`super::sound::sequence`]); the chain hook opens it on the
    // sequence's first frame.
    if admitted
        && geo_words(base).is_some_and(|(phase, step)| {
            geo::in_sequence(phase, step, CHAINED.load(Ordering::Acquire))
        })
    {
        super::sound::sequence(base, FACTOR.load(Ordering::Acquire));
    }
    correct_popups(base);
    // The next frame's step for scene waits, from what this frame's Geo
    // hooks stood for; an unreadable lock is no lock.
    WAIT_STEP.store(
        WAITS.frame_end(|| read_word(base + geo::SCRIPT_LOCK).is_some_and(|lock| lock != 0)),
        Ordering::Release,
    );
    let Ok(mut state) = STATE.lock() else {
        return;
    };
    if matches!(*state, State::Unread) {
        if !enabled {
            return;
        }
        *state = match start() {
            Ok(speed) => {
                set_factor(speed.factor());
                ADMITTED.store(true, Ordering::Release);
                log(format_args!("geo speed ready: {}x", speed.factor()));
                State::Ready {
                    row: false,
                    fast: false,
                }
            }
            Err(error) => {
                log(format_args!("geo speed refused: {error}"));
                State::Refused
            }
        };
    }
    let State::Ready { mut row, mut fast } = *state else {
        return;
    };
    let speed = speed();
    if CHANGED.swap(false, Ordering::AcqRel) {
        log(format_args!("geo speed set to {}x", speed.factor()));
        match save(speed) {
            Ok(()) => log(format_args!("geo speed saved")),
            Err(error) => log(format_args!(
                "geo speed could not be saved: {error}; it holds until the game exits"
            )),
        }
    }
    let result = (|| {
        if row != enabled {
            edit(base, &geo::ROW_SITES, enabled)?;
            row = enabled;
            ROW_ON.store(enabled, Ordering::Release);
            log(format_args!(
                "geo speed settings row {}",
                if enabled { "on" } else { "off" }
            ));
            move_cursor(base, enabled);
        }
        let want = enabled && speed != Speed::One;
        if fast != want {
            OWED.store(0, Ordering::Release);
            GAUGE.reset();
            WAIT_STEP.store(1, Ordering::Release);
            edit(base, &geo::SPEED_SITES, want)?;
            fast = want;
            log(format_args!(
                "geo speed calls {}",
                if want { "hooked" } else { "stock" }
            ));
        }
        Ok::<(), String>(())
    })();
    *state = State::Ready { row, fast };
    if let Err(error) = result {
        refuse(&mut state, base, &error);
    }
}

/// Give up for this launch, with every edit that can be put back put back
/// and the speed held at 1x, where the hooks make the stock calls only. A
/// group that cannot come out (its bytes are not the DLL's, or a write
/// fails) stays whole, as `switch` leaves it, and inert: the row's value no
/// longer changes.
fn refuse(state: &mut State, base: usize, error: &str) {
    log(format_args!("geo speed refused: {error}"));
    ADMITTED.store(false, Ordering::Release);
    if let State::Ready { row, fast } = *state {
        set_factor(Speed::One.factor());
        OWED.store(0, Ordering::Release);
        GAUGE.reset();
        WAIT_STEP.store(1, Ordering::Release);
        if fast && let Err(error) = edit(base, &geo::SPEED_SITES, false) {
            INERT.store(true, Ordering::Release);
            log(format_args!("geo speed calls left hooked at 1x: {error}"));
        }
        if row {
            match edit(base, &geo::ROW_SITES, false) {
                Ok(()) => {
                    ROW_ON.store(false, Ordering::Release);
                    move_cursor(base, false);
                }
                Err(error) => {
                    INERT.store(true, Ordering::Release);
                    log(format_args!(
                        "geo speed settings row left in place, inert: {error}"
                    ));
                }
            }
        }
    }
    *state = State::Refused;
}

/// The admitted executable, then the speed file: missing is the default,
/// unreadable or malformed is the default and logged.
fn start() -> Result<Speed, String> {
    let exe = std::env::current_exe().and_then(std::fs::read);
    if !exe.is_ok_and(|bytes| sha256::sha256(&bytes) == super::lab::EXE_HASH) {
        return Err("unexpected executable SHA-256".into());
    }
    let path = folder().map_err(|e| e.to_string())?.join(FILE);
    let mut text = String::new();
    match std::fs::File::open(&path)
        .and_then(|file| file.take(geo::MAX_FILE + 1).read_to_string(&mut text))
    {
        Ok(_) => Ok(geo::parse_file(&text).unwrap_or_else(|error| {
            log(format_args!(
                "geo speed file refused: {error}; using {}x",
                Speed::DEFAULT.factor()
            ));
            Speed::DEFAULT
        })),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Speed::DEFAULT),
        Err(error) => {
            log(format_args!(
                "geo speed file unreadable: {error}; using {}x",
                Speed::DEFAULT.factor()
            ));
            Ok(Speed::DEFAULT)
        }
    }
}

fn folder() -> std::io::Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(exe
        .parent()
        .ok_or_else(|| std::io::Error::other("the game has no folder"))?
        .join(MODS))
}

/// Write the speed file whole as `<name>.new`, then rename it over the old.
fn save(speed: Speed) -> std::io::Result<()> {
    let folder = folder()?;
    let staged = folder.join(format!("{FILE}.new"));
    std::fs::write(&staged, geo::file_text(speed))?;
    std::fs::rename(&staged, folder.join(FILE))
}

/// A page-1 cursor on Next Page follows it once the row has come (`on`) or
/// gone ([`geo::move_cursor`]); a move that does not verify is logged.
fn move_cursor(base: usize, on: bool) {
    if !geo::move_cursor(&mut Game(base), on) {
        log(format_args!("geo speed could not move the Settings cursor"));
    }
}

/// The factor the hooks read, and the hit pose's frames with it.
fn set_factor(factor: u32) {
    FLINCH.store(geo::flinch_frames(factor), Ordering::Release);
    FACTOR.store(factor, Ordering::Release);
}

fn edit(base: usize, sites: &[geo::Site], on: bool) -> Result<(), String> {
    // The stock procedures the trampolines jump to, before any call can
    // reach them: each hook's callee ([`geo::callee`]); and the lock the
    // wait stub reads.
    SCRIPT_LOCK_AT.store(base + geo::SCRIPT_LOCK, Ordering::Release);
    for site in sites {
        if let geo::Edit::Call { hook, .. } = site.edit
            && let Some(rva) = geo::callee(hook)
        {
            TARGETS[hook as usize].store(base + rva, Ordering::Release);
        }
    }
    let hooks = |hook: Hook| match hook {
        Hook::Draw => (draw as Fastcall1 as *const ()).addr(),
        Hook::Help => (help as Fastcall2 as *const ()).addr(),
        Hook::Change => (change as Fastcall2 as *const ()).addr(),
        Hook::Chain => (chain as Plain as *const ()).addr(),
        Hook::Bonus => (bonus as Plain as *const ()).addr(),
        Hook::Tick => (gauge_tick as Fastcall2 as *const ()).addr(),
        Hook::Chime => (gauge_chime as Fastcall2 as *const ()).addr(),
        Hook::Effect => (effect as Naked as *const ()).addr(),
        Hook::DelayedSound => (delayed_sound as Naked as *const ()).addr(),
        Hook::Glide => (glide as Naked as *const ()).addr(),
        Hook::Zoom => (zoom as Naked as *const ()).addr(),
        Hook::Follow => (follow as Naked as *const ()).addr(),
        Hook::Damage => (damage as Naked as *const ()).addr(),
        Hook::Flinch => (flinch as Naked as *const ()).addr(),
        Hook::Fade => (fade as Naked as *const ()).addr(),
        Hook::Wait => (wait as Naked as *const ()).addr(),
    };
    match geo::switch(&mut Code(base), base, sites, &hooks, on) {
        Ok(()) => Ok(()),
        Err(Switch::Unexpected(rva)) => Err(format!("unexpected code at RVA {rva:#x}")),
        Err(Switch::Unwritten(rva)) => Err(format!("could not write RVA {rva:#x}; put back")),
        // A half-patched image is not left running.
        Err(Switch::Broken(_)) => std::process::abort(),
    }
}

type Fastcall1 = extern "fastcall" fn(usize);
type Fastcall2 = extern "fastcall" fn(usize, usize);
type Plain = extern "C" fn() -> usize;
type Naked = unsafe extern "C" fn();

/// The game's data at its load address, by RVA.
struct Game(usize);

impl Memory for Game {
    fn read(&mut self, address: usize, bytes: &mut [u8]) -> bool {
        read_copy(self.0 + address, bytes)
    }

    fn write(&mut self, address: usize, bytes: &[u8]) -> bool {
        super::write_copy(self.0 + address, bytes)
    }
}

/// The game's code at its load address, by RVA: a write makes the span
/// writable, copies, flushes the instruction cache, restores the page's
/// protection and reads the bytes back.
struct Code(usize);

impl Memory for Code {
    fn read(&mut self, address: usize, bytes: &mut [u8]) -> bool {
        read_copy(self.0 + address, bytes)
    }

    fn write(&mut self, address: usize, bytes: &[u8]) -> bool {
        let code = ptr::with_exposed_provenance_mut::<u8>(self.0 + address);
        let mut old = 0;
        // SAFETY: the span is code of the admitted image that `switch`
        // read back just before; VirtualProtect covers every page it touches.
        if unsafe {
            VirtualProtect(
                code.cast(),
                bytes.len(),
                PAGE_EXECUTE_READWRITE,
                &raw mut old,
            )
        } == 0
        {
            return false;
        }
        // SAFETY: the span is writable now, and the source is a distinct
        // buffer. The game's main thread is here, outside every procedure
        // these edits reach.
        unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), code, bytes.len()) };
        let mut ignored = 0;
        // SAFETY: the same span and the current process handle; the
        // protection is the one VirtualProtect returned.
        let flushed =
            unsafe { FlushInstructionCache(GetCurrentProcess(), code.cast(), bytes.len()) } != 0;
        // SAFETY: as above.
        let restored =
            unsafe { VirtualProtect(code.cast(), bytes.len(), old, &raw mut ignored) } != 0;
        let mut back = vec![0; bytes.len()];
        flushed && restored && read_copy(self.0 + address, &mut back) && back == bytes
    }
}

fn log(message: std::fmt::Arguments<'_>) {
    if let Some(runtime) = runtime() {
        runtime.log(message);
    }
}

fn speed() -> Speed {
    Speed::from_factor(FACTOR.load(Ordering::Acquire)).unwrap_or(Speed::DEFAULT)
}

/// The cursor is on the new row, page 1's index 10.
fn on_row(base: usize) -> bool {
    geo::on_row(
        ROW_ON.load(Ordering::Acquire),
        read_word(base + geo::SETTINGS_PAGE),
        read_word(base + geo::CURSOR),
    )
}

/// The Settings draw (`mov ecx, edi; call` at RVA 0x809c2: ECX the box's x,
/// or negative for the right edge less the width, and no stack words), then
/// the new row in Next Page's stock place (Next Page is drawn one row lower
/// by its moved immediates), as the page's own rows are drawn.
extern "fastcall" fn draw(x: usize) {
    let base = BASE.load(Ordering::Acquire);
    // SAFETY: the stock target of the call this hook replaced, with the same
    // register argument; it reads no other register on entry (RVA 0x7c6e0).
    let stock: Fastcall1 = unsafe { std::mem::transmute(base + geo::DRAW) };
    stock(x);
    if !ROW_ON.load(Ordering::Acquire)
        || read_word(base + geo::SETTINGS_PAGE) != Some(geo::PAGE as usize)
    {
        return;
    }
    let Some(width) = read_word(base + WIDTH).filter(|&width| width != 0) else {
        return;
    };
    // The draw's own rule for its box (RVA 0x7c90f..0x7c918).
    let x = if x.cast_signed() < 0 {
        RIGHT - width
    } else {
        x
    };
    let y = geo::row_y(geo::ROW);
    let colour = if geo::greyed(read_word(base + PHASE)) {
        GREYED_COLOUR
    } else {
        TEXT_COLOUR
    };
    let row = [
        width,
        TEXT_LAYER,
        base + colour,
        geo::LABEL.as_ptr().addr(),
        speed().label().as_ptr().addr(),
        1.0_f32.to_bits() as usize,
    ];
    // SAFETY: an admitted build, on the game's main thread, inside the
    // Settings screen's update just after its own draw returned: the call
    // layout of every page-1 row (RVA 0x7c9c1..0x7c9d1). The strings are
    // statics.
    unsafe { game_call(base + ROW, x, y, &row) };
}

/// The help line (`xor edx, edx; call` at RVA 0x7e457: ECX the text, no
/// stack words). On the new row ECX holds Next Page's help pointer, replaced
/// by the row's own text; on Next Page, now index 11, it holds the word past
/// page 1's help pointers (RVA 0x7e3fc), replaced by Next Page's pointer.
extern "fastcall" fn help(text: usize, edx: usize) {
    let base = BASE.load(Ordering::Acquire);
    let text = match geo::help_line(
        ROW_ON.load(Ordering::Acquire),
        read_word(base + geo::SETTINGS_PAGE),
        read_word(base + geo::CURSOR),
    ) {
        HelpLine::Stock => text,
        HelpLine::Row => geo::HELP.as_ptr().addr(),
        // Never `text` here: on index 11 it is the word past the pointers.
        HelpLine::Entry(index) => read_word(base + HELP_POINTERS + index as usize * 4)
            .unwrap_or_else(|| NO_HELP.as_ptr().addr()),
    };
    // SAFETY: the stock target of the call this hook replaced, with both
    // register arguments as the call site set them.
    let stock: Fastcall2 = unsafe { std::mem::transmute(base + geo::HELP_LINE) };
    stock(text, edx);
}

/// The value-change sound (`call` at RVA 0x8114b: ECX the sound, EDX the
/// volume, three stack words the caller removes). The screen reaches it for
/// the new row through its jump table's entry 10, moved to the default case
/// (RVA 0x81828, 0x80c7e, 0x81358); the change is made here, then the sound
/// plays.
extern "fastcall" fn change(sound: usize, volume: usize) {
    let base = BASE.load(Ordering::Acquire);
    if !INERT.load(Ordering::Acquire) && on_row(base) && !geo::greyed(read_word(base + PHASE)) {
        let mut left = [0];
        if read_copy(base + LEFT_INPUT, &mut left) {
            let next = geo::changed(speed(), left[0]);
            set_factor(next.factor());
            CHANGED.store(true, Ordering::Release);
        }
    }
    // SAFETY: an admitted build, on the game's main thread: the call this
    // hook replaced, with its registers; the procedure reads its first and
    // third stack words only (RVA 0xde0d3, 0xde132).
    unsafe { game_call(base + geo::SOUND, sound, volume, &[0, 0, 0]) };
}

/// The Geo chain state machine, once a frame as in stock, with the
/// countdown lowered first by the stock calls the speed adds that would
/// not act ([`geo::chain_frame`]).
extern "C" fn chain() -> usize {
    let base = BASE.load(Ordering::Acquire);
    CHAINED.store(true, Ordering::Release);
    // SAFETY: the stock target of the call this hook replaced, which takes
    // no arguments and loads every register it reads (RVA 0x46090).
    let stock: Plain = unsafe { std::mem::transmute(base + geo::CHAIN) };
    let factor = FACTOR.load(Ordering::Acquire);
    // Before the chain's own sounds start: the long sounds' latch.
    super::sound::sequence(base, factor);
    let (done, owed, stood) = geo::chain_frame(
        &mut Game(base),
        factor,
        OWED.load(Ordering::Acquire),
        || {
            let before = zoom_words(base);
            let done = stock();
            if let (Some(before), Some(after)) = (before, zoom_words(base))
                && let Some(words) = geo::zoom_out(before, after, factor)
            {
                let mut bytes = [0; 12];
                for (chunk, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
                    chunk.copy_from_slice(&word.to_le_bytes());
                }
                if !super::write_copy(base + geo::ZOOM_WORDS, &bytes) {
                    log(format_args!("geo speed could not speed up a zoom out"));
                }
            }
            done
        },
    );
    OWED.store(owed, Ordering::Release);
    WAITS.stood(stood);
    done
}

/// The battle phase and the enemy turn's step, read only in the enemy
/// turn's phase 0xc8 (0 in any other, where no Geo test reads it).
fn geo_words(base: usize) -> Option<(u32, u32)> {
    let word = |rva: usize| read_word(base + rva).and_then(|word| u32::try_from(word).ok());
    let phase = word(geo::BATTLE_PHASE)?;
    let step = if phase == 0xc8 {
        word(geo::ENEMY_STEP)?
    } else {
        0
    };
    Some((phase, step))
}

/// The camera's zoom target, step and frames left.
fn zoom_words(base: usize) -> Option<[u32; 3]> {
    let mut bytes = [0; 12];
    if !read_copy(base + geo::ZOOM_WORDS, &mut bytes) {
        return None;
    }
    let word =
        |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    Some([word(0), word(4), word(8)])
}

/// The Bonus Gauge drain, called up to the speed's factor a frame until it
/// is done, in a Geo sequence ([`geo::gauge_factor`]). Each stock call
/// moves one point and its sounds (RVA 0x455c0..0x45688): a tick every 5
/// points, which [`gauge_tick`] thins to one in the factor, and a rank-up
/// every 100.
extern "C" fn bonus() -> usize {
    let base = BASE.load(Ordering::Acquire);
    // SAFETY: as for `chain`; RVA 0x455c0 takes no arguments.
    let stock: Plain = unsafe { std::mem::transmute(base + geo::BONUS) };
    let factor = geo::gauge_factor(
        FACTOR.load(Ordering::Acquire),
        geo_words(base),
        CHAINED.load(Ordering::Acquire),
    );
    // Each stock call it made is one stock frame of the drain.
    let (done, calls) = GAUGE.frame(factor, || gauge_points(base), || stock());
    WAITS.stood(calls);
    done
}

/// The drain's points left, 0 when unreadable or negative.
fn gauge_points(base: usize) -> u32 {
    read_word(base + geo::GAUGE_POINTS)
        .and_then(|word| u32::try_from(word).ok())
        .and_then(|word| u32::try_from(word.cast_signed()).ok())
        .unwrap_or(0)
}

/// The drain's tick (`mov ecx, 0x1a; call` at RVA 0x4561e: ECX the sound,
/// EDX the volume, three zero stack words the caller removes, ECX pushed
/// there being 0, the remainder the `jne` at RVA 0x4560e tested), reached
/// with the points left a multiple of 5 before the drain moves one. It
/// plays as in stock but in a gauge drained faster, where it plays one in
/// the factor ([`geo::Gauge::tick`]); after the call the drain writes EAX
/// (as AX), ECX and EDX before it reads them (RVA 0x45623..0x45688).
extern "fastcall" fn gauge_tick(sound: usize, volume: usize) {
    let base = BASE.load(Ordering::Acquire);
    if GAUGE.tick(gauge_points(base)) {
        // SAFETY: as for `change`: the call this hook replaced, with its
        // registers and its three stack words (RVA 0x45616..0x4561a).
        unsafe { game_call(base + geo::SOUND, sound, volume, &[0, 0, 0]) };
    }
}

/// The drain's rank-up chime (`mov ecx, 0x18` at RVA 0x4566f, `call` at
/// 0x4567b: ECX the sound, EDX the volume, three stack words the caller removes, the second
/// ECX pushed there and unread, the others 0). It plays as in stock; in a
/// Geo sequence's faster gauge ([`geo::chime_factor`]) the gate is set
/// first, so the chime's voice plays it shortened. After the call the
/// drain writes EAX and pops ECX (RVA 0x45680..0x45688).
extern "fastcall" fn gauge_chime(sound: usize, volume: usize) {
    let base = BASE.load(Ordering::Acquire);
    super::sound::chime(
        base,
        geo::chime_factor(
            GAUGE.calls(),
            geo_words(base),
            CHAINED.load(Ordering::Acquire),
        ),
    );
    // SAFETY: as for `change`: the call this hook replaced, with its
    // registers; the procedure reads its first and third stack words only
    // (RVA 0xde0d3, 0xde132), both 0 here (RVA 0x4566a, 0x4566d).
    unsafe { game_call(base + geo::SOUND, sound, volume, &[0, 0, 0]) };
}

/// Where the trampolines jump, by [`Hook`]: each hook's stock procedure
/// ([`geo::callee`]) at its loaded address.
static TARGETS: [AtomicUsize; HOOKS] = [const { AtomicUsize::new(0) }; HOOKS];
const HOOKS: usize = Hook::Wait as usize + 1;
/// A hook's entry in [`TARGETS`], in bytes.
const fn target(hook: Hook) -> usize {
    hook as usize * size_of::<AtomicUsize>()
}

/// A trampoline for a hooked call whose stack words [`geo::adjust_call`]
/// changes: on entry the return address is at ESP and the call's stack
/// words follow it. It saves the flags and every register (36 bytes, so the
/// words are at the saved ESP + 40), the x87 and SSE state in a 16-aligned
/// area, calls `$adjust` with the words' address, restores all of it and
/// jumps to the stock procedure with the return address untouched, so a
/// caller-cleanup and a callee-cleanup procedure both see their own call.
macro_rules! adjusting {
    ($name:ident, $adjust:ident, $hook:expr) => {
        #[unsafe(naked)]
        unsafe extern "C" fn $name() {
            core::arch::naked_asm!(
                "pushfd",
                "pushad",
                "cld",
                "mov ebp, esp",
                "sub esp, 512",
                "and esp, -16",
                "fxsave [esp]",
                "lea eax, [ebp + 40]",
                "push eax",
                "call {adjust}",
                "add esp, 4",
                "fxrstor [esp]",
                "mov esp, ebp",
                "popad",
                "popfd",
                "jmp dword ptr [{targets} + {target}]",
                adjust = sym $adjust,
                targets = sym TARGETS,
                target = const target($hook),
            )
        }

        extern "C" fn $adjust(words: *mut u32) {
            adjust($hook, words);
        }
    };
}

adjusting!(effect, adjust_effect, Hook::Effect);
adjusting!(delayed_sound, adjust_delayed_sound, Hook::DelayedSound);
adjusting!(glide, adjust_glide, Hook::Glide);
adjusting!(zoom, adjust_zoom, Hook::Zoom);
adjusting!(follow, adjust_follow, Hook::Follow);

/// One hooked call's stack words, made what the speed needs. The follow
/// changes only in a Geo sequence; the chain's other effects are reached from
/// the chain alone.
fn adjust(hook: Hook, words: *mut u32) {
    let Some((count, _)) = geo::stack_words(hook) else {
        return;
    };
    let geo = hook != Hook::Follow
        || geo_words(BASE.load(Ordering::Acquire)).is_some_and(|(phase, step)| {
            geo::in_sequence(phase, step, CHAINED.load(Ordering::Acquire))
        });
    // SAFETY: the trampoline passes the address of the hooked call's first
    // stack word; the call site pushed `count` of them (`stack_words`, read
    // at each site in the specimen), live until the stock procedure returns.
    let words = unsafe { std::slice::from_raw_parts_mut(words, count) };
    geo::adjust_call(hook, words, FACTOR.load(Ordering::Acquire), geo);
}

/// The unit damage call (EDX the unit, two stack words the caller removes):
/// the slot table read first, then the stock call with the same registers,
/// flags and words, then any damage popup it spawned made as fast
/// ([`popup_after`]); the registers and flags the stock call returned with
/// are the caller's.
#[unsafe(naked)]
unsafe extern "C" fn damage() {
    core::arch::naked_asm!(
        "pushfd",
        "pushad",
        "cld",
        "mov ebp, esp",
        "sub esp, 512",
        "and esp, -16",
        "fxsave [esp]",
        "call {before}",
        "fxrstor [esp]",
        "mov esp, ebp",
        "popad",
        "popfd",
        // The two words again, under the return address into this hook.
        "push dword ptr [esp + 8]",
        "push dword ptr [esp + 8]",
        "call dword ptr [{targets} + {target}]",
        // The two words off again; LEA keeps the flags the call returned.
        "lea esp, [esp + 8]",
        "pushfd",
        "pushad",
        "cld",
        "mov ebp, esp",
        "sub esp, 512",
        "and esp, -16",
        "fxsave [esp]",
        "call {after}",
        "fxrstor [esp]",
        "mov esp, ebp",
        "popad",
        "popfd",
        "ret",
        before = sym popup_before,
        after = sym popup_after,
        targets = sym TARGETS,
        target = const target(Hook::Damage),
    )
}

/// The slot table as the damage call found it, while a speed is set.
static SLOTS_BEFORE: Mutex<Vec<u8>> = Mutex::new(Vec::new());

extern "C" fn popup_before() {
    let Ok(mut table) = SLOTS_BEFORE.lock() else {
        return;
    };
    table.clear();
    if !Speed::from_factor(FACTOR.load(Ordering::Acquire)).is_some_and(|speed| speed != Speed::One)
    {
        return;
    }
    table.resize(geo::SLOT_COUNT * geo::SLOT_SIZE, 0);
    if !read_copy(BASE.load(Ordering::Acquire) + geo::SLOTS, &mut table) {
        table.clear();
    }
}

/// Each popup the damage call spawned, made as fast ([`geo::popup_scaled`])
/// and written back whole, its spawned record kept for the frame-end
/// correction ([`correct_popups`]). One that cannot be read or made fast
/// stays stock; a write that does not verify is classified by reading the
/// record back: fast (kept), stock, or neither (the stock record put back).
extern "C" fn popup_after() {
    let Ok(mut before) = SLOTS_BEFORE.lock() else {
        return;
    };
    if before.is_empty() {
        return;
    }
    let base = BASE.load(Ordering::Acquire);
    let factor = FACTOR.load(Ordering::Acquire);
    let mut after = vec![0; before.len()];
    if read_copy(base + geo::SLOTS, &mut after) {
        let update = u32::try_from(base + geo::POPUP_UPDATE).unwrap_or(0);
        for record in geo::new_popups(&before, &after, update) {
            let address = record as usize;
            let mut bytes = vec![0; geo::POPUP_SIZE];
            let Some(fast) = read_copy(address, &mut bytes)
                .then(|| geo::popup_scaled(&bytes, factor))
                .flatten()
            else {
                log(format_args!("geo speed left a damage popup at stock speed"));
                continue;
            };
            let fast_now = super::write_copy(address, &fast) || {
                let mut back = vec![0; geo::POPUP_SIZE];
                let read = read_copy(address, &mut back);
                if read && back == fast {
                    true
                } else {
                    let stock = read && back == bytes;
                    if !stock && !super::write_copy(address, &bytes) {
                        log(format_args!("geo speed could not put a damage popup back"));
                    }
                    log(format_args!("geo speed left a damage popup at stock speed"));
                    false
                }
            };
            if fast_now && let Ok(mut origins) = ORIGINS.lock() {
                origins.retain(|(kept, _)| *kept != address);
                origins.push((address, bytes));
            }
        }
    }
    before.clear();
}

/// The fast popups alive, each with its record as the spawn wrote it.
static ORIGINS: Mutex<Vec<(usize, Vec<u8>)>> = Mutex::new(Vec::new());

/// At the end of a frame, each fast popup still in the handler slot table
/// set so that its next update lands on the stock path
/// ([`geo::popup_corrected`]). One no longer there, no longer its spawn's
/// fast record, or unreadable is dropped; one whose write does not verify
/// is dropped and logged.
fn correct_popups(base: usize) {
    let Ok(mut origins) = ORIGINS.lock() else {
        return;
    };
    if origins.is_empty() {
        return;
    }
    let factor = FACTOR.load(Ordering::Acquire);
    let mut table = vec![0; geo::SLOT_COUNT * geo::SLOT_SIZE];
    let update = u32::try_from(base + geo::POPUP_UPDATE).unwrap_or(0);
    let live = if read_copy(base + geo::SLOTS, &mut table) {
        geo::popup_records(&table, update)
    } else {
        Vec::new()
    };
    origins.retain(|(address, origin)| {
        if !live.iter().any(|&record| record as usize == *address) {
            return false;
        }
        let mut current = vec![0; geo::POPUP_SIZE];
        let Some(corrected) = read_copy(*address, &mut current)
            .then(|| geo::popup_corrected(origin, &current, factor))
            .flatten()
        else {
            return false;
        };
        if corrected != current && !super::write_copy(*address, &corrected) {
            log(format_args!(
                "geo speed could not keep a damage popup in step"
            ));
            return false;
        }
        true
    });
}

/// `mov eax, 0xa` at RVA 0x468df, the hit pose's frames: the same
/// register, the frames at the speed, flags untouched.
#[unsafe(naked)]
unsafe extern "C" fn flinch() {
    core::arch::naked_asm!("mov eax, dword ptr [{frames}]", "ret", frames = sym FLINCH)
}

/// `dec byte ptr [ebx+0x111]; mov al, [ebx+0x111]; test al, al` at RVA
/// 0xd02dd, the popup fade (EBX the record): the alpha less the speed the
/// record's tag holds, 1 for an untagged one, AL and the flags as the stock
/// `test` leaves them for the `jle` after it; ECX kept.
#[unsafe(naked)]
unsafe extern "C" fn fade() {
    core::arch::naked_asm!(
        "push ecx",
        "movzx ecx, byte ptr [ebx + {tag}]",
        "cmp ecx, 1",
        "adc ecx, 0",
        "mov al, byte ptr [ebx + {alpha}]",
        "sub al, cl",
        "mov byte ptr [ebx + {alpha}], al",
        "pop ecx",
        "test al, al",
        "ret",
        tag = const geo::POPUP_TAG,
        alpha = const geo::POPUP_ALPHA,
    )
}

/// `dec dword ptr [esi+0x20]; mov ecx, 0` at RVA 0xb651f, a scene context's
/// wait countdown (ESI the context, the countdown above 0: RVA 0xb64d0): the
/// countdown less the frame's step ([`WAIT_STEP`]) while the script lock
/// reads set at this call, less 1, the stock `dec`, when it reads clear (a
/// scene that unlocked earlier in the frame leaves the others the stock
/// step); never below 0, ECX 0, EAX and EDX kept (AL is the byte the VM
/// stores after it), and the zero flag as the stock `dec` leaves it for the
/// `cmove` at RVA 0xb652a: set when the countdown has reached 0.
#[unsafe(naked)]
unsafe extern "C" fn wait() {
    core::arch::naked_asm!(
        "push eax",
        "push edx",
        "mov edx, 1",
        "mov eax, dword ptr [{lock}]",
        "cmp dword ptr [eax], 0",
        "je 2f",
        "mov edx, dword ptr [{step}]",
        "2:",
        "mov eax, dword ptr [esi + 0x20]",
        "sub eax, edx",
        "jge 3f",
        "xor eax, eax",
        "3:",
        "mov dword ptr [esi + 0x20], eax",
        "pop edx",
        "pop eax",
        "mov ecx, 0",
        "cmp dword ptr [esi + 0x20], 0",
        "ret",
        lock = sym SCRIPT_LOCK_AT,
        step = sym WAIT_STEP,
    )
}

#[cfg(all(test, target_arch = "x86"))]
mod tests {
    use super::{SCRIPT_LOCK_AT, WAIT_STEP, wait};
    use std::sync::atomic::Ordering;

    /// One call of the wait stub as the scene VM reaches it: a context
    /// whose countdown (+ 0x20) is `left`, the frame's `step`, the script
    /// lock word `lock`, EAX and EDX holding marks. Returns the countdown
    /// stored, EAX, ECX and EDX at return, and the zero flag.
    fn stub(left: u32, step: u32, lock: u32) -> (u32, u32, u32, u32, bool) {
        let mut context = [0xa5a5_a5a5_u32; 12];
        context[8] = left;
        let lock_word = lock;
        SCRIPT_LOCK_AT.store((&raw const lock_word).addr(), Ordering::Release);
        WAIT_STEP.store(step, Ordering::Release);
        let (eax, ecx, edx): (u32, u32, u32);
        let zero: u8;
        // SAFETY: the stub reads and writes only the context's + 0x20 word
        // through ESI and the two statics set above, keeps the stack
        // balanced and returns; ESI is saved around it because the compiler
        // reserves it.
        unsafe {
            core::arch::asm!(
                "push esi",
                "mov esi, {context}",
                "call {stub}",
                "setz {zero}",
                "pop esi",
                context = in(reg) context.as_mut_ptr(),
                stub = sym wait,
                zero = out(reg_byte) zero,
                inout("eax") 0x1234_5678_u32 => eax,
                inout("edx") 0x9abc_def0_u32 => edx,
                out("ecx") ecx,
            );
        }
        WAIT_STEP.store(1, Ordering::Release);
        assert!(
            context
                .iter()
                .enumerate()
                .all(|(at, word)| at == 8 || *word == 0xa5a5_a5a5),
            "only the countdown is written"
        );
        (context[8], eax, ecx, edx, zero != 0)
    }

    #[test]
    fn the_wait_stub_is_the_stock_dec_at_one_and_takes_the_step_under_the_lock() {
        const EAX: u32 = 0x1234_5678;
        const EDX: u32 = 0x9abc_def0;
        // Step 1 is the stock `dec`: the zero flag exactly at 0.
        assert_eq!(stub(600, 1, 1), (599, EAX, 0, EDX, false));
        assert_eq!(stub(1, 1, 1), (0, EAX, 0, EDX, true));
        assert_eq!(stub(2, 1, 0), (1, EAX, 0, EDX, false));
        // A larger step under the lock: positive, exactly 0, clamped at 0.
        assert_eq!(stub(600, 4, 1), (596, EAX, 0, EDX, false));
        assert_eq!(stub(4, 4, 1), (0, EAX, 0, EDX, true));
        assert_eq!(stub(3, 4, 1), (0, EAX, 0, EDX, true));
        assert_eq!(stub(600, 20, 1), (580, EAX, 0, EDX, false));
        // The lock clear at the call: the stock step whatever was published.
        assert_eq!(stub(10, 4, 0), (9, EAX, 0, EDX, false));
        assert_eq!(stub(1, 4, 0), (0, EAX, 0, EDX, true));
        // Any nonzero lock word is the lock.
        assert_eq!(stub(10, 4, 0xffff_ffff), (6, EAX, 0, EDX, false));
    }
}
