//! Pace only the three native battle walk calls. Each extra substep runs the
//! actor's native terrain, gravity, position and sprite clocks before asking
//! the stock path stepper for the next segment.

use super::geo::{Code, Game};
use super::{BASE, read_copy, read_word, runtime};
use crate::geo::{self, Hook, Speed, Switch};
use crate::walk::{self, SITES, STEPPER, Setting, State, WAIT_LOAD, WaitTails};
use std::arch::naked_asm;
use std::io::Read as _;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

const FILE: &str = "walk-speed.txt";
const GROUND_TICK: usize = 0x6_c830;
const POSITION_TICK: usize = 0x6_cba0;
const TERRAIN: usize = 0xd_2be0;
const SPRITE_TICK: usize = 0xd_e9e0;
const CAMERA: usize = 0x33_0980;
const CAMERA_ACTOR: usize = 0x27_72c4;
const ACTORS: usize = 0x33_8710;
const ACTOR_STRIDE: usize = 0x42c;
const ACTOR_COUNT: usize = 64;
const PATH: usize = 0x29c;
const PATH_INDEX: usize = 0x29e;
const INTERPOLATION: usize = 0x250;
const MODE: usize = 0x25_db3a;
const ENCOUNTER: usize = 0x2e_57b3;
const MOVE_REACH: usize = 0x3a0;
const SCRIPT_PC: usize = 0x10;
const FIXED_WAIT: u8 = 0x01;

const NATIVE: &[(usize, &[u8])] = &[
    (STEPPER, &[0x55, 0x8b, 0xec, 0x83, 0xe4, 0xf8]),
    (GROUND_TICK, &[0x55, 0x8b, 0xec, 0x51, 0x56, 0x8b, 0xf1]),
    (POSITION_TICK, &[0x55, 0x8b, 0xec, 0x83, 0xec, 0x10]),
    (TERRAIN, &[0x55, 0x8b, 0xec, 0x83, 0xec, 0x0c]),
    (SPRITE_TICK, &[0x56, 0x57, 0xbe, 1, 0, 0, 0]),
];

static STATE: Mutex<State> = Mutex::new(State::Unread);
static SELECTED: AtomicU32 = AtomicU32::new(2);
static ACTIVE: AtomicU32 = AtomicU32::new(1);
static CHANGED: AtomicBool = AtomicBool::new(false);
static WALKERS: AtomicU64 = AtomicU64::new(0);
static PREVIOUS: AtomicU64 = AtomicU64::new(0);
static CARRY: [AtomicU32; ACTOR_COUNT] = [const { AtomicU32::new(0) }; ACTOR_COUNT];
static WALK_STOOD: AtomicU32 = AtomicU32::new(1);
static WALK_STEP: AtomicU32 = AtomicU32::new(1);
static WAIT_TAILS: Mutex<WaitTails> = Mutex::new(WaitTails::new());
#[cfg(test)]
pub(super) static WAIT_TEST: Mutex<()> = Mutex::new(());

pub(super) fn speed() -> Setting {
    Setting::load(&SELECTED)
}

pub(super) fn step_setting(left: u8) {
    SELECTED.store(speed().changed(left).budget(), Ordering::Relaxed);
    CHANGED.store(true, Ordering::Relaxed);
}

pub(super) fn active_factor() -> u32 {
    // The shared camera hook only takes numeric speeds.
    Setting::load(&ACTIVE).camera_factor()
}

pub(super) fn finish_frame(base: usize) {
    PREVIOUS.store(WALKERS.swap(0, Ordering::Relaxed), Ordering::Relaxed);
    let stood = WALK_STOOD.swap(1, Ordering::Relaxed);
    let locked = read_word(base + geo::SCRIPT_LOCK).is_some_and(|lock| lock != 0);
    WALK_STEP.store(if locked { stood } else { 1 }, Ordering::Relaxed);
    if let Ok(mut tails) = WAIT_TAILS.lock() {
        tails.finish_frame(locked);
    }
}

pub(super) fn tick(base: usize, enabled: bool) -> bool {
    let Ok(mut state) = STATE.lock() else {
        return false;
    };
    if matches!(*state, State::Unread) && enabled {
        *state = match start(base) {
            Ok(speed) => {
                SELECTED.store(speed.budget(), Ordering::Relaxed);
                log(format_args!("walk speed ready: factor={}", speed.value()));
                State::Ready { fast: false }
            }
            Err(error) => {
                log(format_args!("walk speed refused: {error}"));
                State::Refused
            }
        };
    }
    let removing = *state == State::Removing;
    let fast = match *state {
        State::Ready { fast } => fast,
        State::Removing => true,
        State::Unread | State::Refused => return false,
    };
    let speed = speed();
    if CHANGED.swap(false, Ordering::Relaxed) {
        match save(speed) {
            Ok(()) => log(format_args!("walk speed saved: factor={}", speed.value())),
            Err(error) => log(format_args!("walk speed save failed: {error}")),
        }
    }
    let want = !removing && enabled && speed != Setting::Timed(Speed::One);
    if want != fast {
        let sites = [SITES[0], SITES[1], SITES[2], WAIT_LOAD];
        let hooks = |hook| match hook {
            Hook::WalkStep => (player_step as *const ()).addr(),
            Hook::WalkEnemyStep => (enemy_step as *const ()).addr(),
            Hook::WalkWaitLoad => (load_wait as *const ()).addr(),
            _ => unreachable!("only Walk hooks belong to Walk"),
        };
        let result = geo::switch(&mut Code(base), base, &sites, &hooks, want);
        *state = state.after_switch(want, &result);
        match result {
            Ok(()) => {
                log(format_args!(
                    "walk speed sites: {}",
                    if want { "hooked" } else { "stock" }
                ));
            }
            Err(Switch::Broken(_)) => std::process::abort(),
            Err(error) => {
                ACTIVE.store(1, Ordering::Relaxed);
                if !removing {
                    log(format_args!("walk speed refused: {error:?}"));
                }
                return false;
            }
        }
    }
    ACTIVE.store(if want { speed.budget() } else { 1 }, Ordering::Relaxed);
    !removing && enabled
}

pub(super) fn removing() -> bool {
    STATE.lock().is_ok_and(|state| *state == State::Removing)
}

fn start(base: usize) -> Result<Setting, String> {
    let path = std::env::current_exe().and_then(std::fs::read);
    if !path.is_ok_and(|bytes| sha256::sha256(&bytes) == super::lab::EXE_HASH) {
        return Err("unexpected executable SHA-256".into());
    }
    for &(rva, stock) in NATIVE {
        let mut actual = vec![0; stock.len()];
        if !read_copy(base + rva, &mut actual) || actual != stock {
            return Err(format!("unexpected code at RVA {rva:#x}"));
        }
    }
    let path = folder().map_err(|error| error.to_string())?.join(FILE);
    let mut text = String::new();
    let loaded = std::fs::File::open(path)
        .and_then(|file| file.take(geo::MAX_FILE + 1).read_to_string(&mut text))
        .map_err(|error| error.to_string())
        .and_then(|_| walk::parse_file(&text));
    Ok(loaded.unwrap_or_else(|error| {
        log(format_args!("walk speed file fallback: {error}; factor=2"));
        Setting::Timed(Speed::DEFAULT)
    }))
}

fn folder() -> std::io::Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(exe
        .parent()
        .ok_or_else(|| std::io::Error::other("the game has no folder"))?
        .join("mods"))
}

fn save(speed: Setting) -> std::io::Result<()> {
    let folder = folder()?;
    let staged = folder.join(format!("{FILE}.new"));
    std::fs::write(&staged, walk::file_text(speed))?;
    std::fs::rename(&staged, folder.join(FILE))
}

extern "fastcall" fn player_step(index: usize) -> usize {
    step(index, true)
}

extern "fastcall" fn enemy_step(index: usize) -> usize {
    step(index, false)
}

fn step(index: usize, player: bool) -> usize {
    let base = BASE.load(Ordering::Acquire);
    // SAFETY: the three guarded call sites pass the stock actor index in ECX.
    let stock: extern "fastcall" fn(usize) -> usize =
        unsafe { std::mem::transmute(base + STEPPER) };
    let speed = Setting::load(&ACTIVE);
    if speed == Setting::Timed(Speed::One) || index >= ACTOR_COUNT {
        return stock(index);
    }
    let actor = base + ACTORS + index * ACTOR_STRIDE;
    let bit = 1_u64 << index;
    let previous = PREVIOUS.load(Ordering::Relaxed);
    let present = WALKERS.load(Ordering::Relaxed) | previous;
    let left = read_u16(actor + INTERPOLATION);
    let credit = CARRY[index].swap(0, Ordering::Relaxed);
    if read_u16(actor + PATH) == 0 && (present & bit == 0 || left == 0) {
        return stock(index);
    }
    WALKERS.fetch_or(bit, Ordering::Relaxed);
    // These player and mode-5 cases check a tile encounter in the caller,
    // immediately after the stepper. Leave every tile boundary to that caller.
    let encounter = player
        && read_u8(base + MODE) == 5
        && read_u8(base + ENCOUNTER) != 0
        && read_u16(actor + MOVE_REACH).cast_signed() < 99;
    // Unspent time can cross the tile boundary, but its native encounter
    // check stays in the outer caller. The next tile may start only after
    // that caller has completed the boundary and retained this path index.
    let budget = if encounter && let Setting::Timed(factor) = speed {
        walk::encounter_budget(
            factor,
            previous & bit != 0,
            left,
            read_u16(actor + PATH_INDEX),
            credit,
        )
    } else {
        speed.budget()
    };
    let (result, stood) = walk::pace(
        budget,
        || stock(index),
        || {
            speed.pending(encounter, read_u16(actor + INTERPOLATION), || {
                read_u16(actor + PATH) != 0
            })
        },
        || advance(base, actor),
    );
    if encounter && speed != Setting::Teleport {
        let carry = walk::encounter_carry(
            budget,
            stood,
            read_u16(actor + INTERPOLATION),
            read_u16(actor + PATH),
            read_u16(actor + PATH_INDEX),
        );
        CARRY[index].store(carry, Ordering::Relaxed);
    }
    WALK_STOOD.fetch_max(stood, Ordering::Relaxed);
    super::geo::stood(stood);
    result
}

/// Apply the shared step and credit any piece that spilled over into a
/// following fixed Wait in this context. The current script PC already
/// points to that opcode while the old wait runs down.
pub(super) fn debit_wait(context: usize, left: u32, step: u32, locked: bool) -> u32 {
    let walk_step = if locked {
        WALK_STEP.load(Ordering::Relaxed)
    } else {
        1
    };
    let (left, tail) = walk::wait_debit(left, step, walk_step);
    if tail != 0
        && let Some(pc) = read_word(context + SCRIPT_PC)
    {
        remember_tail(context, pc, tail);
    }
    left
}

fn remember_tail(context: usize, pc: usize, steps: u32) {
    if steps != 0
        && read_u8(pc) == FIXED_WAIT
        && let Ok(mut tails) = WAIT_TAILS.lock()
    {
        tails.remember(context, pc, steps);
    }
}

extern "C" fn apply_wait_load(context: usize, next: usize, duration: u32) -> u32 {
    let base = BASE.load(Ordering::Acquire);
    if active_factor() == 1 || read_word(base + geo::SCRIPT_LOCK).is_none_or(|lock| lock == 0) {
        return duration;
    }
    // The fixed Wait consists of its opcode, reserved byte and u16 duration.
    let start = next.wrapping_sub(4);
    let tail = WAIT_TAILS
        .lock()
        .ok()
        .map_or(0, |mut tails| tails.take(context, start));
    let (duration, extra) = walk::wait_load(duration, WALK_STEP.load(Ordering::Relaxed), tail);
    remember_tail(context, next, extra);
    duration
}

/// The fixed Wait handler writes its countdown from ESI and next PC from
/// EAX into the context in ECX. All x87 values from the VM dispatch are
/// live across this hook.
#[unsafe(naked)]
unsafe extern "C" fn load_wait() {
    naked_asm!(
        "pushfd",
        "pushad",
        "mov ebx, esp",
        "sub esp, 544",
        "and esp, -16",
        "fxsave [esp]",
        "sub esp, 4",
        "push esi",
        "push eax",
        "push ecx",
        "call {apply}",
        "add esp, 16",
        "fxrstor [esp]",
        "mov esp, ebx",
        "mov ecx, [esp + 24]",
        "mov [ecx + 0x20], eax",
        "popad",
        "mov [ecx + 0x10], eax",
        "popfd",
        "ret",
        apply = sym apply_wait_load,
    );
}

fn advance(base: usize, actor: usize) -> bool {
    let (Some(x), Some(z)) = (read_word(actor + 0x154), read_word(actor + 0x15c)) else {
        return false;
    };
    let mut kind = [0];
    if !read_copy(actor + 0x270, &mut kind) {
        return false;
    }
    let delegated = if kind[0] == 0 {
        true
    } else {
        let Some(callback) = read_word(actor + 0x428) else {
            return false;
        };
        callback != 0
    };
    let mut tile = -1_i32;
    // SAFETY: the admitted terrain sampler takes ECX for its tile result and
    // two f32 stack words. The shim returns its x87 result unchanged.
    let height = unsafe { sample(base + TERRAIN, &raw mut tile, x, z) };
    if tile >= 0 {
        match walk::set_terrain(&mut Game(actor), 0, height.to_bits(), tile.to_le_bytes()[0]) {
            Ok(()) => {}
            Err(Switch::Broken(_)) => std::process::abort(),
            Err(_) => return false,
        }
    }
    if kind[0] == 0 {
        // SAFETY: the native ground step takes ECX and the two stock words
        // from RVA 0x6c822. It advances the position interpolator itself.
        let native: extern "fastcall" fn(usize, usize, usize, usize) =
            unsafe { std::mem::transmute(base + GROUND_TICK) };
        native(actor, 0, base + CAMERA, 0);
    } else {
        // SAFETY: the native movement tick takes the actor in ECX. The
        // alternate actor route uses it at 0xc156f, then again at 0x6d818
        // when the actor has no delegated renderer.
        let native: extern "fastcall" fn(usize) =
            unsafe { std::mem::transmute(base + POSITION_TICK) };
        native(actor);
        if !delegated {
            native(actor);
        }
    }
    if read_word(actor + 4).is_some_and(|pointer| pointer != 0) {
        // SAFETY: the live animation record is the actor's; native sprite
        // ticking at RVA 0xde9e0 consumes the same ECX.
        let native: extern "fastcall" fn(usize) =
            unsafe { std::mem::transmute(base + SPRITE_TICK) };
        native(actor);
    }
    true
}

/// The camera follow runs before the stepper. Use the preceding frame's
/// walkers, including the last tile's remaining interpolation steps.
pub(super) fn follow_factor(base: usize) -> u32 {
    let walkers = PREVIOUS.load(Ordering::Relaxed);
    let focus = read_word(base + CAMERA_ACTOR);
    if focus.is_some_and(|index| {
        (1..=ACTOR_COUNT).contains(&index) && walkers & (1_u64 << (index - 1)) != 0
    }) {
        active_factor()
    } else {
        1
    }
}

#[unsafe(naked)]
unsafe extern "C" fn sample(_at: usize, _tile: *mut i32, _x: usize, _z: usize) -> f32 {
    naked_asm!(
        "mov eax, [esp + 4]",
        "mov ecx, [esp + 8]",
        "push dword ptr [esp + 16]",
        "push dword ptr [esp + 16]",
        "call eax",
        "add esp, 8",
        "ret",
    );
}

fn read_u16(address: usize) -> u16 {
    let mut bytes = [0; 2];
    read_copy(address, &mut bytes);
    u16::from_le_bytes(bytes)
}

fn read_u8(address: usize) -> u8 {
    let mut bytes = [0];
    read_copy(address, &mut bytes);
    bytes[0]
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
    unsafe extern "C" fn probe(
        _context: *mut u32,
        _next: usize,
        _duration: u32,
        _registers: *mut u32,
    ) {
        naked_asm!(
            "push ebx",
            "push esi",
            "mov ebx, esp",
            "mov ecx, [esp + 12]",
            "mov eax, [esp + 16]",
            "mov esi, [esp + 20]",
            "mov edx, 0x9abcdef0",
            "stc",
            "call {stub}",
            "pushfd",
            "push eax",
            "mov eax, [esp + 32]",
            "mov [eax], ecx",
            "mov [eax + 4], edx",
            "mov [eax + 8], esi",
            "lea ecx, [esp + 8]",
            "sub ecx, ebx",
            "mov [eax + 12], ecx",
            "pop edx",
            "mov [eax + 16], edx",
            "pop edx",
            "mov [eax + 20], edx",
            "pop esi",
            "pop ebx",
            "ret",
            stub = sym load_wait,
        );
    }

    #[test]
    fn the_wait_load_stub_preserves_native_state_and_carries_only_the_matching_tail() {
        let _serial = WAIT_TEST.lock().unwrap();
        let lock = 1_u32;
        let program: [u8; 8] = [1, 0, 120, 0, 1, 0, 1, 0];
        let start = program.as_ptr().addr();
        let next = start + 4;
        let mut context = [0xa5a5_a5a5_u32; 12];
        let mut registers = [0; 6];
        let pointer = context.as_mut_ptr().addr();
        let old_base = BASE.swap(
            (&raw const lock).addr() - geo::SCRIPT_LOCK,
            Ordering::AcqRel,
        );
        for (factor, steps, credited_pc, duration, expected) in [
            (1, 1, start, 120, 120),
            (4, 4, next, 120, 117),
            (4, 4, start, 2, 0),
        ] {
            ACTIVE.store(factor, Ordering::Relaxed);
            WALK_STEP.store(steps, Ordering::Relaxed);
            WAIT_TAILS.lock().unwrap().remember(pointer, credited_pc, 3);
            // SAFETY: the probe supplies the native register inputs and
            // writable storage for both context fields and six observations.
            unsafe { probe(context.as_mut_ptr(), next, duration, registers.as_mut_ptr()) };
            assert_eq!(context[4], u32::try_from(next).unwrap());
            assert_eq!(context[8], expected);
            assert_eq!(
                &registers[..5],
                &[
                    u32::try_from(pointer).unwrap(),
                    0x9abc_def0,
                    duration,
                    0,
                    u32::try_from(next).unwrap()
                ]
            );
            assert_eq!(registers[5] & 1, 1, "the native stores preserve carry");
            assert!(
                context
                    .iter()
                    .enumerate()
                    .all(|(index, word)| { matches!(index, 4 | 8) || *word == 0xa5a5_a5a5 })
            );
        }
        assert_eq!(WAIT_TAILS.lock().unwrap().take(pointer, next), 4);
        let unlocked = 0_u32;
        for at in [(&raw const unlocked).addr(), usize::MAX - 1] {
            BASE.store(at - geo::SCRIPT_LOCK, Ordering::Release);
            WAIT_TAILS.lock().unwrap().remember(pointer, start, 3);
            assert_eq!(apply_wait_load(pointer, next, 120), 120);
            assert_eq!(WAIT_TAILS.lock().unwrap().take(pointer, start), 3);
        }
        WALK_STEP.store(1, Ordering::Relaxed);
        ACTIVE.store(1, Ordering::Relaxed);
        BASE.store(old_base, Ordering::Release);
    }
}
