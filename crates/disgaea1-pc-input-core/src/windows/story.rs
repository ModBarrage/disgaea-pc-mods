//! Cutscenes on the admitted game thread. The menu hook precedes the two
//! scheduler buckets; the clock hook follows both buckets, TALK and `ScreenFade`.
//! Only the final limiter and buffer swap see the story's per-pass hide
//! latch, so a hidden main-loop pass still builds maps, renders and cleans
//! up GL. The update hook runs many extra logic passes between two of those.

use super::battle::call;
use super::geo::Code;
use super::menu::{BOX, ROW, TEXT_COLOUR, game_call};
use super::{BASE, read_copy, read_word};
use crate::geo::{Switch, switch_bytes};
use crate::story::{Frame, Progress, Scene, Skip, credit};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

pub(super) const TALK: usize = 0x31_b510;
const EVENT: usize = 0x1000;
const CLOCK: usize = 0x3_cdf0;
const LIMITER: usize = 0x2_03f0;
const DISPATCH: usize = 0x3_ccc0;
const MODEL: usize = 0xe_13a0;
/// The longest run of extra passes between two passes of the main loop,
/// which pumps window messages and polls input.
const RUN: Duration = Duration::from_millis(100);
static SUPPRESS: AtomicBool = AtomicBool::new(false);
// The pass in progress goes without its animated models.
static BARE: AtomicBool = AtomicBool::new(false);
// The input words are those of a poll no pass has looked at yet.
static POLLED: AtomicBool = AtomicBool::new(true);
static STOCK_MODEL: AtomicUsize = AtomicUsize::new(0);
static ENTER: AtomicUsize = AtomicUsize::new(0);
static SHADE: AtomicUsize = AtomicUsize::new(0);
static PAINTED: AtomicUsize = AtomicUsize::new(0);
static SUBMITTED: AtomicUsize = AtomicUsize::new(0);
static DRAWN: AtomicUsize = AtomicUsize::new(0);
static STATE: Mutex<Option<Runtime>> = Mutex::new(None);
static REFUSED: AtomicBool = AtomicBool::new(false);

struct Runtime {
    start: Instant,
    skip: Skip,
    enabled: bool,
    pad: bool,
    consume: bool,
    down: Option<bool>,
    label: [u8; 32],
    hidden: Option<Hidden>,
    muted: Option<Listener>,
}

struct Hidden {
    graphics: usize,
}

// The game's channel master is not a final mute: sub_35880 can apply a
// pending ramp to the source afterward. The OpenAL 1.1 listener gain is
// downstream of every source. Leave the game's own masters and fades alone.
struct Listener {
    current: unsafe extern "C" fn() -> usize,
    get: unsafe extern "C" fn(i32, *mut f32),
    set: unsafe extern "C" fn(i32, f32),
    context: usize,
    saved: f32,
}

impl Listener {
    const GAIN: i32 = 0x100a;

    fn open(base: usize) -> Option<Self> {
        let name: Vec<_> = "OpenAL32.dll\0".encode_utf16().collect();
        // SAFETY: the name is terminated. Use only the loaded game import,
        // never load a second provider or create an audio context.
        let module = unsafe { super::GetModuleHandleW(name.as_ptr()) };
        if module.is_null() {
            return None;
        }
        let find = |symbol: &std::ffi::CStr| {
            // SAFETY: game import and terminated export name.
            let p = unsafe { super::GetProcAddress(module, symbol.as_ptr()) };
            (!p.is_null()).then_some(p)
        };
        if read_word(base + 0x12_8360)? != find(c"alSourcef")?.addr() {
            return None;
        }
        // SAFETY: al.h and alc.h declare these three named exports cdecl,
        // with ALenum = int, ALfloat = float and a pointer-sized ALCcontext*.
        let mut listener = unsafe {
            Self {
                current: std::mem::transmute::<*const _, unsafe extern "C" fn() -> usize>(find(
                    c"alcGetCurrentContext",
                )?),
                get: std::mem::transmute::<*const _, unsafe extern "C" fn(i32, *mut f32)>(find(
                    c"alGetListenerf",
                )?),
                set: std::mem::transmute::<*const _, unsafe extern "C" fn(i32, f32)>(find(
                    c"alListenerf",
                )?),
                context: 0,
                saved: 0.0,
            }
        };
        // SAFETY: resolved above; this is the renderer's game thread.
        listener.context = unsafe { (listener.current)() };
        listener.saved = listener.gain()?;
        Some(listener)
    }

    fn gain(&self) -> Option<f32> {
        let mut value = f32::NAN;
        // SAFETY: use the original context only, and one writable ALfloat.
        unsafe {
            if self.context == 0 || (self.current)() != self.context {
                return None;
            }
            (self.get)(Self::GAIN, &raw mut value);
        }
        (value.is_finite() && value >= 0.0).then_some(value)
    }

    fn apply(&self, gain: f32) -> bool {
        let Some(previous) = self.gain() else {
            return false;
        };
        if previous.to_bits() != gain.to_bits() {
            // SAFETY: same game-thread context just checked. Only zero or
            // its own verified original, nonnegative finite gain is written.
            unsafe { (self.set)(Self::GAIN, gain) };
        }
        self.gain().is_some_and(|v| v.to_bits() == gain.to_bits())
    }
}

fn word(bytes: &[u8], at: usize) -> usize {
    usize::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn byte(at: usize) -> Option<u8> {
    let mut b = [0];
    read_copy(at, &mut b).then_some(b[0])
}

// The registry also contains background jobs and scripted combat actions.
// Only live, unpaused, non-action foreground tasks can identify boot or
// witness an advancing foreground script countdown.
fn task(base: usize, boot: bool) -> Option<(usize, usize, usize)> {
    let mut registry = [0; 1024];
    if !read_copy(base + TALK + 0xac, &mut registry) {
        return None;
    }
    for i in 0..256 {
        let slot = word(&registry, i * 4);
        if slot == 0 {
            continue;
        }
        let offset = slot.checked_sub(base + 0x2c_fa70)?;
        if offset >= 1024 * 20 || offset % 20 != 0 {
            return None;
        }
        let mut record = [0; 16];
        if !read_copy(slot, &mut record) {
            return None;
        }
        if word(&record, 0) != base + 0xb_d800 || word(&record, 12) != 10 {
            continue;
        }
        let mut ctx = [0; 84];
        if !read_copy(word(&record, 4), &mut ctx) {
            return None;
        }
        let id = word(&ctx, 0x1c);
        if word(&ctx, 0x38) == i && word(&ctx, 0x50) == 0 && (!boot || matches!(id, 99 | 10050)) {
            return Some((id, word(&ctx, 0x10), word(&ctx, 0x20)));
        }
    }
    Some((0, 0, 0))
}

fn sample(base: usize, progress: bool) -> Option<(Scene, Progress)> {
    let mut vm = [0; 48];
    if !read_copy(base + TALK + 0x38, &mut vm) {
        return None;
    }
    let mut s = Scene {
        phase: read_word(base + 0x27_729c)?,
        menu: read_word(base + 0x2b_7598)?,
        key: word(&vm, 8),
        location: word(&vm, 12),
        selector: word(&vm, 16),
        matched: word(&vm, 20),
        active: word(&vm, 24),
        wait: vm[44],
        ..Scene::default()
    };
    let mut p = [word(&vm, 40), word(&vm, 32), 0, 0];
    if s.active == 1 {
        let headers = word(&vm, 4);
        let count = word(&vm, 0);
        let code = word(&vm, 36);
        // The native initializer at 0xc0d3c..0xc0d4d derives both pointers
        // from this same count. Refuse a torn or inconsistent sample.
        if headers.checked_add(count.checked_mul(32)?)? != code {
            return None;
        }
        s.locate(count, p[0].checked_sub(code)?, |at| {
            read_word(headers.checked_add(at)?)
        })?;
    } else if s.phase == 101 {
        s.title = read_word(base + 0x4a_bd0c)?;
    }
    let boot = s.active == 0 && matches!(s.title, 10 | 40);
    if (boot || (progress && s.active == 1)) && read_word(base + 0x31_fd34)? != 0 {
        (s.script, p[2], p[3]) = task(base, boot)?;
    }
    Some((s, p))
}

// This is the game's already-mapped real input, before sub_8c480 takes its
// snapshot and substitutes the script queue. Drain only the owned event bit
// through release, including a held button on the first playable pass.
pub(super) fn before_update(base: usize) {
    // An extra pass without a poll still has the words drained below. A
    // second look would take the cleared bit for a release.
    if !POLLED.load(Ordering::Relaxed) {
        return;
    }
    let Ok(mut state) = STATE.lock() else {
        return;
    };
    let Some(r) = state.as_mut() else {
        return;
    };
    if r.enabled || r.consume {
        let buttons = read_word(base + 0x37_8d64);
        r.down = buttons.map(|b| b & EVENT != 0);
        if r.down == Some(false) {
            r.consume = false;
        } else if r.enabled
            && r.down == Some(true)
            && r.skip.can_press(DRAWN.load(Ordering::Relaxed) == 9)
        {
            // Reserve before the real snapshot; tick rechecks ownership after
            // the VM. A different owner cannot lend this edge to a new prompt.
            if sample(base, false).is_some_and(|(s, _)| s.narrative()) {
                r.consume = true;
            } else {
                r.skip.reset();
            }
        }
        if r.consume
            && let Some(b) = buttons
            && b & EVENT != 0
        {
            let [low, high, ..] = (b & !EVENT).to_le_bytes();
            // SAFETY: the game's mapped input words, the first just read.
            unsafe {
                poke(base + 0x37_8d64, [low, high]);
                poke(base + 0x37_8da4, 0_u8);
            }
        }
    }
    // The shared battle sites can already be out after the last option
    // turned off. This permanent menu hook still sees every release and can
    // retry the original listener when its context becomes current again.
    if !r.enabled {
        disable(base, &mut state);
    }
}

fn disable(base: usize, state: &mut Option<Runtime>) {
    let Some(r) = state.as_mut() else { return };
    r.restore();
    r.skip.reset();
    if !r.consume && r.hidden.is_none() && r.muted.is_none() && !REFUSED.load(Ordering::Acquire) {
        if install(base, false) {
            *state = None;
        } else {
            REFUSED.store(true, Ordering::Release);
        }
    }
}

pub(super) fn sync(base: usize, enabled: bool, pad: bool) -> bool {
    let Ok(mut state) = STATE.lock() else {
        return false;
    };
    if state.is_none() && enabled && !REFUSED.load(Ordering::Acquire) {
        if !install(base, true) {
            REFUSED.store(true, Ordering::Release);
            return false;
        }
        *state = Some(Runtime {
            start: Instant::now(),
            skip: Skip::default(),
            enabled: true,
            pad,
            consume: false,
            down: None,
            label: [0; 32],
            hidden: None,
            muted: None,
        });
    }
    let Some(r) = state.as_mut() else {
        return false;
    };
    r.pad = pad;
    r.enabled = enabled && !REFUSED.load(Ordering::Acquire);
    if !r.enabled {
        disable(base, &mut state);
        return false;
    }
    SUPPRESS.load(Ordering::Acquire)
        || (!r.cleaning_up() && sample(base, false).is_some_and(|(s, _)| s.narrative()))
}

// All four one-shot call sites add 12 to ESP themselves; the three stream
// routines return with plain RET. Forward with the original registers and
// stack intact, including each caller's distinct register convention.
macro_rules! audio {
    ($stub:ident, $target:ident) => {
        static $target:AtomicUsize=AtomicUsize::new(0);
        #[unsafe(naked)]
        unsafe extern "C" fn $stub() {
            core::arch::naked_asm!(
                "cmp byte ptr [{suppress}], 0", "jne 2f", "jmp dword ptr [{target}]", "2:","ret",
                suppress=sym SUPPRESS,target=sym $target,
            )
        }
    };
}
audio!(one_shot, ONE_SHOT);
audio!(play, PLAY);
audio!(play_alt, PLAY_ALT);
// Both VMs keep their native prepare calls. 1051c2 passes zero as the
// fourth argument to 110840; 110948 skips playback and 1109f3 marks the
// actual resource ready. An interrupted skip can therefore resume between
// prepare and play without inventing readiness or losing the new cue.

// Only the three direct Enter queries below. ESI identifies the executing
// context. Preserve the original registers for forwarding; each caller
// tests AL immediately. No synthetic input is ever written to game memory.
macro_rules! enter_query {
    ($stub:ident, $check:ident) => {
        #[unsafe(naked)]
        unsafe extern "C" fn $stub() {
            core::arch::naked_asm!("cmp byte ptr [{suppress}], 0", "je 2f", "pushad", "push esi", "call {check}",
                "add esp,4", "test al,al", "popad", "je 2f", "mov al,1", "ret", "2:", "jmp dword ptr [{enter}]",
                suppress=sym SUPPRESS, check=sym $check,enter=sym ENTER,
            )
        }
    };
}
enter_query!(ending, ending_wait);
enter_query!(dialogue, dialogue_wait);

extern "C" fn ending_wait(ctx: usize) -> bool {
    let mut bytes = [0; 84];
    read_copy(ctx, &mut bytes)
        && word(&bytes, 0x18) == 1
        && word(&bytes, 0x50) == 0
        && credit(word(&bytes, 0x1c))
        && sample(BASE.load(Ordering::Acquire), false).is_some_and(|(s, _)| s.narrative())
}

// GotoTalk can re-enter the VM immediately. Check the selection at the
// actual wait 1/2 branch, after native box motion, voice and real input.
extern "C" fn dialogue_wait(ctx: usize) -> bool {
    let base = BASE.load(Ordering::Acquire);
    ctx == base + TALK
        && sample(base, false).is_some_and(|(s, _)| s.narrative() && matches!(s.wait, 1 | 2))
}

fn install(base: usize, on: bool) -> bool {
    PLAY.store(base + 0x10_51f0, Ordering::Release);
    PLAY_ALT.store(base + 0x10_5250, Ordering::Release);
    ONE_SHOT.store(base + 0x11_0590, Ordering::Release);
    ENTER.store(base + 0x10_f7c0, Ordering::Release);
    STOCK_MODEL.store(base + MODEL, Ordering::Release);
    match switch_bytes(&mut Code(base), &plan(base, on)) {
        Ok(()) => true,
        Err(Switch::Broken(_)) => std::process::abort(),
        Err(err) => {
            super::note(format_args!("cutscene presentation refused: {err:?}"));
            false
        }
    }
}

fn plan(base: usize, on: bool) -> [(usize, Vec<u8>, Vec<u8>); 15] {
    let sites = [
        (0x10_8bec, DISPATCH, update as *const ()),
        (0x7_8d2a, MODEL, model as *const ()),
        (0xa_5145, MODEL, model as *const ()),
        (0x3_cd37, CLOCK, after as *const ()),
        (0x10_8ee5, LIMITER, present as *const ()),
        (0xb_fb01, 0x10_f7c0, dialogue as *const ()),
        (0xb_fb88, 0x10_f7c0, dialogue as *const ()),
        (0xb_648f, 0x10_f7c0, ending as *const ()),
        (0xd_de40, 0x11_0590, one_shot as *const ()),
        (0xd_e176, 0x11_0590, one_shot as *const ()),
        (0xd_e1cc, 0x11_0590, one_shot as *const ()),
        (0xd_e219, 0x11_0590, one_shot as *const ()),
        (0xb_82bc, 0x10_51f0, play as *const ()),
        (0xb_82ff, 0x10_5250, play_alt as *const ()),
        (0xb_fad5, 0x10_5250, play_alt as *const ()),
    ];
    sites.map(|(site, stock, hook)| {
        let a = call(base + site, base + stock);
        let b = call(base + site, hook.addr());
        if on { (site, a, b) } else { (site, b, a) }
    })
}

// 0x108bec calls DispatchFrameUpdate for the pass that is rendered and
// presented. The engine has its own way to run logic faster than it draws:
// catch-up passes in front of that one (0x108a24..0x108a89). While the story
// is hidden this hook does the same, many times over, then lets the stock
// render and limiter code follow the last pass.
extern "C" fn update() {
    let base = BASE.load(Ordering::Acquire);
    BARE.store(false, Ordering::Release);
    // SAFETY: the stock no-argument target of this call site.
    unsafe { native(base + DISPATCH, 0, 0) };
    let end = Instant::now() + RUN;
    let mut poll = true;
    while SUPPRESS.load(Ordering::Acquire) && Instant::now() < end {
        // SAFETY: this is the main loop's update call site.
        if !unsafe { can_repeat(base) } {
            break;
        }
        // SAFETY: as above, and it may.
        unsafe { extra_pass(base, poll) };
        poll = false;
    }
    POLLED.store(true, Ordering::Relaxed);
}

/// A field of a structure the main loop itself reads on every pass.
///
/// # Safety
/// `at` is such a field, of type `T`, on the game's main thread.
unsafe fn peek<T: Copy>(at: usize) -> T {
    // SAFETY: the caller's promise.
    unsafe { core::ptr::with_exposed_provenance::<T>(at).read_volatile() }
}

/// As `peek`, for a field the game writes. `WriteProcessMemory` took about a
/// millisecond a call here, a third of a hidden frame.
///
/// # Safety
/// As `peek`, and the field is writable.
unsafe fn poke<T: Copy>(at: usize, value: T) {
    // SAFETY: the caller's promise.
    unsafe { core::ptr::with_exposed_provenance_mut::<T>(at).write_volatile(value) };
}

static LEVEL: AtomicUsize = AtomicUsize::new(0);

// menu::game_call holds one return level, and a pass reaches our own hooks,
// which use it. These two hold another; an extra pass never contains one.
// Not every procedure here keeps ESI, so all registers and the stack pointer
// come back whatever the callee does, with or without the stack word it takes.
#[unsafe(naked)]
unsafe extern "C" fn native(_target: usize, _ecx: usize, _word: usize) {
    core::arch::naked_asm!(
        "pushad",
        "mov dword ptr [{level}], esp",
        "mov eax, dword ptr [esp + 36]",
        "mov ecx, dword ptr [esp + 40]",
        "push dword ptr [esp + 44]",
        "call eax",
        "mov esp, dword ptr [{level}]",
        "popad",
        "ret",
        level = sym LEVEL,
    )
}

// DispatchFrameUpdate from 0x3ccc7, past its Steam callback call: the "push
// esi" of its first instruction, then its body, which ends "pop esi; ret".
#[unsafe(naked)]
unsafe extern "C" fn dispatch(_body: usize) {
    core::arch::naked_asm!(
        "pushad",
        "mov dword ptr [{level}], esp",
        "mov eax, dword ptr [esp + 36]",
        "call 2f",
        "mov esp, dword ptr [{level}]",
        "popad",
        "ret",
        "2:",
        "push esi",
        "jmp eax",
        level = sym LEVEL,
    )
}

/// Whether another pass may run before the main loop goes on: the game has
/// started up (0x108be2; `sub_3cda0` sets that byte once), nothing waits in
/// the texture queue that the main loop empties after the update (0x108dd3),
/// and no presentation bypass other than ours is up.
///
/// # Safety
/// Called from the update call site of the main loop.
unsafe fn can_repeat(base: usize) -> bool {
    // SAFETY: the main loop has dereferenced each of these on this pass.
    unsafe {
        let started: usize = peek(base + 0x1d_7c38);
        let queue: usize = peek(base + 0x1b_b028);
        let graphics: usize = peek(base + 0x1b_ae70);
        peek::<u8>(started) != 0
            && peek::<usize>(queue + 0xc_207c) == peek::<usize>(queue + 0xc_2080)
            && peek::<u8>(graphics + 0x19) != 0
            && peek::<u16>(graphics + 0x58) == 0
            && peek::<u8>(graphics + 0x60) == 0
    }
}

/// The rest of the main loop's work between two updates, then an update.
/// Left out, as the engine's own catch-up pass leaves them out, are window
/// messages, frame start (`sub_201d0`), the camera's interpolation for
/// display and its GL matrices, and the ageing of texture slots, which only
/// rendering fills. Also left out are Steam's callbacks (they run on
/// the main loop's own passes) and, after the first, the input poll: the
/// first clears the press edges, and the words then stay as they are.
///
/// # Safety
/// As `can_repeat`, which has just answered true.
unsafe fn extra_pass(base: usize, poll: bool) {
    // SAFETY: the procedures and arguments of the main loop in its order:
    // 0x108bf1, 0x108940..0x108980, 0x108a26, 0x108bc1..0x108bdd, 0x108bec.
    unsafe {
        native(base + 0x3_c8e0, 0, 0);
        let files: usize = peek(base + 0x1b_ae4c);
        // GetCurrentThread's constant, compared as at 0x108a50.
        let main = peek::<usize>(files + 0xb_ee2c) == usize::MAX - 1;
        native(base + 0x1_ab70, files, main.into());
        for file in (0..512).map(|i| files + i * 0x350) {
            if peek::<u8>(file + 4) != 0 {
                native(base + 0x1_6d70, file, 0);
            }
        }
        native(base + 0x3_2fc0, 0, 0);
        native(base + 0x3_4580, 0, 0);
        if poll {
            native(base + 0x10_ffe0, 0, 1);
        }
        POLLED.store(poll, Ordering::Relaxed);
        // The vertex arena is one megabyte a pass: take the other half and
        // empty it, or a few hundred passes run past its end.
        let renderer: usize = peek(base + 0x1b_b02c);
        let half: u32 = peek(renderer + 0x7_6040);
        poke(renderer + 0x7_6040, u32::from(half == 0));
        native(base + 0x2_5cc0, renderer, 0);
        native(base + 0x3_c450, 0, 0);
        BARE.store(true, Ordering::Release);
        dispatch(base + 0x3_ccc7);
    }
}

// The animated-model draw takes about half of a hidden pass. It computes
// transforms and submits geometry; the only state it carries from one pass to
// the next is how far a scrolling texture has moved. Its two calls here are
// outside every GL list the game compiles, so none is cached empty.
#[unsafe(naked)]
unsafe extern "C" fn model() {
    core::arch::naked_asm!(
        "cmp byte ptr [{bare}], 0",
        "jne 2f",
        "jmp dword ptr [{stock}]",
        "2:",
        "ret 0x20",
        bare = sym BARE,
        stock = sym STOCK_MODEL,
    )
}

extern "C" fn after() {
    let base = BASE.load(Ordering::Acquire);
    // SAFETY: 0x3cd37 is the admitted no-argument clock update; the next
    // instruction calls the draw-list builder, not an EAX consumer.
    unsafe { game_call(base + CLOCK, 0, 0, &[]) };
    PAINTED.store(0, Ordering::Relaxed);
    SUBMITTED.store(0, Ordering::Relaxed);
    if let Ok(mut state) = STATE.lock()
        && let Some(r) = state.as_mut()
        && r.enabled
    {
        r.tick(base);
    }
}

// sub_f02e0 opens a GL list at 0xf0e33 and submits geometry via 0xf0f08
// and 0xf0f2d. G+58 would latch G+59 before that work, so both 0x26557
// and 0x26376 would reject it and cache an empty floor. Even a latch after
// the draw-list walk would skip native material rendering and the GL reset.
// Wait until both renderer paths converge after 0x108edf. Frame start
// (sub_201d0) resets the latch from the untouched request on the next pass.
extern "C" fn present() {
    let base = BASE.load(Ordering::Acquire);
    finish_frame(base, || {
        // SAFETY: 0x108ee5 calls the no-argument limiter; 0x203fe tests
        // G+59 before the wait and swap. The caller discards the result.
        unsafe { game_call(base + LIMITER, 0, 0, &[]) };
    });
}

/// Keep this pass from waiting and from reaching the screen.
fn latch(graphics: usize) -> bool {
    byte(graphics + 0x59).is_some() && {
        // SAFETY: the readable latch of the game's graphics object, which
        // sub_201d0 writes at the start of every pass.
        unsafe { poke(graphics + 0x59, 1_u8) };
        true
    }
}

fn finish_frame(base: usize, limiter: impl FnOnce()) {
    if SUPPRESS.load(Ordering::Acquire)
        && let Ok(mut state) = STATE.lock()
        && let Some(r) = state.as_mut()
        && let Some(h) = &r.hidden
        && !h.hide_present(base)
    {
        r.skip.reset();
        r.restore();
    }
    // Control came back in an extra pass, which has no models to show. The
    // next pass is the first with the player's input and the first presented.
    // The mark ends with the frame it belongs to.
    if BARE.swap(false, Ordering::AcqRel)
        && let Some(graphics) = read_word(base + 0x1b_ae70)
    {
        latch(graphics);
    }
    // 108e88 selects either the shared renderer hook or a direct full
    // submit at 108ead. Both reach this site; 26786..267a1 rejects an
    // inactive renderer or either bypass. The limiter tests both again.
    let submitted = SUBMITTED.swap(0, Ordering::Relaxed);
    let painted = PAINTED.swap(0, Ordering::Relaxed);
    let marker = if painted != 0 && byte(base + 0x48_9a23) == Some(0) {
        painted
    } else {
        submitted
    };
    let eligible = marker != 0
        && read_word(base + 0x1b_ae70).is_some_and(|g| {
            g != 0
                && g.checked_add(0x60).is_some()
                && byte(g + 0x19).is_some_and(|active| active != 0)
                && byte(g + 0x59) == Some(0)
                && byte(g + 0x60) == Some(0)
        });
    limiter();
    DRAWN.store(if eligible { marker } else { 0 }, Ordering::Relaxed);
}

pub(super) fn rendered() {
    SUBMITTED.store(PAINTED.swap(0, Ordering::Relaxed), Ordering::Relaxed);
}

// The quad's depth and sort key are distinct from its callback priority.
const FADE_Z: usize = 0xff78;

fn fade_colour(shade: usize) -> [u8; 4] {
    [0, 0, 0, u8::try_from(shade * 32).unwrap_or(255)]
}

extern "C" fn overlay() {
    let base = BASE.load(Ordering::Acquire);
    let shade = SHADE.load(Ordering::Relaxed);
    let rgba = fade_colour(shade);
    // SAFETY: identical draw and flush conventions to the admitted native
    // fade callback at 0xcf6e0. The rectangle consumes its RGBA synchronously.
    unsafe {
        game_call(
            base + 0xf_7ba0,
            0,
            0,
            &[FADE_Z, 0, 272, rgba.as_ptr().addr(), FADE_Z],
        );
        game_call(base + 0xf_e920, 0, 0, &[]);
    }
    PAINTED.store(shade, Ordering::Relaxed);
}

fn fade(base: usize, n: u8) {
    SHADE.store(n.into(), Ordering::Relaxed);
    // SAFETY: 0xcf826 queues a no-argument callback in ECX, layer in EDX,
    // argument zero on stack. Above the native fade and dialogue layers.
    unsafe { game_call(base + 0xf_e820, (overlay as *const ()).addr(), 0xd055, &[0]) };
}

impl Runtime {
    fn cleaning_up(&self) -> bool {
        self.muted.is_some() && !self.skip.skipping()
    }

    fn tick(&mut self, base: usize) {
        if self.cleaning_up() {
            self.skip.reset();
            self.restore();
            return;
        }
        let Some((scene, p)) = sample(base, self.hidden.is_some()) else {
            self.skip.reset();
            self.restore();
            return;
        };
        let drawn = match DRAWN.swap(0, Ordering::Relaxed) {
            level @ 1..=8 => Frame::Fade(level.to_le_bytes()[0]),
            9 => Frame::Prompt,
            _ => Frame::Idle,
        };
        let owner = scene.narrative();
        let frame = self
            .skip
            .step(owner, self.down, drawn, p, self.start.elapsed());
        if owner && matches!(frame, Frame::Fade(_) | Frame::Resolve) {
            // Start at the accepted edge, before black: audio already mixed
            // into the device buffer needs time to leave during the fade.
            if frame == Frame::Fade(1) && self.muted.is_none() {
                self.muted = Listener::open(base);
            }
            if !self.muted.as_ref().is_some_and(|m| m.apply(0.0)) {
                self.skip.reset();
                self.restore();
                super::note(format_args!("cutscene listener mute unavailable"));
                return;
            }
        } else {
            self.restore();
        }
        match frame {
            Frame::Idle => (),
            Frame::Prompt => self.prompt(base, scene),
            Frame::Fade(n) => {
                if scene.wait != 3
                    && !matches!(scene.phase, 110 | 111)
                    && !matches!(scene.matched, 308 | 508)
                {
                    fade(base, n);
                }
            }
            Frame::Resolve => {
                if self.hidden.is_none() {
                    self.hidden = Hidden::begin(base);
                    if self.hidden.is_none() {
                        self.skip.reset();
                        self.restore();
                    }
                }
            }
        }
    }

    fn restore(&mut self) {
        if let Some(listener) = &self.muted
            && listener.apply(listener.saved)
        {
            self.muted = None;
        }
        if self.hidden.take().is_some() {
            // Frame start replaces the late latch. The VM owns both the
            // prepared resource and its status, even during listener retries.
            SUPPRESS.store(false, Ordering::Release);
        }
    }

    fn prompt(&mut self, base: usize, scene: Scene) {
        let binding = byte(base + if self.pad { 0x30_1cb8 } else { 0x30_1ca2 });
        let language = read_word(base + 0x1d_7c40)
            .filter(|&p| p != 0)
            .and_then(|p| read_word(p.checked_add(0x30)?));
        let Some((binding, language)) = binding.zip(language) else {
            self.skip.reset();
            return;
        };
        self.label = crate::story::label(self.pad, binding);
        let drew = draw_prompt(base, scene, &self.label, language, |target, x, y, stack| {
            // SAFETY: same admitted measurement and drawing calls as dd2c0;
            // the terminated label lives in state through rendering.
            unsafe { game_call(target, x, y, stack) }
        });
        if drew {
            PAINTED.store(9, Ordering::Relaxed);
        } else {
            self.skip.reset();
        }
    }
}

fn draw_prompt(
    base: usize,
    scene: Scene,
    label: &[u8; 32],
    language: usize,
    mut draw: impl FnMut(usize, usize, usize, &[usize]) -> usize,
) -> bool {
    // Use the native foreground pair (0x72437..0x724c5). The menu's
    // fill sits behind TALK portraits (0xbe6fe..0xbe727), unlike its text.
    const PROMPT_BOX_Z: usize = 0xd055;
    const PROMPT_TEXT_Z: usize = 0xd903;
    // dd338..dd36e selects the row's width routine by language, not UI
    // style. Use the same ECX label, EDX mode and three stack arguments.
    let (measure, mode) = if language <= 1 {
        (0xf_3930, 0)
    } else {
        (0xe_3870, 1)
    };
    let advance = draw(
        base + measure,
        label.as_ptr().addr(),
        mode,
        &[usize::MAX, 0, language],
    );
    let Some((x, y, width)) = scene.prompt_box(advance) else {
        return false;
    };
    let row = [
        width,
        PROMPT_TEXT_Z,
        base + TEXT_COLOUR,
        label.as_ptr().addr(),
        c"".as_ptr().addr(),
        0.85_f32.to_bits() as usize,
    ];
    draw(base + BOX, x, y, &[PROMPT_BOX_Z, width, 23, usize::MAX]);
    draw(base + ROW, x, y + 5, &row);
    true
}

// sub_34a90 puts one-shots in the list rooted at manager+0xc460.
// Music and dialogue (sub_34910) use a separate root at +0xc1e0. Check
// the whole list against the 32 slots initialized by sub_343d0 before
// stopping even one voice. The manager owns links and releases; its next
// sub_34580 pass will collect stopped voices normally.
fn one_shots(manager: usize) -> Option<Vec<usize>> {
    if manager == 0 {
        return None;
    }
    let mut previous = manager.checked_add(0xc460)?;
    let mut current = read_word(previous.checked_add(0x278)?)?;
    let mut voices = Vec::new();
    while current != 0 {
        let offset = current.checked_sub(manager + 8)?;
        if offset >= 32 * 0x280
            || offset % 0x280 != 0
            || voices.len() == 32
            || read_word(current + 0x27c)? != previous
        {
            return None;
        }
        voices.push(current);
        previous = current;
        current = read_word(current + 0x278)?;
    }
    Some(voices)
}

impl Hidden {
    fn admit(base: usize) -> Option<Self> {
        let graphics =
            read_word(base + 0x1b_ae70).filter(|&g| g != 0 && g.checked_add(0x59).is_some())?;
        let mut flags = [0; 2];
        if !read_copy(graphics + 0x58, &mut flags) || flags != [0, 0] {
            return None;
        }
        Some(Self { graphics })
    }

    fn hide_present(&self, base: usize) -> bool {
        read_word(base + 0x1b_ae70) == Some(self.graphics)
            && byte(self.graphics + 0x58) == Some(0)
            && latch(self.graphics)
    }

    fn begin(base: usize) -> Option<Self> {
        let hidden = Self::admit(base)?;
        let voices = one_shots(read_word(base + 0x1c_fbe4)?)?;
        // SAFETY: as at 0x110aec, sub_35720 takes a voice in ECX and no
        // stack arguments. It cancels pending loads (+94/+95) as well as
        // active plays. Do not release references or stop the music channel.
        // 0xb649c stops channel one in ECX.
        unsafe {
            for voice in voices {
                game_call(base + 0x3_5720, voice, 0, &[]);
            }
            game_call(base + 0x11_0ad0, 1, 0, &[]);
        }
        SUPPRESS.store(true, Ordering::Release);
        Some(hidden)
    }
}

/// The option on, with no story skipped yet, or off, for a test without the
/// game's code to patch.
#[cfg(test)]
pub(super) fn watch(on: bool) {
    *STATE.lock().unwrap() = on.then(|| Runtime {
        start: Instant::now(),
        skip: Skip::default(),
        enabled: true,
        pad: false,
        consume: false,
        down: None,
        label: [0; 32],
        hidden: None,
        muted: None,
    });
}

#[cfg(test)]
mod tests {
    use super::super::write_copy;
    use super::*;
    use core::arch::naked_asm;

    #[test]
    fn battle_and_room_keep_the_native_box_and_keycap_together() {
        let base = 0x40_0000;
        assert_eq!(FADE_Z, 0xff78);
        assert_eq!(fade_colour(8), [0, 0, 0, 255]);
        for (phase, top) in [(21, 8), (11, 48), (21, 8)] {
            let scene = Scene {
                phase,
                ..Scene::default()
            };
            for (pad, binding, language, advance, width) in [
                (false, b'I', 1, 44, 68),
                (true, 3, 1, 42, 68),
                (true, 0, 1, 48, 68),
                (false, 17, 1, 63, 74),
                (false, 255, 1, 75, 86),
                (false, 255, 0, 156, 167),
                (true, 3, 0, 79, 90),
                (true, 255, 2, 168, 179),
            ] {
                let label = crate::story::label(pad, binding);
                let mut calls = Vec::new();
                assert!(draw_prompt(
                    base,
                    scene,
                    &label,
                    language,
                    |target, x, y, args| {
                        if target != base + BOX && target != base + ROW {
                            assert_eq!(
                                (target - base, y),
                                if language < 2 {
                                    (0xf_3930, 0)
                                } else {
                                    (0xe_3870, 1)
                                }
                            );
                            assert_eq!(x, label.as_ptr().addr());
                            assert_eq!(args, &[usize::MAX, 0, language]);
                            return advance;
                        }
                        calls.push((target, x, y, args.to_vec()));
                        0
                    }
                ));
                assert_eq!(calls.len(), 2);
                let (target, x, y, ref args) = calls[0];
                assert_eq!((target, x + width, y), (base + BOX, 471, top));
                // TALK 104 +196 exposes the right portrait in the prompt's
                // rectangle. The slot depths are 0xbf03 and 0xbf0e; even
                // the fill must clear both, not just the caption or border.
                for portrait in [0xbf03, 0xbf0e] {
                    assert!(args[0] > portrait, "portrait at {portrait:#x} covers fill");
                }
                assert_eq!(args.as_slice(), &[0xd055, width, 23, usize::MAX]);
                let (target, x, y, ref row) = calls[1];
                assert_eq!((target, x + width, y), (base + ROW, 471, top + 5));
                assert_eq!(
                    &row[..4],
                    &[width, 0xd903, base + TEXT_COLOUR, label.as_ptr().addr()]
                );
                assert!(args[0] + 11 < row[1] && row[1] < FADE_Z);
                assert_eq!(row[5], 0.85_f32.to_bits() as usize);
            }
        }
    }

    #[test]
    fn boot_sample_requires_live_foreground_slot_context_and_title_pair() {
        let mut image = vec![0u8; 0x4a_bd10];
        let base = image.as_mut_ptr().addr();
        let slot = 0x2c_fa70 + 20;
        let registry = TALK + 0xac + 4 * 3;
        let write = |at: usize, v: usize| assert!(write_copy(base + at, &v.to_le_bytes()));
        let owns = || sample(base, true).is_some_and(|(s, _)| s.narrative());
        write(0x27_729c, 101);
        write(0x31_fd34, 1);
        write(slot, base + 0xb_d800);
        write(slot + 4, base + 0x1000);
        write(slot + 12, 10);
        write(0x1038, 3);
        write(0x1010, 73);
        write(0x1020, 29);
        for (title, script) in [(40, 99), (10, 10050)] {
            write(0x4a_bd0c, title);
            write(0x101c, script);
            write(registry, base + slot);
            assert!(owns());
            assert_eq!(sample(base, true).unwrap().1, [0, 0, 73, 29]);
            for (at, bad, good) in [
                (registry, 0, base + slot),
                (registry, base + slot + 1, base + slot),
                (slot, 0, base + 0xb_d800),
                (slot + 4, 0, base + 0x1000),
                (slot + 12, 9, 10),
                (0x1038, 2, 3),
                (0x1050, 1, 0),
                (0x31_fd34, 0, 1),
                (0x101c, 104, script),
            ] {
                write(at, bad);
                assert!(!owns(), "admitted invalid field {at:x}");
                write(at, good);
            }
        }
    }

    #[test]
    fn presentation_edge_and_refusal_reach_the_native_boundaries() {
        let _serial = super::super::walk::WAIT_TEST.lock().unwrap();
        let mut image = vec![0u8; 0x48_9a24];
        let base = image.as_mut_ptr().addr();
        let mut g = [0u8; 0x61];
        g[0x19] = 1;
        let write = |at: usize, v: usize| assert!(write_copy(base + at, &v.to_le_bytes()));
        write(0x1b_ae70, g.as_mut_ptr().addr());
        let mut markers = Vec::new();
        for level in [9, 8] {
            for (latch, bypass) in [(0, 1), (1, 0), (0, 0)] {
                g[0x59] = latch;
                g[0x60] = bypass;
                PAINTED.store(level, Ordering::Relaxed);
                rendered();
                finish_frame(base, || assert_eq!(DRAWN.load(Ordering::Relaxed), 0));
                markers.push(DRAWN.swap(0, Ordering::Relaxed));
            }
            for (active, selector, expected) in [(0, 0, 0), (1, 1, 0), (1, 0, level)] {
                g[0x19] = active;
                image[0x48_9a23] = selector;
                PAINTED.store(level, Ordering::Relaxed);
                finish_frame(base, || {});
                assert_eq!(DRAWN.swap(0, Ordering::Relaxed), expected);
            }
            write(0x1b_ae70, usize::MAX);
            PAINTED.store(level, Ordering::Relaxed);
            rendered();
            finish_frame(base, || {});
            assert_eq!(DRAWN.load(Ordering::Relaxed), 0);
            write(0x1b_ae70, g.as_mut_ptr().addr());
            finish_frame(base, || {});
            assert_eq!(DRAWN.load(Ordering::Relaxed), 0);
        }
        write(0x27_729c, 11);
        write(TALK + 0x38, 1);
        write(TALK + 0x3c, base + 0x1000);
        write(TALK + 0x40, 104);
        write(TALK + 0x4c, 104);
        write(TALK + 0x50, 1);
        write(TALK + 0x5c, base + 0x1020);
        write(TALK + 0x60, base + 0x1024);
        write(0x1004, 104);
        let mut skip = Skip::default();
        assert_eq!(
            skip.step(
                true,
                Some(false),
                Frame::Idle,
                [0; 4],
                std::time::Duration::ZERO
            ),
            Frame::Prompt
        );
        *STATE.lock().unwrap() = Some(Runtime {
            start: Instant::now(),
            skip,
            enabled: true,
            pad: true,
            consume: false,
            down: Some(false),
            label: [0; 32],
            hidden: None,
            muted: None,
        });
        DRAWN.store(9, Ordering::Relaxed);
        write(0x37_8d64, 0x5000);
        write(0x37_8da4, 0x0002_0002);
        write(0x31_fcac, 0x0002_0001); // tutorial substitution pending
        write(0x30_1c50, 0x5000);
        before_update(base);
        assert_eq!(read_word(base + 0x31_fcac), Some(0x0002_0001));
        assert_eq!(read_word(base + 0x30_1c50), Some(0x5000));
        assert_eq!(byte(base + 0x37_8da6), Some(2));
        let tap = (read_word(base + 0x37_8d64), byte(base + 0x37_8da4));
        write(0x37_8d64, 0);
        before_update(base);
        write(TALK + 0x50, 0);
        write(0x37_8d64, 0x1000);
        before_update(base);
        let camp = read_word(base + 0x37_8d64);
        assert!(!sync(base, true, false));
        write(TALK + 0x50, 1);
        assert!(sync(base, true, false));
        // An unexpected site in an otherwise installed group refuses removal.
        for (at, patched, _) in plan(base, false) {
            image[at..at + patched.len()].copy_from_slice(&patched);
        }
        image[0x10_8ee5] ^= 1;
        assert!(!sync(base, false, false));
        assert!(REFUSED.load(Ordering::Acquire));
        assert!(!sync(base, true, false));
        let retained = STATE.lock().unwrap().take().unwrap();
        assert!(retained.muted.is_none() && retained.hidden.is_none());
        let reenabled = retained.enabled;
        REFUSED.store(false, Ordering::Release);
        DRAWN.store(0, Ordering::Relaxed);
        assert_eq!(
            (markers, tap, camp, reenabled),
            (
                vec![0, 0, 9, 0, 0, 8],
                (Some(0x4000), Some(0)),
                Some(0x1000),
                false
            )
        );
    }

    #[test]
    fn listener_checks_context_and_readback_and_restores_nondefault_gain() {
        use std::sync::atomic::AtomicU32;
        static CONTEXT: AtomicUsize = AtomicUsize::new(11);
        static GAIN: AtomicU32 = AtomicU32::new(0);
        static REFUSE: AtomicBool = AtomicBool::new(false);
        extern "C" fn current() -> usize {
            CONTEXT.load(Ordering::Relaxed)
        }
        unsafe extern "C" fn get(param: i32, out: *mut f32) {
            if param == 0x100a {
                // SAFETY: the test's caller supplies one writable float.
                unsafe { *out = f32::from_bits(GAIN.load(Ordering::Relaxed)) };
            }
        }
        extern "C" fn set(param: i32, value: f32) {
            if param == 0x100a && !REFUSE.load(Ordering::Relaxed) {
                GAIN.store(value.to_bits(), Ordering::Relaxed);
            }
        }
        let mut listener = Listener {
            current,
            get,
            set,
            context: 11,
            saved: 0.0,
        };
        for invalid in [f32::NAN, f32::INFINITY, -1.0] {
            GAIN.store(invalid.to_bits(), Ordering::Relaxed);
            assert!(!listener.apply(0.0));
            assert_eq!(GAIN.load(Ordering::Relaxed), invalid.to_bits());
        }
        for gain in [0.375_f32, 1.25, 0.0] {
            GAIN.store(gain.to_bits(), Ordering::Relaxed);
            listener.saved = listener.gain().unwrap();
            assert!(listener.apply(0.0));
            assert_eq!(GAIN.load(Ordering::Relaxed), 0);
            for other in [0, 12] {
                CONTEXT.store(other, Ordering::Relaxed);
                assert!(!listener.apply(listener.saved));
                assert_eq!(GAIN.load(Ordering::Relaxed), 0);
            }
            CONTEXT.store(11, Ordering::Relaxed);
            REFUSE.store(true, Ordering::Relaxed);
            assert_eq!(listener.apply(listener.saved), gain.to_bits() == 0);
            REFUSE.store(false, Ordering::Relaxed);
            assert!(listener.apply(listener.saved));
            assert_eq!(GAIN.load(Ordering::Relaxed), gain.to_bits());
        }

        // Last option switched off while the listener is unavailable. The
        // permanent menu entry still runs even when battle.tick goes idle.
        let _serial = super::super::walk::WAIT_TEST.lock().unwrap();
        let mut image = vec![0u8; 0x41_8ef6];
        let base = image.as_mut_ptr().addr();
        image[0x41_8ef5] = 1;
        image[0x37_8d65] = 0x50; // event held; unrelated Confirm stays down
        image[0x37_8da4] = 1;
        listener.saved = 0.375;
        CONTEXT.store(12, Ordering::Relaxed);
        *STATE.lock().unwrap() = Some(Runtime {
            start: Instant::now(),
            skip: Skip::default(),
            enabled: true,
            pad: false,
            consume: true,
            down: Some(true),
            label: [0; 32],
            hidden: None,
            muted: Some(listener),
        });
        assert!(!sync(base, true, false));
        assert!(!sync(base, false, false));
        assert_eq!(GAIN.load(Ordering::Relaxed), 0);
        assert_eq!(image[0x41_8ef5], 1);
        image[0x41_8ef5] = 2;
        CONTEXT.store(11, Ordering::Relaxed);
        before_update(base);
        assert_eq!(image[0x41_8ef5], 2);
        let state = STATE.lock().unwrap().take().unwrap();
        assert_eq!(image[0x37_8d65], 0x40);
        assert_eq!(image[0x37_8da4], 0);
        assert_eq!(GAIN.load(Ordering::Relaxed), 0.375_f32.to_bits());
        assert!(state.muted.is_none());
    }

    // Check both registers and stack words inside a stand-in native target.
    #[unsafe(naked)]
    unsafe extern "C" fn stock() {
        naked_asm!(
            "mov eax, 2",
            "cmp ecx, 0x1230",
            "jne 2f",
            "cmp edx, 0x7f",
            "jne 2f",
            "cmp dword ptr [esp+4], 0x1234",
            "jne 2f",
            "cmp dword ptr [esp+8], 5",
            "jne 2f",
            "cmp dword ptr [esp+12], 6",
            "jne 2f",
            "mov eax, 3",
            "2:",
            "ret",
        );
    }

    #[unsafe(naked)]
    unsafe extern "C" fn invoke(_hook: unsafe extern "C" fn(), _context: usize) -> usize {
        naked_asm!(
            "push esi",
            "mov esi, [esp+12]",
            "mov ecx, 0x1230",
            "mov edx, 0x7f",
            "xor eax,eax",
            "push 6",
            "push 5",
            "push 0x1234",
            "call dword ptr [esp+20]",
            "add esp,12",
            "pop esi",
            "ret",
        );
    }

    #[test]
    fn both_voice_prepares_stay_native_across_fallback_and_handback() {
        let _serial = super::super::walk::WAIT_TEST.lock().unwrap();
        let base = 0x40_0000;
        let sites = plan(base, true);
        let intercepted = |rva| sites.iter().any(|(site, _, _)| *site == rva);
        // Each native prepare replaces the descriptor and resource, even
        // on same-ID reuse. 110948 skips voice allocation, 1109f3 sets 1.
        for (prepare_site, play_site) in [
            (0xb_824a, 0xb_82bc),
            (0xb_824a, 0xb_82ff),
            (0xc_0856, 0xb_fad5),
        ] {
            for (old_ready, fallback) in [(0, true), (1, true), (0, false), (1, false)] {
                let mut image = vec![0u8; 0x41_8ef6];
                let address = image.as_mut_ptr().addr();
                let mut g = [0u8; 0x61];
                assert!(write_copy(
                    address + 0x1b_ae70,
                    &g.as_mut_ptr().addr().to_le_bytes()
                ));
                image[0x41_8ef5] = old_ready;
                let mut runtime = Runtime {
                    start: Instant::now(),
                    skip: Skip::default(),
                    enabled: true,
                    pad: false,
                    consume: false,
                    down: Some(false),
                    label: [0; 32],
                    hidden: Some(Hidden::admit(address).unwrap()),
                    muted: None,
                };
                let mut resource = None; // sub_110ad0 canceled the old voice
                let mut descriptor = 1006;
                for id in [1006, 1008] {
                    if !intercepted(prepare_site) {
                        descriptor = id;
                        resource = Some(id);
                    }
                    image[0x41_8ef5] = 1;
                    assert_eq!(
                        (descriptor, resource),
                        (id, Some(id)),
                        "stale prepare at {prepare_site:x}"
                    );
                    assert!(intercepted(play_site));
                }
                let hook = if play_site == 0xb_82bc {
                    play
                } else {
                    play_alt
                };
                let target = if play_site == 0xb_82bc {
                    &PLAY
                } else {
                    &PLAY_ALT
                };
                target.store((stock as *const ()).addr(), Ordering::Release);
                SUPPRESS.store(true, Ordering::Release);
                if !fallback {
                    // SAFETY: this cue reaches play before handback and is silent.
                    assert_eq!(unsafe { invoke(hook, 0) }, 0);
                }
                runtime.restore();
                assert_eq!(image[0x41_8ef5], 1);
                assert!(!SUPPRESS.load(Ordering::Acquire) && runtime.hidden.is_none());
                if !fallback {
                    // The next native prepare replaces the consumed cue.
                    descriptor = 1009;
                    resource = Some(descriptor);
                }
                // Fallback between prepare and play needs no new prepare.
                assert_eq!(resource, Some(if fallback { 1008 } else { 1009 }));
                // SAFETY: first real play must forward the original ABI immediately.
                assert_eq!(unsafe { invoke(hook, 0) }, 3);
                target.store(0, Ordering::Release);
                image[0x41_8ef5] = 2; // first new play started
                runtime.restore();
                assert_eq!(image[0x41_8ef5], 2);
                assert_ne!(resource, Some(1006));
            }
        }
    }

    #[test]
    fn inherited_shots_never_include_music_or_an_unverified_list() {
        let mut pool = vec![0u8; 0xc700];
        let m = pool.as_mut_ptr().addr();
        let write = |at: usize, value: usize| assert!(write_copy(at, &value.to_le_bytes()));
        let first = m + 8;
        let last = m + 0x4d88;
        let music = first + 0x280;
        write(m + 0xc458, music);
        write(music + 0x27c, m + 0xc1e0);
        assert_eq!(one_shots(m), Some(Vec::new()));
        write(m + 0xc6d8, last);
        write(last + 0x27c, m + 0xc460);
        write(last + 0x278, first);
        write(first + 0x27c, last);
        assert_eq!(one_shots(m), Some(vec![last, first]));
        for invalid in [music, last, first + 1, last + 0x280, m] {
            write(first + 0x278, invalid);
            assert_eq!(one_shots(m), None);
        }
        assert_eq!(one_shots(0), None);
        assert_eq!(one_shots(usize::MAX), None);
    }

    #[test]
    fn only_the_final_limiter_call_can_hide_a_story_pass() {
        use crate::modmenu::Memory;
        struct Image(Vec<u8>);
        impl Memory for Image {
            fn read(&mut self, at: usize, bytes: &mut [u8]) -> bool {
                bytes.copy_from_slice(&self.0[at..at + bytes.len()]);
                true
            }
            fn write(&mut self, at: usize, bytes: &[u8]) -> bool {
                self.0[at..at + bytes.len()].copy_from_slice(bytes);
                true
            }
        }
        for base in [0x40_0000, 0x1200_0000] {
            let on = plan(base, true);
            let mut image = Image(vec![0; 0x10_9000]);
            for (at, stock, _) in &on {
                image.write(*at, stock);
            }
            // Stock 108ee5 calls 203f0 after 108ea0 and 108edf. A changed
            // limiter call must refuse the entire group, including the clock.
            let site = 0x10_8ee5;
            image.write(site, &[0xe8, 7, 0x75, 0xf1, 0xff]);
            let wrong = image.0.clone();
            assert_eq!(switch_bytes(&mut image, &on), Err(Switch::Unexpected(site)));
            assert_eq!(image.0, wrong);
            image.0[site + 1] = 6;
            assert_eq!(&image.0[0xb_fb01..0xb_fb06], &[0xe8, 0xba, 0xfc, 4, 0]);
            assert_eq!(&image.0[0xb_fb88..0xb_fb8d], &[0xe8, 0x33, 0xfc, 4, 0]);
            let stock = image.0.clone();
            switch_bytes(&mut image, &on).unwrap();
            for untouched in [0xb_def1, 0xb_824a, 0xc_0856] {
                assert_eq!(
                    image.0[untouched..untouched + 5],
                    stock[untouched..untouched + 5]
                );
            }
            for query in [0xb_fb01, 0xb_fb88] {
                assert_ne!(image.0[query..query + 5], stock[query..query + 5]);
            }
            assert_eq!(image.0[0x10_8bf1..site], stock[0x10_8bf1..site]);
            assert_ne!(image.0[site..site + 5], stock[site..site + 5]);
            switch_bytes(&mut image, &plan(base, false)).unwrap();
            assert_eq!(image.0, stock);
        }
    }

    #[test]
    fn geometry_is_live_on_every_hidden_pass_and_on_handback() {
        let mut image = vec![0u8; 0x41_8ef6];
        let base = image.as_mut_ptr().addr();
        let mut g = [0u8; 0x61];
        let ptr = g.as_mut_ptr().addr();
        assert!(write_copy(base + 0x1b_ae70, &ptr.to_le_bytes()));
        g[0x19] = 1;
        let h = Hidden::admit(base).unwrap();
        let _serial = super::super::walk::WAIT_TEST.lock().unwrap();
        *STATE.lock().unwrap() = Some(Runtime {
            start: Instant::now(),
            skip: Skip::default(),
            enabled: true,
            pad: false,
            consume: false,
            down: None,
            label: [0; 32],
            hidden: Some(h),
            muted: None,
        });
        SUPPRESS.store(true, Ordering::Release);
        let mut swaps = Vec::new();
        let mut limiter_calls = 0;
        for pass in 0..4 {
            // 0x201fe..0x20206: frame start copies the request, then tests it.
            g[0x59] = g[0x58];
            if pass == 3 {
                STATE.lock().unwrap().as_mut().unwrap().restore();
            }
            // Geometry, native render and GL reset all precede the limiter.
            assert_eq!((g[0x19], g[0x59], g[0x60]), (1, 0, 0));
            finish_frame(base, || {
                limiter_calls += 1;
                // Native branch at 0x203fe..0x2040f, before SwapBuffers.
                if g[0x59] == 0 && g[0x60] == 0 {
                    swaps.push(pass);
                }
            });
            assert_eq!(g[0x58], 0);
            assert_eq!(Hidden::admit(base).is_some(), pass == 3);
        }
        assert_eq!(limiter_calls, 4);
        assert_eq!(swaps, [3]);
        assert!(STATE.lock().unwrap().take().unwrap().hidden.is_none());
        let h = Hidden::admit(base).unwrap();
        assert_eq!(&g[0x58..=0x59], &[0, 0]);
        g[0x58] = 1;
        assert!(Hidden::admit(base).is_none());
        assert!(!h.hide_present(base));
        assert_eq!(&g[0x58..=0x59], &[1, 0]);
        g[0x58] = 0;
        assert!(write_copy(base + 0x1b_ae70, &[0; 4]));
        assert!(!h.hide_present(base));
        assert_eq!(&g[0x58..=0x59], &[0, 0]);
    }

    /// The part of the main loop and its objects an update hook sees. Every
    /// procedure it may call records the call, then clobbers the registers a
    /// C callee would keep, as some of the game's own do.
    struct Loop {
        image: usize,
        files: Vec<u8>,
        renderer: Vec<u8>,
        queue: Vec<u8>,
        graphics: Vec<u8>,
        running: Box<u8>,
    }

    #[derive(Debug, PartialEq, Clone, Copy)]
    struct Call(usize, usize, usize);
    static CALLS: Mutex<Vec<Call>> = Mutex::new(Vec::new());
    static PASSES: AtomicUsize = AtomicUsize::new(0);
    static END: AtomicUsize = AtomicUsize::new(usize::MAX);
    static HANDBACK: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
    static GAIN: AtomicUsize = AtomicUsize::new(0);
    const BODY: usize = 0x3_ccc7;

    extern "C" fn same_context() -> usize {
        1
    }

    unsafe extern "C" fn read_gain(_param: i32, out: *mut f32) {
        // SAFETY: Listener::gain supplies one writable float.
        unsafe { *out = f32::from_bits(u32::try_from(GAIN.load(Ordering::Relaxed)).unwrap()) };
    }

    extern "C" fn write_gain(_param: i32, value: f32) {
        GAIN.store(value.to_bits() as usize, Ordering::Relaxed);
    }

    // `word` is the first stack word of the recorded call.
    extern "C" fn record(at: usize, ecx: usize, _return: usize, word: usize) {
        let call = if at == BODY {
            assert!(BARE.load(Ordering::Acquire));
            if PASSES.fetch_add(1, Ordering::Relaxed) + 1 == END.load(Ordering::Relaxed) {
                // What a script operation of this pass does to the game.
                let base = BASE.load(Ordering::Acquire);
                for (at, value) in HANDBACK.lock().unwrap().iter() {
                    assert!(write_copy(base + at, &value.to_le_bytes()));
                }
            }
            Call(at, 0, POLLED.load(Ordering::Relaxed).into())
        } else if at == DISPATCH {
            assert!(!BARE.load(Ordering::Acquire) && POLLED.load(Ordering::Relaxed));
            Call(at, 0, 0)
        } else {
            let takes_ecx = matches!(at, 0x1_ab70 | 0x1_6d70 | 0x2_5cc0);
            let takes_word = matches!(at, 0x1_ab70 | 0x10_ffe0);
            Call(
                at,
                if takes_ecx { ecx } else { 0 },
                if takes_word { word } else { 0 },
            )
        };
        CALLS.lock().unwrap().push(call);
        // 0x3cd37 is inside DispatchFrameUpdate.
        if matches!(at, BODY | DISPATCH) {
            after();
        }
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn VirtualAlloc(at: *mut u8, size: usize, kind: u32, protect: u32) -> *mut u8;
        fn VirtualFree(at: *mut u8, size: usize, kind: u32) -> i32;
    }

    impl Loop {
        fn new() -> Self {
            // SAFETY: a fresh committed read-write-execute region.
            let image =
                unsafe { VirtualAlloc(core::ptr::null_mut(), 0x4c_0000, 0x3000, 0x40) }.addr();
            assert_ne!(image, 0);
            let mut this = Self {
                image,
                files: vec![0; 0xb_ee30],
                renderer: vec![0; 0x7_6044],
                queue: vec![0; 0xc_2084],
                graphics: vec![0; 0x61],
                running: Box::new(1),
            };
            this.graphics[0x19] = 1;
            this.files[3 * 0x350 + 4] = 1;
            this.files[0xb_ee2c..].copy_from_slice(&(-2_i32).to_le_bytes());
            for (i, at) in [
                DISPATCH, BODY, 0x3_c8e0, 0x1_ab70, 0x1_6d70, 0x3_2fc0, 0x3_4580, 0x10_ffe0,
                0x2_5cc0, 0x3_c450,
            ]
            .into_iter()
            .enumerate()
            {
                let stub = image + 0x1000 + i * 64;
                let mut code = vec![0x51, 0x68]; // push ecx; push at
                code.extend(at.to_le_bytes());
                code.push(0xb8); // mov eax, record; call eax; add esp, 8
                code.extend((record as *const ()).addr().to_le_bytes());
                code.extend([0xff, 0xd0, 0x83, 0xc4, 8]);
                // xor ebx, ebx; xor edi, edi; xor ebp, ebp
                code.extend([0x31, 0xdb, 0x31, 0xff, 0x31, 0xed]);
                code.extend(match at {
                    BODY => &[0x5e, 0xc3][..],             // pop esi; ret
                    0x1_ab70 => &[0x31, 0xf6, 0xc2, 4, 0], // xor esi, esi; ret 4
                    _ => &[0x31, 0xf6, 0xc3],              // xor esi, esi; ret
                });
                let mut jump = vec![0xe9];
                jump.extend((stub.wrapping_sub(image + at + 5)).to_le_bytes());
                // SAFETY: both ranges lie in the region just allocated.
                unsafe {
                    core::ptr::with_exposed_provenance_mut::<u8>(stub)
                        .copy_from(code.as_ptr(), code.len());
                    core::ptr::with_exposed_provenance_mut::<u8>(image + at)
                        .copy_from(jump.as_ptr(), jump.len());
                }
            }
            // The late hook's own calls: the clock and the fade's callback.
            for at in [CLOCK, 0xf_e820] {
                // SAFETY: as above; one RET.
                unsafe { poke(image + at, 0xc3_u8) };
            }
            for (at, object) in [
                (0x1b_ae4c, this.files.as_ptr().addr()),
                (0x1b_b02c, this.renderer.as_ptr().addr()),
                (0x1b_b028, this.queue.as_ptr().addr()),
                (0x1b_ae70, this.graphics.as_ptr().addr()),
                (0x1d_7c38, (&raw const *this.running).addr()),
            ] {
                assert!(write_copy(image + at, &object.to_le_bytes()));
            }
            this
        }

        /// Story 104 in battle, skipped, with its fade already black.
        fn hide_story(&self) {
            let start = Instant::now();
            let mut skip = Skip::default();
            for (down, drawn) in [(false, Frame::Idle), (false, Frame::Prompt)] {
                skip.step(true, Some(down), drawn, [0; 4], Duration::ZERO);
            }
            for level in 1..=8 {
                let drawn = if level == 1 {
                    Frame::Prompt
                } else {
                    Frame::Fade(level - 1)
                };
                let frame = skip.step(true, Some(true), drawn, [0; 4], Duration::ZERO);
                assert_eq!(frame, Frame::Fade(level));
            }
            let black = skip.step(true, Some(true), Frame::Fade(8), [0; 4], Duration::ZERO);
            assert_eq!(black, Frame::Resolve);
            for (at, value) in [
                (0x27_729c, 11),
                (TALK + 0x38, 1),
                (TALK + 0x3c, self.image + 0x800),
                (TALK + 0x40, 104),
                (TALK + 0x4c, 104),
                (TALK + 0x50, 1),
                (TALK + 0x5c, self.image + 0x820),
                (TALK + 0x60, self.image + 0x824),
                (TALK + 0x64, 0),
                (0x804, 104),
            ] {
                assert!(write_copy(self.image + at, &value.to_le_bytes()));
            }
            write_gain(0, 0.0);
            *STATE.lock().unwrap() = Some(Runtime {
                start,
                skip,
                enabled: true,
                pad: false,
                consume: false,
                down: Some(true),
                label: [0; 32],
                hidden: Some(Hidden::admit(self.image).unwrap()),
                muted: Some(Listener {
                    current: same_context,
                    get: read_gain,
                    set: write_gain,
                    context: 1,
                    saved: 0.375,
                }),
            });
            SUPPRESS.store(true, Ordering::Release);
        }

        /// One update of the main loop. The game writes `HANDBACK` in extra
        /// pass `end`. Returns the calls it made.
        fn update(&self, end: usize) -> Vec<Call> {
            PASSES.store(0, Ordering::Relaxed);
            END.store(end, Ordering::Relaxed);
            CALLS.lock().unwrap().clear();
            let old = BASE.swap(self.image, Ordering::AcqRel);
            update();
            BASE.store(old, Ordering::Release);
            core::mem::take(&mut CALLS.lock().unwrap())
        }

        /// The latch the limiter finds after an update.
        fn limiter_sees(&mut self) -> u8 {
            let latch = self.graphics.as_ptr().addr() + 0x59;
            let mut seen = None;
            finish_frame(self.image, || seen = byte(latch));
            self.graphics[0x59] = 0; // sub_201d0 on the next pass
            seen.unwrap()
        }
    }

    impl Drop for Loop {
        fn drop(&mut self) {
            // SAFETY: the region allocated in `new`, released once.
            unsafe {
                VirtualFree(
                    core::ptr::with_exposed_provenance_mut(self.image),
                    0,
                    0x8000,
                )
            };
        }
    }

    #[test]
    fn a_hidden_story_runs_whole_passes_and_stops_on_the_one_that_returns_control() {
        let _serial = super::super::walk::WAIT_TEST.lock().unwrap();
        let mut game = Loop::new();
        let (files, renderer) = (game.files.as_ptr().addr(), game.renderer.as_ptr().addr());
        let choice = |id| vec![(TALK + 0x40, id), (TALK + 0x4c, id), (0x804, id)];
        // The only poll is that of the first extra pass, so the later ones
        // must look at the story themselves.
        for (handback, end) in [
            (choice(308), 3),
            (choice(508), 3),
            (vec![(TALK + 0x64, 3)], 3),
            (vec![(0x27_729c, 110)], 3),
            (vec![(0x27_729c, 111)], 1),
            (vec![(TALK + 0x50, 0)], 3),
        ] {
            game.hide_story();
            game.renderer[0x7_6040] = 0;
            *HANDBACK.lock().unwrap() = handback.clone();
            let calls = game.update(end);
            let mut expected = vec![Call(DISPATCH, 0, 0)];
            for pass in 0..end {
                expected.extend([
                    Call(0x3_c8e0, 0, 0),
                    Call(0x1_ab70, files, 1),
                    Call(0x1_6d70, files + 3 * 0x350, 0),
                    Call(0x3_2fc0, 0, 0),
                    Call(0x3_4580, 0, 0),
                ]);
                if pass == 0 {
                    expected.push(Call(0x10_ffe0, 0, 1));
                }
                expected.extend([
                    Call(0x2_5cc0, renderer, 0),
                    Call(0x3_c450, 0, 0),
                    Call(BODY, 0, usize::from(pass == 0)),
                ]);
            }
            // Nothing after the pass that ended the hidden run.
            assert_eq!(calls, expected, "{handback:x?}");
            assert_eq!(game.renderer[0x7_6040..], [1, 0, 0, 0]);
            assert!(POLLED.load(Ordering::Relaxed));
            assert_eq!(GAIN.load(Ordering::Relaxed), 0.375_f32.to_bits() as usize);
            {
                let state = STATE.lock().unwrap();
                let r = state.as_ref().unwrap();
                assert!(r.hidden.is_none() && r.muted.is_none());
            }
            // That pass has no models, so it stays off the screen. The next
            // one, the first with the player's input, is a stock pass and is
            // shown.
            assert_eq!(game.limiter_sees(), 1);
            assert!(!BARE.load(Ordering::Acquire));
            assert_eq!(game.update(usize::MAX), [Call(DISPATCH, 0, 0)]);
            assert_eq!(game.limiter_sees(), 0);
        }
        STATE.lock().unwrap().take();
    }

    #[test]
    fn a_story_is_hidden_only_after_its_black_step_was_shown() {
        let _serial = super::super::walk::WAIT_TEST.lock().unwrap();
        let mut game = Loop::new();
        // An empty one-shot list, and the stop of channel one.
        let sounds = vec![0_u8; 0xc700];
        assert!(write_copy(
            game.image + 0x1c_fbe4,
            &sounds.as_ptr().addr().to_le_bytes()
        ));
        // SAFETY: one RET inside the loop's own region.
        unsafe { poke(game.image + 0x11_0ad0, 0xc3_u8) };
        game.hide_story();
        SUPPRESS.store(false, Ordering::Release);
        {
            let mut state = STATE.lock().unwrap();
            let r = state.as_mut().unwrap();
            r.hidden = None;
            r.skip.reset();
            for (down, drawn) in [
                (false, Frame::Idle),
                (false, Frame::Prompt),
                (true, Frame::Prompt),
            ] {
                r.skip.step(true, Some(down), drawn, [0; 4], Duration::ZERO);
            }
        }
        *HANDBACK.lock().unwrap() = vec![(TALK + 0x50, 0)];
        // A step no pass has shown is held; each shown one leads to the next.
        for shown in [0, 1, 1, 2, 3, 4, 5, 6, 7, 0] {
            DRAWN.store(shown, Ordering::Relaxed);
            assert_eq!(game.update(1), [Call(DISPATCH, 0, 0)], "{shown}");
            assert!(STATE.lock().unwrap().as_ref().unwrap().hidden.is_none());
            assert_eq!(GAIN.load(Ordering::Relaxed), 0);
        }
        DRAWN.store(8, Ordering::Relaxed);
        let calls = game.update(2);
        assert_eq!(calls.iter().filter(|c| c.0 == BODY).count(), 2);
        assert_eq!(game.limiter_sees(), 1);
        STATE.lock().unwrap().take();
    }

    #[test]
    fn a_scripted_wait_is_progress_and_a_stall_gives_the_story_back() {
        let _serial = super::super::walk::WAIT_TEST.lock().unwrap();
        let game = Loop::new();
        let base = game.image;
        let write = |at: usize, v: usize| assert!(write_copy(base + at, &v.to_le_bytes()));
        let slot = 0x2c_fa70 + 20;
        game.hide_story();
        // One foreground script, in a wait, while the dialogue stands still.
        write(0x31_fd34, 1);
        write(TALK + 0xac + 4 * 3, base + slot);
        write(slot, base + 0xb_d800);
        write(slot + 4, base + 0x900);
        write(slot + 12, 10);
        write(0x938, 3);
        write(0x910, 73);
        let mut seconds = 0;
        let mut later = |countdown: usize| {
            write(0x920, countdown);
            seconds += 2;
            let mut state = STATE.lock().unwrap();
            let r = state.as_mut().unwrap();
            r.start = Instant::now()
                .checked_sub(Duration::from_secs(seconds))
                .unwrap();
            r.tick(base);
            SUPPRESS.load(Ordering::Acquire)
        };
        assert!((0..10).all(|i| later(400 - i)));
        assert!(later(391));
        assert!(!later(391), "four seconds without progress");
        STATE.lock().unwrap().take();
    }

    #[test]
    fn extra_passes_wait_for_the_main_loop_and_never_run_in_the_open() {
        let _serial = super::super::walk::WAIT_TEST.lock().unwrap();
        let mut game = Loop::new();
        let alone = [Call(DISPATCH, 0, 0)];
        SUPPRESS.store(false, Ordering::Release);
        assert_eq!(game.update(usize::MAX), alone);
        SUPPRESS.store(true, Ordering::Release);
        *game.running = 0;
        assert_eq!(game.update(usize::MAX), alone);
        *game.running = 1;
        game.queue[0xc_2080] = 8; // one upload waits for 0x108de0
        assert_eq!(game.update(usize::MAX), alone);
        game.queue[0xc_2080] = 0;
        for (at, bypass) in [(0x19, 0), (0x58, 1), (0x59, 1), (0x60, 1)] {
            let stock = core::mem::replace(&mut game.graphics[at], bypass);
            assert_eq!(game.update(usize::MAX), alone, "{at:x}");
            game.graphics[at] = stock;
        }
        // A story that never ends still gives the main loop its turn.
        let start = Instant::now();
        let calls = game.update(usize::MAX);
        let took = start.elapsed();
        assert!(took >= RUN && took < RUN * 20, "{took:?}");
        assert!(PASSES.load(Ordering::Relaxed) > 1);
        assert_eq!(calls.last(), Some(&Call(BODY, 0, 0)));
        SUPPRESS.store(false, Ordering::Release);
        BARE.store(false, Ordering::Release);
    }

    #[test]
    fn a_held_skip_button_stays_consumed_through_passes_without_a_poll() {
        let _serial = super::super::walk::WAIT_TEST.lock().unwrap();
        let mut image = vec![0u8; 0x37_8db0];
        let base = image.as_mut_ptr().addr();
        *STATE.lock().unwrap() = Some(Runtime {
            start: Instant::now(),
            skip: Skip::default(),
            enabled: true,
            pad: false,
            consume: true,
            down: Some(true),
            label: [0; 32],
            hidden: None,
            muted: None,
        });
        let mut look = |polled: bool, buttons: u16| {
            if polled {
                image[0x37_8d64..0x37_8d66].copy_from_slice(&buttons.to_le_bytes());
            }
            POLLED.store(polled, Ordering::Relaxed);
            before_update(base);
            let state = STATE.lock().unwrap();
            let r = state.as_ref().unwrap();
            (
                u16::from_le_bytes([image[0x37_8d64], image[0x37_8d65]]),
                r.consume,
                r.down,
            )
        };
        let held = (0x4000, true, Some(true));
        assert_eq!(look(true, 0x5000), held);
        assert_eq!(look(false, 0), held);
        assert_eq!(look(false, 0), held);
        assert_eq!(look(true, 0x5000), held);
        assert_eq!(look(true, 0x4000), (0x4000, false, Some(false)));
        POLLED.store(true, Ordering::Relaxed);
        STATE.lock().unwrap().take();
    }

    // 0x78d2a and 0xa5145 pass eight words that the callee removes.
    #[unsafe(naked)]
    unsafe extern "C" fn draw_model() -> usize {
        naked_asm!(
            "push ebx",
            "mov ebx, esp",
            "push 8",
            "push 7",
            "push 6",
            "push 5",
            "push 4",
            "push 3",
            "push 2",
            "push 1",
            "xor eax, eax",
            "call {model}",
            "cmp esp, ebx",
            "je 2f",
            "mov eax, -1",
            "2:",
            "mov esp, ebx",
            "pop ebx",
            "ret",
            model = sym model,
        )
    }

    #[unsafe(naked)]
    unsafe extern "C" fn stock_model() {
        naked_asm!(
            "mov eax, dword ptr [esp + 4]",
            "shl eax, 4",
            "or eax, dword ptr [esp + 32]",
            "ret 0x20",
        )
    }

    #[test]
    fn models_are_left_out_of_extra_passes_only() {
        let _serial = super::super::walk::WAIT_TEST.lock().unwrap();
        STOCK_MODEL.store((stock_model as *const ()).addr(), Ordering::Release);
        for (bare, drew) in [(false, 0x18), (true, 0), (false, 0x18)] {
            BARE.store(bare, Ordering::Release);
            // SAFETY: the caller above keeps the convention of both sites.
            assert_eq!(unsafe { draw_model() }, drew);
        }
        STOCK_MODEL.store(0, Ordering::Release);
    }

    #[test]
    fn audio_and_ending_stubs_forward_except_for_owned_hidden_work() {
        let _serial = super::super::walk::WAIT_TEST.lock().unwrap();
        let targets = [&ENTER, &ONE_SHOT, &PLAY, &PLAY_ALT];
        for entry in targets {
            entry.store((stock as *const ()).addr(), Ordering::Release);
        }
        let mut image = vec![0u8; 0x32_0000];
        let base = image.as_mut_ptr().addr();
        let old = BASE.swap(base, Ordering::AcqRel);
        let write = |at: usize, v: usize| assert!(write_copy(base + at, &v.to_le_bytes()));
        write(0x27_729c, 21);
        write(TALK + 0x38, 1520);
        write(TALK + 0x3c, base + 0x1000);
        for i in 0..1520 {
            write(0x1000 + i * 32, i * 16);
        }
        write(0x1000 + 1363 * 32 + 4, 1416);
        write(TALK + 0x40, 1416);
        write(TALK + 0x4c, 1416);
        write(TALK + 0x50, 1);
        write(TALK + 0x5c, base + 0x1000 + 1520 * 32);
        write(TALK + 0x60, base + 0x1000 + 1520 * 32 + 1363 * 16 + 4);
        let mut context = [0usize; 21];
        context[6] = 1;
        context[7] = 141_602;
        let ctx = context.as_ptr().addr();
        // A new GotoTalk selection between queries must be reclassified.
        // The stand-in Enter handler returns 3 only on exact ABI forwarding.
        write(0x31_fc9c, 0x0701_0304);
        for (id, wait, hidden, offset, result) in [
            (1416, 1, true, 0, 1),
            (308, 1, true, 0, 3),
            (508, 2, true, 0, 3),
            (1416, 2, true, 0, 1),
            (1416, 3, true, 0, 3),
            (30, 2, true, 0, 3),
            (1416, 1, true, 4, 3),
            (1416, 1, false, 0, 3),
        ] {
            write(0x1000 + 1363 * 32 + 4, id);
            write(TALK + 0x40, id);
            write(TALK + 0x4c, id);
            write(TALK + 0x64, wait);
            SUPPRESS.store(hidden, Ordering::Release);
            // SAFETY: invoke supplies ESI and the checked stand-in's ABI.
            assert_eq!(unsafe { invoke(dialogue, base + TALK + offset) }, result);
            assert_eq!(read_word(base + 0x31_fc9c), Some(0x0701_0304));
        }
        SUPPRESS.store(true, Ordering::Release);
        let mut noncredit = context;
        noncredit[7] = 141_601;
        // SAFETY: same live SCRIPT layout, only its ID differs.
        assert_eq!(unsafe { invoke(ending, noncredit.as_ptr().addr()) }, 3);
        for hidden in [false, true, false] {
            SUPPRESS.store(hidden, Ordering::Release);
            for hook in [one_shot as unsafe extern "C" fn(), play, play_alt, ending] {
                // SAFETY: invoke supplies the target's arguments and restores
                // the stack. The fake VM/context lives through it.
                let result = unsafe { invoke(hook, ctx) };
                if !hidden {
                    assert_eq!(result, 3);
                } else if std::ptr::fn_addr_eq(hook, ending as unsafe extern "C" fn()) {
                    assert_eq!(result, 1);
                    write(TALK + 0x64, 3);
                    // SAFETY: same live arguments; a player decision must forward.
                    assert_eq!(unsafe { invoke(hook, ctx) }, 3);
                    write(TALK + 0x64, 0);
                } else {
                    assert_eq!(result, 0);
                }
            }
        }
        BASE.store(old, Ordering::Release);
        for entry in targets {
            entry.store(0, Ordering::Release);
        }
    }
}
