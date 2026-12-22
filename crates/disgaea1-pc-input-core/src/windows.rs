//! Build admission, the log and the four `XInput` forwarders for the admitted
//! 32-bit Steam build of Disgaea 1 PC (`dis1_st.exe`, file header timestamp
//! 0x57f4e441), and the detours of the lab tables ([`lab`]), the mod list
//! ([`menu`]), Geo speed ([`geo`]) and its shortened long sounds
//! ([`sound`]).
//!
//! The DLL's entry point calls, in order, [`own`], [`admit`], [`publish`]
//! with the admitted base, and [`install`]. Admission checks the header
//! identity, the render-context read and the expected call bytes at the
//! eight call sites of [`crate::admission::CALL_SITES`], and patches
//! nothing, so the game's input, focus and background behaviour stay stock.
//! Until a base is published every detour forwards the stock call.

mod battle;
mod geo;
mod lab;
mod menu;
mod settings;
mod sound;
mod story;
mod walk;

use crate::admission::{
    CALL_SITES, CONTEXT_READ, ENTRY_POINT, RENDER_CONTEXT, SIZE_OF_IMAGE, TIME_DATE_STAMP,
};
use std::ffi::{CStr, OsString, c_char, c_void};
use std::fmt::Write as _;
use std::fs::File;
use std::io::Write;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

/// A Win32 handle.
pub type Handle = *mut c_void;

/// winnt.h 21598 and 13037.
pub const DLL_PROCESS_ATTACH: u32 = 1;
const PAGE_READWRITE: u32 = 4;
/// winnt.h 13041.
const PAGE_EXECUTE_READWRITE: u32 = 0x40;
/// winerror.h 7167, the `XInputGetState` answer for an absent controller.
const ERROR_DEVICE_NOT_CONNECTED: u32 = 1167;
const LOG: &str = "disgaea1-pc-input.log";

type GetState = unsafe extern "system" fn(u32, *mut c_void) -> u32;
type SetState = unsafe extern "system" fn(u32, *mut c_void) -> u32;
type Capabilities = unsafe extern "system" fn(u32, u32, *mut c_void) -> u32;
type AudioGuids = unsafe extern "system" fn(u32, *mut c_void, *mut c_void) -> u32;

/// The admitted image base, or 0 while the image is unadmitted or not yet
/// published: the detours then forward every call unchanged.
static BASE: AtomicUsize = AtomicUsize::new(0);
/// This module, so a system load that resolves back to it is refused.
static OWN: AtomicUsize = AtomicUsize::new(0);
/// Admission lines from load time, written once the log can be opened.
static PENDING: Mutex<String> = Mutex::new(String::new());
static RUNTIME: OnceLock<Option<Runtime>> = OnceLock::new();
static SYSTEM: OnceLock<System> = OnceLock::new();

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> Handle;
    fn GetModuleHandleW(name: *const u16) -> Handle;
    fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
    fn LoadLibraryW(path: *const u16) -> Handle;
    fn GetProcAddress(module: Handle, name: *const c_char) -> *const c_void;
    fn ReadProcessMemory(
        process: Handle,
        address: *const c_void,
        buffer: *mut c_void,
        size: usize,
        read: *mut usize,
    ) -> i32;
    fn VirtualProtect(address: *mut c_void, size: usize, protection: u32, old: *mut u32) -> i32;
    fn FlushInstructionCache(process: Handle, address: *const c_void, size: usize) -> i32;
    fn WriteProcessMemory(
        process: Handle,
        address: *mut c_void,
        buffer: *const c_void,
        size: usize,
        written: *mut usize,
    ) -> i32;
    fn CreateThread(
        attributes: *mut c_void,
        stack: usize,
        start: unsafe extern "system" fn(*mut c_void) -> u32,
        parameter: *mut c_void,
        flags: u32,
        id: *mut u32,
    ) -> Handle;
    fn CloseHandle(handle: Handle) -> i32;
}

/// Record this DLL's own module handle (the entry point's first argument),
/// so a system load that resolves back to it is refused.
pub fn own(module: Handle) {
    OWN.store(module.addr(), Ordering::Release);
}

/// Publish the admitted `base`: from now on the detours act. Called once, by
/// the DLL's entry point, with the base [`admit`] returned, after every other
/// write the DLL makes at load; any other value would point the detours at
/// memory admission never checked.
pub fn publish(base: usize) {
    BASE.store(base, Ordering::Release);
}

/// The published base, or 0 while none is.
pub fn admitted_base() -> usize {
    BASE.load(Ordering::Acquire)
}

/// Install what this launch asked for, once admission is published or
/// refused: the lab tables, the mod list and, with the list, the decode
/// calls the Geo speed sounds need, before any voice thread exists
/// ([`sound::install`]). Each request's refusal is logged. Only memory
/// reads, protection changes and lookups in already-loaded modules happen
/// here, on the loading thread before the game's entry point runs; file
/// I/O waits for the first `XInput` call, lab VM startup call or mod list
/// frame. Called once, by the DLL's entry point, after [`publish`] or a
/// refused admission, while the loader holds the process to that thread.
pub fn install() {
    if lab::requested() {
        let base = BASE.load(Ordering::Acquire);
        let result = if base == 0 {
            Err("input build admission failed")
        } else {
            lab::install(base)
        };
        if let Err(error) = result {
            note(format_args!("lab refused: {error}"));
        }
    }
    if menu::requested() {
        let base = BASE.load(Ordering::Acquire);
        let result = if base == 0 {
            Err("input build admission failed")
        } else {
            menu::install(base)
        };
        match result {
            Ok(()) => {
                if let Err(error) = sound::install(base) {
                    note(format_args!(
                        "geo sounds refused: {error}; every sound plays stock"
                    ));
                }
            }
            Err(error) => note(format_args!("mod menu refused: {error}")),
        }
    }
}

/// A log line, held until the log opens.
pub fn note(message: std::fmt::Arguments<'_>) {
    if let Some(Some(runtime)) = RUNTIME.get() {
        runtime.log(message);
    } else if let Ok(mut pending) = PENDING.lock() {
        let _written = writeln!(pending, "{message}");
    }
}

/// The image base of the running game when it is the admitted build
/// ([`crate::admission`]). Reads only; changes nothing.
///
/// # Errors
///
/// Why the running image is not the admitted build, or could not be read.
pub fn admit() -> Result<usize, String> {
    // SAFETY: NULL asks for the main module handle, not a loaded dependency.
    let base = unsafe { GetModuleHandleW(ptr::null()) }.addr();
    let field = |address| read_word(address).ok_or("image header unreadable");
    let headers = base + field(base + 0x3c)?;
    if field(headers)? != 0x4550 {
        return Err("main module is not a PE image".into());
    }
    let identity = (
        field(headers + 8)?,
        field(headers + 24 + 16)?,
        field(headers + 24 + 56)?,
    );
    if identity != (TIME_DATE_STAMP, ENTRY_POINT, SIZE_OF_IMAGE) {
        return Err(format!(
            "unknown build (timestamp {:#x}, entry {:#x}, image size {:#x})",
            identity.0, identity.1, identity.2
        ));
    }
    expect_code(base + CONTEXT_READ, [0x8b, 0x0d], base + RENDER_CONTEXT)?;
    for site in &CALL_SITES {
        expect_code(base + site.call, [0xff, 0x15], base + site.slot)?;
    }
    Ok(base)
}

/// The six bytes at `address` are `opcode` and the absolute operand.
///
/// # Errors
///
/// `unexpected code at <address>` when they are not, or cannot be read.
pub fn expect_code(address: usize, opcode: [u8; 2], operand: usize) -> Result<(), String> {
    let mut actual = [0; 6];
    let mut expected = [0; 6];
    expected[..2].copy_from_slice(&opcode);
    expected[2..].copy_from_slice(&operand.to_le_bytes());
    if read_copy(address, &mut actual) && actual == expected {
        Ok(())
    } else {
        Err(format!("unexpected code at {address:#x}"))
    }
}

/// The 32-bit word at `address` of this process, if it can be read.
#[must_use]
pub fn read_word(address: usize) -> Option<usize> {
    let mut bytes = [0_u8; 4];
    read_copy(address, &mut bytes).then(|| usize::from_le_bytes(bytes))
}

/// Fill `bytes` from `address` of this process; false unless every byte was
/// read.
pub fn read_copy(address: usize, bytes: &mut [u8]) -> bool {
    let mut got = 0;
    // SAFETY: the current-process handle is borrowed and the destination is a
    // valid write span of exactly bytes.len(). The source address is
    // interpreted by Windows, not dereferenced from Rust; an inaccessible or
    // incomplete read is false.
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            ptr::with_exposed_provenance(address),
            bytes.as_mut_ptr().cast(),
            bytes.len(),
            &raw mut got,
        )
    };
    ok != 0 && got == bytes.len()
}

/// Write bytes into this process and read them back.
fn write_copy(address: usize, bytes: &[u8]) -> bool {
    let mut written = 0;
    // SAFETY: Windows checks the destination, which is interpreted by the
    // API and not dereferenced from Rust. The input and out-count are live
    // for the whole call.
    let ok = unsafe {
        WriteProcessMemory(
            GetCurrentProcess(),
            ptr::with_exposed_provenance_mut(address),
            bytes.as_ptr().cast(),
            bytes.len(),
            &raw mut written,
        )
    };
    let mut actual = vec![0; bytes.len()];
    ok != 0 && written == bytes.len() && read_copy(address, &mut actual) && actual == bytes
}

/// Why `redirect_call` left a call alone.
enum Redirect {
    /// The bytes are not a call to the expected target.
    Unexpected,
    /// The operand's page could not be made writable.
    Protect,
    /// The write did not verify; the stock operand was put back.
    Write,
}

/// Point the `call rel32` at `call` from `target` to `replacement`, on the
/// loading thread before the host image executes. A write that cannot be
/// verified is undone; one that cannot be undone ends the process.
fn redirect_call(call: usize, target: usize, replacement: usize) -> Result<(), Redirect> {
    let after = call + 5;
    let original = target.wrapping_sub(after).to_le_bytes();
    let replacement = replacement.wrapping_sub(after).to_le_bytes();
    let mut expected = [0xe8, 0, 0, 0, 0];
    expected[1..].copy_from_slice(&original);
    let mut bytes = [0; 5];
    if !read_copy(call, &mut bytes) || bytes != expected {
        return Err(Redirect::Unexpected);
    }
    let operand = call + 1;
    let address: *mut u8 = ptr::with_exposed_provenance_mut(operand);
    let mut old = 0;
    // SAFETY: the operand was read and matched above. This is the loading
    // thread, before the host image executes. VirtualProtect covers every
    // page the four bytes touch.
    if unsafe { VirtualProtect(address.cast(), 4, PAGE_READWRITE, &raw mut old) } == 0 {
        return Err(Redirect::Protect);
    }
    let mut ignored = 0;
    let flush = || {
        // SAFETY: the same verified image span and the current process handle.
        unsafe { FlushInstructionCache(GetCurrentProcess(), address.cast(), 4) != 0 }
    };
    let mut protect = || {
        // SAFETY: the span and previous protection come from VirtualProtect.
        unsafe { VirtualProtect(address.cast(), 4, old, &raw mut ignored) != 0 }
    };
    let mut check = [0; 4];
    // SAFETY: four bytes of the writable image span, and a distinct source.
    unsafe { ptr::copy_nonoverlapping(replacement.as_ptr(), address, 4) };
    if read_copy(operand, &mut check) && check == replacement && flush() && protect() {
        return Ok(());
    }
    // SAFETY: the span is still writable because restoring protection was
    // either skipped or unsuccessful.
    unsafe { ptr::copy_nonoverlapping(original.as_ptr(), address, 4) };
    if !read_copy(operand, &mut check) || check != original || !flush() || !protect() {
        std::process::abort();
    }
    Err(Redirect::Write)
}

struct System {
    get_state: Option<GetState>,
    set_state: Option<SetState>,
    capabilities: Option<Capabilities>,
    audio_guids: Option<AudioGuids>,
}

/// The system `xinput9_1_0.dll`, loaded on the first forwarded call.
fn system() -> &'static System {
    SYSTEM.get_or_init(|| {
        let none = System {
            get_state: None,
            set_state: None,
            capabilities: None,
            audio_guids: None,
        };
        let mut buffer = [0_u16; 260];
        // SAFETY: the buffer has the declared capacity, including termination.
        let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), 260) } as usize;
        if len == 0 || len >= buffer.len() {
            return none;
        }
        let path = PathBuf::from(OsString::from_wide(&buffer[..len])).join("xinput9_1_0.dll");
        let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: absolute, NUL-terminated system path. The module stays
        // loaded for the process because the resolved pointers are cached.
        let module = unsafe { LoadLibraryW(path.as_ptr()) };
        if module.is_null() || module.addr() == OWN.load(Ordering::Acquire) {
            return none;
        }
        let find = |name: &CStr| {
            // SAFETY: live module handle and NUL-terminated export name.
            let address = unsafe { GetProcAddress(module, name.as_ptr()) };
            (!address.is_null()).then_some(address)
        };
        // SAFETY: each resolved export of the system provider has the ABI
        // xinput.h declares for its name (lines 258, 264, 270 and 321).
        unsafe {
            System {
                get_state: find(c"XInputGetState")
                    .map(|f| std::mem::transmute::<*const c_void, GetState>(f)),
                set_state: find(c"XInputSetState")
                    .map(|f| std::mem::transmute::<*const c_void, SetState>(f)),
                capabilities: find(c"XInputGetCapabilities")
                    .map(|f| std::mem::transmute::<*const c_void, Capabilities>(f)),
                audio_guids: find(c"XInputGetDSoundAudioDeviceGuids")
                    .map(|f| std::mem::transmute::<*const c_void, AudioGuids>(f)),
            }
        }
    })
}

/// `XInputGetState` (xinput.h 258): opens the log, so an unadmitted launch
/// still records why, then forwards the caller's unchanged arguments to the
/// system DLL.
///
/// # Safety
///
/// The arguments are an `XInputGetState` caller's: `state` is null or points
/// to a writable `XINPUT_STATE`, as xinput.h declares.
pub unsafe fn get_state(user: u32, state: *mut c_void) -> u32 {
    let _runtime = runtime();
    match system().get_state {
        // SAFETY: the system function with the caller's unchanged arguments.
        Some(forward) => unsafe { forward(user, state) },
        None => ERROR_DEVICE_NOT_CONNECTED,
    }
}

/// `XInputSetState` (xinput.h 264), forwarded unchanged.
///
/// # Safety
///
/// The arguments are an `XInputSetState` caller's, as xinput.h declares.
pub unsafe fn set_state(user: u32, vibration: *mut c_void) -> u32 {
    match system().set_state {
        // SAFETY: the system function with the caller's unchanged arguments.
        Some(forward) => unsafe { forward(user, vibration) },
        None => ERROR_DEVICE_NOT_CONNECTED,
    }
}

/// `XInputGetCapabilities` (xinput.h 270), forwarded unchanged.
///
/// # Safety
///
/// The arguments are an `XInputGetCapabilities` caller's, as xinput.h
/// declares.
pub unsafe fn capabilities(user: u32, flags: u32, caps: *mut c_void) -> u32 {
    match system().capabilities {
        // SAFETY: the system function with the caller's unchanged arguments.
        Some(forward) => unsafe { forward(user, flags, caps) },
        None => ERROR_DEVICE_NOT_CONNECTED,
    }
}

/// `XInputGetDSoundAudioDeviceGuids` (xinput.h 321), forwarded unchanged.
///
/// # Safety
///
/// The arguments are an `XInputGetDSoundAudioDeviceGuids` caller's, as
/// xinput.h declares.
pub unsafe fn audio_guids(user: u32, render: *mut c_void, capture: *mut c_void) -> u32 {
    match system().audio_guids {
        // SAFETY: the system function with the caller's unchanged arguments.
        Some(forward) => unsafe { forward(user, render, capture) },
        None => ERROR_DEVICE_NOT_CONNECTED,
    }
}

struct Runtime {
    log: Mutex<File>,
}

/// The log beside the game, opened on the first `XInput` call, lab VM
/// startup call or mod list frame, or by [`open_log`].
fn runtime() -> Option<&'static Runtime> {
    RUNTIME
        .get_or_init(|| {
            let exe = std::env::current_exe().ok()?;
            let root = exe.parent()?;
            let mut log = File::create(root.join(LOG)).ok()?;
            let pending = PENDING.lock().map(|p| p.clone()).unwrap_or_default();
            let _logged = write!(log, "launch pid: {}\n{pending}", std::process::id());
            Some(Runtime {
                log: Mutex::new(log),
            })
        })
        .as_ref()
}

/// Open the log beside the game if it is not open yet: line 1 names this
/// launch, then the lines [`note`] held. False when it cannot be opened.
#[must_use]
pub fn open_log() -> bool {
    runtime().is_some()
}

impl Runtime {
    fn log(&self, message: std::fmt::Arguments<'_>) {
        if let Ok(mut log) = self.log.lock() {
            let _logged = writeln!(log, "{message}");
        }
    }
}
