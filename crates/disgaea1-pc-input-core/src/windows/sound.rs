//! The long Geo sounds shortened in the running game ([`crate::sound`]):
//! the two decode calls pointed at [`decode`] at load, every sound of
//! [`SOUNDS`] made at both lengths ahead of its first use, the chime's gate
//! ([`chime`]) and the sequence's latch ([`sequence`]), and each gated play
//! served its shortened sound from memory.
//!
//! Ahead of use ([`frame`], the main thread): once the option is on, every
//! [`RESOLVE_FRAMES`] frames until every sound is found, each sound's member
//! is found in its bank by name and size, its bytes copied into memory of
//! this module's and checked against the sound's pinned SHA-256; a match is
//! handed to a worker thread of this module's ([`worker`]). The worker
//! decodes the copy through the game's own Vorbis reader, over callbacks
//! that read the copy, never the game's memory ([`decode_copy`]), makes
//! both lengths ([`crate::shorten`]) and publishes them through [`STATE`].
//! Both lengths are made whatever the speed, 1x included, so a change of
//! speed finds them made.
//!
//! At play time nothing is made. Every decode call goes through [`decide`],
//! on the voice's own thread; a call that is not a gated play's first makes
//! the stock call, with one load of the gate, the latch and the play's
//! state int added. A gated play is served from memory, or plays stock
//! when its sound is not ready. Nothing on a voice thread takes a lock or
//! writes the log: what the log reports is left in once-set cells and
//! atomics for [`frame`] to write.

use super::{BASE, Redirect, note, read_copy, read_word, redirect_call};
use crate::modmenu::Memory;
use crate::shorten;
use crate::sound::{self, CHIME, Call, Cursor, Gate, LENGTHS, Latch, Lookup, SOUNDS, Sound};
use std::arch::asm;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering, fence};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The stream info call, `sub_2c50(vf, link)` (cdecl, `ret`): with link -1
/// the stream's info record, channels at + 4 and rate at + 8; 0 before the
/// stream is open (RVA 0x2c50..0x2c7b; called so at RVA 0x362b2, 0x36ae2).
const INFO: usize = 0x2c50;
/// The stream opener, `sub_3830(datasource, vf, initial, ibytes, read,
/// seek, close, tell)` (cdecl; the four callbacks passed by value, as the
/// voice routines pass the memory stream's at RVA 0x361e8..0x36213): 0 when
/// the stream is open.
const OPEN: usize = 0x3830;
/// The stream's release, `sub_1d30(vf)` (cdecl): what the opener and the
/// decoder allocated, freed.
const CLEAR: usize = 0x1d30;
/// The stream state's size: the voice routines keep it in 0x2d0 bytes of
/// their frame (vf at + 0x6c, the buffer at + 0x33c); this module gives it
/// 4096, aligned to 8.
const VF_WORDS: usize = 512;
/// Frames between two attempts to find the sounds not yet found.
const RESOLVE_FRAMES: u32 = 60;
const N: usize = SOUNDS.len();

type Decoder = unsafe extern "C" fn(usize, usize, usize, usize, usize, usize, usize) -> i32;
type Info = unsafe extern "C" fn(usize, i32) -> usize;
type Open = unsafe extern "C" fn(usize, usize, usize, i32, usize, usize, usize, usize) -> i32;
type Clear = unsafe extern "C" fn(usize) -> i32;
type ReadFn = extern "C" fn(*mut u8, usize, usize, *mut Stream) -> usize;
type SeekFn = extern "C" fn(*mut Stream, i64, i32) -> i32;
type StreamFn = extern "C" fn(*mut Stream) -> i32;

/// The decoder's loaded address; 0 until both sites point here.
static DECODER: AtomicUsize = AtomicUsize::new(0);
/// Both decode calls reach [`decode`]: only then is anything prepared or a
/// gate set.
static INSTALLED: AtomicBool = AtomicBool::new(false);
/// The chime's gate, set by [`chime`] and taken by the chime's voice.
static GATE: Gate = Gate::new();
/// The sequence's latch, for every other sound.
static LATCH: Latch = Latch::new();
/// Frames of the mod list's per-frame hook, the gate's and latch's clock.
static FRAMES: AtomicU32 = AtomicU32::new(0);
/// The frame of the next attempt to find the sounds.
static NEXT_RESOLVE: AtomicU32 = AtomicU32::new(0);
/// The clock of every time this module logs, set at install.
static EPOCH: OnceLock<Instant> = OnceLock::new();
/// When the chime's gate was last set, in microseconds since [`EPOCH`].
static GATE_AT: AtomicU64 = AtomicU64::new(0);

/// Each sound: [`WAITING`] to be found, [`QUEUED`] for the worker,
/// [`READY`] (both lengths in [`SHORT`]) or [`FAILED`]. READY and FAILED
/// are final.
static STATE: [AtomicU8; N] = [const { AtomicU8::new(WAITING) }; N];
const WAITING: u8 = 0;
const QUEUED: u8 = 1;
const READY: u8 = 2;
const FAILED: u8 = 3;
/// Each sound's Ogg bytes in its bank, found and checked against its hash
/// at the start of each Geo sequence; 0 when not found or not the sound's.
/// A voice is recognised by its Ogg address being one of these.
static ADDRESS: [AtomicUsize; N] = [const { AtomicUsize::new(0) }; N];
/// Each sound at half and at a quarter length, as the decoder's bytes.
static SHORT: [[OnceLock<Vec<u8>>; LENGTHS]; N] =
    [const { [const { OnceLock::new() }; LENGTHS] }; N];
/// What making each sound measured, for [`frame`] to log.
static RECORD: [OnceLock<Record>; N] = [const { OnceLock::new() }; N];
/// Why a play of a sound played stock while the sound may still be served
/// later (not ready yet, or not found in a sequence), the first such
/// reason, for [`frame`] to log.
static REASON: [OnceLock<&'static str>; N] = [const { OnceLock::new() }; N];
/// Why a sound failed for good ([`FAILED`]), for [`frame`] to log.
static FAILURE: [OnceLock<&'static str>; N] = [const { OnceLock::new() }; N];
/// [`RECORD`], [`REASON`] and [`FAILURE`] logged: bits 0, 1 and 2.
static LOGGED: [AtomicU8; N] = [const { AtomicU8::new(0) }; N];
/// Each sound's last gated play, as one observation: a sequence number,
/// odd while a voice writes [`SERVED_AT`] and [`SERVED_WORD`], even once
/// they are whole. A voice that finds it odd, or loses the race to make it
/// odd, drops its own observation rather than wait.
static SERVED_SEQ: [AtomicU32; N] = [const { AtomicU32::new(0) }; N];
/// When the play's first slice was served, in microseconds since
/// [`EPOCH`].
static SERVED_AT: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
/// The play's factor (bits 56..64), for the chime the microseconds from the
/// gate's chime call to its first slice (bits 28..56), and the microseconds
/// its first call took, from entering the hook to its first slice copied
/// (bits 0..28); each time held at its field's largest value.
static SERVED_WORD: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
/// [`SERVED_SEQ`] as last logged; main thread only.
static SERVED_LOGGED: [AtomicU32; N] = [const { AtomicU32::new(0) }; N];
/// A field of [`SERVED_WORD`]: 28 bits.
const FIELD: u64 = (1 << 28) - 1;
/// The copies the worker has still to make, by sound.
static QUEUE: Mutex<Vec<(usize, Vec<u8>)>> = Mutex::new(Vec::new());
/// A worker runs.
static WORKING: AtomicBool = AtomicBool::new(false);
/// Every sound READY or FAILED has been logged once.
static SETTLED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
struct Record {
    /// The worker's time for the decode, the analysis and each length.
    decode: Duration,
    prepare: Duration,
    make: [Duration; LENGTHS],
    samples: [usize; LENGTHS],
    gain_db: [f64; LENGTHS],
    limited: [bool; LENGTHS],
    clipped: [usize; LENGTHS],
    /// When the sound was ready, in microseconds since [`EPOCH`].
    ready_at: u64,
}

/// Point both decode calls at [`decode`], on the loading thread before the
/// game runs and so before any voice thread exists. Both sites' stock bytes
/// are checked before either is written; a second write that fails puts the
/// first back.
pub(super) fn install(base: usize) -> Result<(), &'static str> {
    for (rva, stock) in sound::DECODE_SITES {
        let mut bytes = [0; 5];
        if !read_copy(base + rva, &mut bytes) || bytes != stock {
            return Err("unexpected decode call");
        }
    }
    DECODER.store(base + sound::DECODE, Ordering::Release);
    let hook = (decode as unsafe extern "C" fn() as *const ()).addr();
    let [(first, _), (second, _)] = sound::DECODE_SITES;
    let failed = |error| match error {
        Redirect::Unexpected => "unexpected decode call",
        Redirect::Protect => "cannot make a decode call writable",
        Redirect::Write => "could not install a decode call",
    };
    redirect_call(base + first, base + sound::DECODE, hook).map_err(failed)?;
    if let Err(error) = redirect_call(base + second, base + sound::DECODE, hook) {
        // As a write that cannot be undone ends the process (`redirect_call`).
        if redirect_call(base + first, hook, base + sound::DECODE).is_err() {
            std::process::abort();
        }
        return Err(failed(error));
    }
    let _set = EPOCH.set(Instant::now());
    INSTALLED.store(true, Ordering::Release);
    Ok(())
}

/// One frame of the mod list's per-frame hook (main thread): the clock;
/// while the option is `enabled` and Geo speed admitted, the sounds not yet
/// found sought every [`RESOLVE_FRAMES`] and handed to the worker; and the
/// log lines the worker and the voice threads left.
pub(super) fn frame(base: usize, enabled: bool) {
    let frame = FRAMES.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    if enabled
        && INSTALLED.load(Ordering::Acquire)
        && STATE
            .iter()
            .any(|state| state.load(Ordering::Acquire) == WAITING)
        && frame.wrapping_sub(NEXT_RESOLVE.load(Ordering::Acquire)) < u32::MAX / 2
    {
        NEXT_RESOLVE.store(frame.wrapping_add(RESOLVE_FRAMES), Ordering::Release);
        resolve(base);
    }
    log();
}

/// Each waiting sound found, copied and checked; a checked copy queued for
/// the worker, a member or copy that is not the sound's failed. A member
/// not found is sought again later: its bank may not be loaded yet.
fn resolve(base: usize) {
    let mut queued = 0;
    for (index, sound) in SOUNDS.iter().enumerate() {
        if STATE[index].load(Ordering::Acquire) != WAITING {
            continue;
        }
        match copy(base, sound) {
            Ok((_, bytes)) => {
                let Ok(mut queue) = QUEUE.lock() else {
                    fail(index, "the worker's queue is unusable");
                    continue;
                };
                if queue.try_reserve(1).is_err() {
                    fail(index, "no memory to queue its copy");
                    continue;
                }
                queue.push((index, bytes));
                STATE[index].store(QUEUED, Ordering::Release);
                queued += 1;
            }
            Err(Miss::Absent) => {}
            Err(miss) => fail(index, miss.reason()),
        }
    }
    if queued > 0 && !WORKING.swap(true, Ordering::AcqRel) {
        start_worker(queued);
    }
}

/// Start a worker for the queue, on the main thread; if none can be
/// started every queued sound fails.
fn start_worker(queued: usize) {
    let start: unsafe extern "system" fn(*mut c_void) -> u32 = worker;
    // SAFETY: a thread with the default stack and attributes, started at
    // once, running `worker`, which reads only this module's statics; the
    // handle is closed at once, the thread runs on.
    let handle = unsafe {
        super::CreateThread(
            ptr::null_mut(),
            0,
            start,
            ptr::null_mut(),
            0,
            ptr::null_mut(),
        )
    };
    if handle.is_null() {
        WORKING.store(false, Ordering::Release);
        let jobs = QUEUE
            .lock()
            .map(|mut queue| std::mem::take(&mut *queue))
            .unwrap_or_default();
        for (index, _) in jobs {
            fail(index, "no worker thread could be started");
        }
        return;
    }
    // SAFETY: the handle CreateThread returned, closed once.
    let _closed = unsafe { super::CloseHandle(handle) };
    note(format_args!(
        "geo sounds: preparing {queued} on a worker thread"
    ));
}

/// The worker: each queued copy made into both lengths, until the queue is
/// empty. A copy queued after its last look and before it stopped is taken
/// by it again (the main thread starts no second worker while one runs).
unsafe extern "system" fn worker(_: *mut c_void) -> u32 {
    loop {
        while let Some((index, bytes)) = QUEUE.lock().ok().and_then(|mut queue| queue.pop()) {
            prepare(index, &bytes);
        }
        WORKING.store(false, Ordering::Release);
        let empty = QUEUE.lock().map_or(true, |queue| queue.is_empty());
        if empty || WORKING.swap(true, Ordering::AcqRel) {
            return 0;
        }
    }
}

/// One sound made from its checked copy, both lengths, on the worker: its
/// lengths published and the sound READY, or the sound failed.
fn prepare(index: usize, ogg: &[u8]) {
    let sound = &SOUNDS[index];
    let made = with_float_control(|| catch_unwind(AssertUnwindSafe(|| make(sound, ogg))))
        .unwrap_or(Err("the worker panicked"));
    match made {
        Ok((mut record, lengths)) => {
            for (cell, bytes) in SHORT[index].iter().zip(lengths) {
                if cell.set(bytes).is_err() {
                    fail(index, "a length was made twice");
                    return;
                }
            }
            // Ready only if nothing failed the sound meanwhile (a gated play
            // whose call was not the sound's): a failure is final.
            record.ready_at = now_us();
            if STATE[index]
                .compare_exchange(QUEUED, READY, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                let _set = RECORD[index].set(record);
            }
        }
        Err(reason) => fail(index, reason),
    }
}

/// The sound decoded from `ogg` and shortened by 2 and by 4, as the
/// decoder's bytes, with what it measured.
fn make(sound: &Sound, ogg: &[u8]) -> Result<(Record, [Vec<u8>; LENGTHS]), &'static str> {
    let started = Instant::now();
    let samples = decode_copy(sound, ogg)?;
    let decode = started.elapsed();
    let prepared = shorten::prepare(&samples, &sound.settings)
        .map_err(|_| "the transform refused the sound")?;
    let prepare = started.elapsed().saturating_sub(decode);
    let mut record = Record {
        decode,
        prepare,
        make: [Duration::ZERO; LENGTHS],
        samples: [0; LENGTHS],
        gain_db: [0.0; LENGTHS],
        limited: [false; LENGTHS],
        clipped: [0; LENGTHS],
        ready_at: 0,
    };
    let mut lengths = [Vec::new(), Vec::new()];
    for (length, bytes) in lengths.iter_mut().enumerate() {
        let begun = Instant::now();
        let short = prepared
            .shorten(sound::factor(length))
            .map_err(|_| "the transform refused the sound")?;
        *bytes = sound::sample_bytes(&short.samples).ok_or("no memory for a length")?;
        record.make[length] = begun.elapsed();
        record.samples[length] = short.samples.len();
        record.gain_db[length] = 20.0 * short.gain.log10();
        record.limited[length] = short.limited;
        record.clipped[length] = short.clipped;
    }
    Ok((record, lengths))
}

/// An in-memory stream of a copy of Ogg bytes, read by the game's Vorbis
/// reader through [`stream_read`], [`stream_seek`], [`stream_tell`] and
/// [`stream_close`].
struct Stream {
    bytes: *const u8,
    cursor: Cursor,
}

/// `ogg` decoded whole by the game's Vorbis reader on this thread: opened
/// over a [`Stream`] of it, its info checked as the sound's, decoded with
/// the voice routines' arguments into a buffer of this module's until the
/// decoder returns 0, then released. The reader touches no game state but
/// what it allocates and frees through the game's allocator, under that
/// allocator's own lock, as on the voice threads (its call closure, read
/// from the specimen: the crate's README names the record).
fn decode_copy(sound: &Sound, ogg: &[u8]) -> Result<Vec<i16>, &'static str> {
    let base = BASE.load(Ordering::Acquire);
    let mut vf: Vec<u64> = Vec::new();
    vf.try_reserve_exact(VF_WORDS)
        .map_err(|_| "no memory for a stream")?;
    vf.resize(VF_WORDS, 0);
    let vf = vf.as_mut_ptr().addr();
    let mut stream = Stream {
        bytes: ogg.as_ptr(),
        cursor: Cursor {
            position: 0,
            total: u64::try_from(ogg.len()).unwrap_or(0),
        },
    };
    let (read, seek, close, tell): (ReadFn, SeekFn, StreamFn, StreamFn) =
        (stream_read, stream_seek, stream_close, stream_tell);
    // SAFETY: `sub_3830`, cdecl, with a datasource and callbacks of this
    // module's that outlive the stream (released below, before `stream`
    // and `vf` drop) and a zeroed state of 4096 bytes, as the voice
    // routines call it with their own.
    let open: Open = unsafe { std::mem::transmute(base + OPEN) };
    // SAFETY: as above.
    let opened = unsafe {
        open(
            (&raw mut stream).addr(),
            vf,
            0,
            0,
            (read as *const ()).addr(),
            (seek as *const ()).addr(),
            (close as *const ()).addr(),
            (tell as *const ()).addr(),
        )
    };
    if opened != 0 {
        return Err("the game's Vorbis reader refused the copy");
    }
    let decoded = decode_open(sound, vf);
    // SAFETY: `sub_1d30`, cdecl, with the stream opened above, once.
    let clear: Clear = unsafe { std::mem::transmute(base + CLEAR) };
    // SAFETY: as above.
    let _cleared = unsafe { clear(vf) };
    decoded
}

/// The open stream `vf` decoded whole, checked as `sound`'s.
fn decode_open(sound: &Sound, vf: usize) -> Result<Vec<i16>, &'static str> {
    if !stream_is(vf, sound) {
        return Err("the stream is not the sound's");
    }
    let whole = 2 * sound.samples;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(whole)
        .map_err(|_| "no memory for the decode")?;
    let mut slice = [0_u8; 0x1000];
    let mut link: u32 = 0;
    loop {
        let [length, endian, width, signed] = sound::DECODE_ARGS;
        let words = [
            vf,
            slice.as_mut_ptr().addr(),
            length,
            endian,
            width,
            signed,
            (&raw mut link).addr(),
        ];
        let result = decoder_call(&words);
        match usize::try_from(result) {
            Ok(0) => break,
            Ok(count) if count <= slice.len() && bytes.len() + count <= whole => {
                bytes.extend_from_slice(&slice[..count]);
            }
            Ok(_) => return Err("the decode is longer than the sound's"),
            Err(_) => return Err("the decoder failed"),
        }
    }
    sound::decoded_samples(sound, &bytes).ok_or("the decode is not the sound's length")
}

/// The reader's read: what is left of the copy, up to `size * count`
/// bytes, into `buffer`.
extern "C" fn stream_read(
    buffer: *mut u8,
    size: usize,
    count: usize,
    stream: *mut Stream,
) -> usize {
    // SAFETY: the stream `decode_copy` opened, alive until it is released;
    // the reader calls back on the opening thread only.
    let stream = unsafe { &mut *stream };
    let (from, taken) = stream.cursor.read(size, count);
    // SAFETY: the copy holds `cursor.total` bytes and `from + taken` is at
    // most that (`Cursor::read`); the reader's buffer holds the `size *
    // count` bytes it asked for, at least `taken`.
    unsafe { ptr::copy_nonoverlapping(stream.bytes.add(from), buffer, taken) };
    taken
}

/// The reader's seek.
extern "C" fn stream_seek(stream: *mut Stream, offset: i64, whence: i32) -> i32 {
    // SAFETY: as for `stream_read`.
    unsafe { &mut *stream }.cursor.seek(offset, whence)
}

/// The reader's tell.
extern "C" fn stream_tell(stream: *mut Stream) -> i32 {
    // SAFETY: as for `stream_read`.
    unsafe { &*stream }.cursor.tell()
}

/// The reader's close: the copy is the worker's to drop.
extern "C" fn stream_close(_: *mut Stream) -> i32 {
    0
}

/// Why a sound was not found or not taken.
enum Miss {
    /// Its bank is not loaded or holds no member of its name.
    Absent,
    /// Its member's size is not the stock sound's.
    Size,
    /// Its bytes could not be read.
    Unreadable,
    /// No memory for a copy.
    Alloc,
    /// Its bytes are not the stock sound's.
    Differs,
}

impl Miss {
    const fn reason(&self) -> &'static str {
        match self {
            Self::Absent => "its member was not found in its bank",
            Self::Size => "its member's size is not the stock sound's",
            Self::Unreadable => "its bytes could not be read",
            Self::Alloc => "no memory for a copy of its bytes",
            Self::Differs => "its bytes are not the stock sound's (SHA-256)",
        }
    }
}

/// `sound`'s member found in its bank and its bytes copied and checked
/// against the sound's pinned hash: its address and the copy. Main thread.
fn copy(base: usize, sound: &Sound) -> Result<(usize, Vec<u8>), Miss> {
    let address =
        sound::member_address(&mut Process, base, sound).map_err(|lookup| match lookup {
            Lookup::Absent => Miss::Absent,
            Lookup::Size => Miss::Size,
        })?;
    let length = usize::try_from(sound.ogg_bytes).map_err(|_| Miss::Absent)?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(length).map_err(|_| Miss::Alloc)?;
    bytes.resize(length, 0);
    if !read_copy(address, &mut bytes) {
        return Err(Miss::Unreadable);
    }
    if sha256::sha256(&bytes) != sound.ogg_sha256 {
        return Err(Miss::Differs);
    }
    Ok((address, bytes))
}

/// A sound plays stock from now on, for `reason`: logged once.
fn fail(index: usize, reason: &'static str) {
    STATE[index].store(FAILED, Ordering::Release);
    let _set = FAILURE[index].set(reason);
}

/// A play of a sound played stock, for `reason`, and the sound may still
/// be served later: the first such reason logged once, the sound left as it
/// is.
fn stock_reason(index: usize, reason: &'static str) {
    let _set = REASON[index].set(reason);
}

/// The Geo sequence is on this frame at `factor` (the chain hook and the
/// per-frame hook, main thread): the latch is held open; on a sequence's
/// first frame every sound is found again and its bytes checked, and only
/// a sound whose bytes are its pinned ones is recognised in it. A factor
/// other than 2 or 4 closes the latch.
pub(super) fn sequence(base: usize, factor: u32) {
    let frame = FRAMES.load(Ordering::Acquire);
    if !INSTALLED.load(Ordering::Acquire) || sound::length_index(factor).is_none() {
        LATCH.close();
        return;
    }
    if LATCH.factor(frame) == Some(factor) {
        LATCH.set(factor, frame);
        return;
    }
    // A new sequence: the latch stays closed until every address is this
    // sequence's, so a voice that finds it open reads only these (the
    // latch's release orders the stores before it).
    LATCH.close();
    let started = Instant::now();
    let mut found = 0;
    for (index, sound) in SOUNDS.iter().enumerate() {
        let address = copy(base, sound).map_or_else(
            |miss| {
                // An absent member cannot be played; the line below counts it.
                if !matches!(miss, Miss::Absent) {
                    stock_reason(index, miss.reason());
                }
                0
            },
            |(address, _)| {
                found += 1;
                address
            },
        );
        ADDRESS[index].store(address, Ordering::Release);
    }
    LATCH.set(factor, frame);
    note(format_args!(
        "geo sequence at {factor}x: {found} of {N} sounds checked in {} us",
        started.elapsed().as_micros(),
    ));
}

/// The gauge's chime call is about to play at `factor` ([`crate::geo::chime_factor`]):
/// at 2 or 4, the chime's next play is shortened by it; otherwise it plays
/// stock and an earlier request's untaken gate is cleared. Main thread.
pub(super) fn chime(base: usize, factor: u32) {
    if sound::length_index(factor).is_none() || !INSTALLED.load(Ordering::Acquire) {
        GATE.clear();
        return;
    }
    sequence(base, factor);
    if ADDRESS[CHIME].load(Ordering::Acquire) == 0 {
        GATE.clear();
        return;
    }
    GATE_AT.store(now_us(), Ordering::Release);
    GATE.set(factor, FRAMES.load(Ordering::Acquire));
}

/// The log lines the worker and the voice threads left, written once
/// each. Main thread.
fn log() {
    for (index, sound) in SOUNDS.iter().enumerate() {
        if let Some(made) = RECORD[index].get()
            && LOGGED[index].fetch_or(1, Ordering::AcqRel) & 1 == 0
        {
            let length = |l: usize| {
                format!(
                    "{}x {} samples, gain {:+.3} dB{}{}, made in {} us",
                    sound::factor(l),
                    made.samples[l],
                    made.gain_db[l],
                    if made.limited[l] {
                        " (peak-limited)"
                    } else {
                        ""
                    },
                    if made.clipped[l] > 0 {
                        format!(" ({} at the rails)", made.clipped[l])
                    } else {
                        String::new()
                    },
                    made.make[l].as_micros(),
                )
            };
            note(format_args!(
                "geo sound {:#x} ready at {} ms: {}; {}; decoded in {} us, analysed in {} us",
                sound.id,
                made.ready_at / 1000,
                length(0),
                length(1),
                made.decode.as_micros(),
                made.prepare.as_micros(),
            ));
        }
        for (cell, bit) in [(&REASON[index], 2), (&FAILURE[index], 4)] {
            if let Some(reason) = cell.get()
                && LOGGED[index].fetch_or(bit, Ordering::AcqRel) & bit == 0
            {
                note(format_args!(
                    "geo sound {:#x}: {reason}; it plays stock",
                    sound.id
                ));
            }
        }
        // The last gated play, read whole or left for the next frame.
        let seq = SERVED_SEQ[index].load(Ordering::Acquire);
        if seq & 1 == 0 && seq != SERVED_LOGGED[index].load(Ordering::Relaxed) {
            let at = SERVED_AT[index].load(Ordering::Relaxed);
            let word = SERVED_WORD[index].load(Ordering::Relaxed);
            fence(Ordering::Acquire);
            if SERVED_SEQ[index].load(Ordering::Relaxed) != seq {
                continue;
            }
            SERVED_LOGGED[index].store(seq, Ordering::Relaxed);
            let factor = word >> 56;
            let cost = word & FIELD;
            if index == CHIME {
                note(format_args!(
                    "geo chime at {factor}x: first slice {} us after the chime call (prepared); served in {cost} us at {} ms",
                    (word >> 28) & FIELD,
                    at / 1000,
                ));
            } else {
                note(format_args!(
                    "geo sound {:#x} at {factor}x: served in {cost} us at {} ms",
                    sound.id,
                    at / 1000,
                ));
            }
        }
    }
    let settled = STATE
        .iter()
        .all(|state| matches!(state.load(Ordering::Acquire), READY | FAILED));
    if settled && !SETTLED.swap(true, Ordering::AcqRel) {
        let ready = STATE
            .iter()
            .filter(|state| state.load(Ordering::Acquire) == READY)
            .count();
        let bytes: usize = SHORT
            .iter()
            .flatten()
            .filter_map(|cell| cell.get().map(Vec::len))
            .sum();
        note(format_args!(
            "geo sounds prepared: {ready} of {N} ready at {} ms, {bytes} bytes kept",
            now_us() / 1000,
        ));
    }
}

/// Microseconds since [`EPOCH`].
fn now_us() -> u64 {
    EPOCH.get().map_or(0, |epoch| {
        u64::try_from(epoch.elapsed().as_micros()).unwrap_or(u64::MAX)
    })
}

/// A gated play's first slice is served: note its factor, the time its
/// first call took, when, and for the chime the time since its gate's
/// chime call (`gate_at`, in microseconds since [`EPOCH`]). Dropped when
/// another voice is noting the same sound's.
fn served(index: usize, factor: u32, cost: Duration, gate_at: u64) {
    let seq = &SERVED_SEQ[index];
    let before = seq.load(Ordering::Relaxed);
    if before & 1 == 1
        || seq
            .compare_exchange(
                before,
                before.wrapping_add(1),
                Ordering::Acquire,
                Ordering::Relaxed,
            )
            .is_err()
    {
        return;
    }
    fence(Ordering::Release);
    let at = now_us();
    let cost = u64::try_from(cost.as_micros())
        .unwrap_or(u64::MAX)
        .min(FIELD);
    let delay = at.saturating_sub(gate_at).min(FIELD);
    SERVED_AT[index].store(at, Ordering::Relaxed);
    SERVED_WORD[index].store(
        u64::from(factor & 0xff) << 56 | delay << 28 | cost,
        Ordering::Relaxed,
    );
    seq.store(before.wrapping_add(2), Ordering::Release);
}

/// This process's memory at absolute addresses, read only.
struct Process;

impl Memory for Process {
    fn read(&mut self, address: usize, bytes: &mut [u8]) -> bool {
        read_copy(address, bytes)
    }

    fn write(&mut self, _: usize, _: &[u8]) -> bool {
        false
    }
}

/// The decode calls' target: EDI is the voice and the call's seven stack
/// words follow the return address. [`decide`] gets both and returns the
/// call's result in EAX; EBX, ESI, EDI and EBP are kept, as the caller
/// expects of a cdecl call, and it removes the words itself.
#[unsafe(naked)]
unsafe extern "C" fn decode() {
    core::arch::naked_asm!(
        "lea eax, [esp + 4]",
        "push eax",
        "push edi",
        "call {decide}",
        "add esp, 8",
        "ret",
        decide = sym decide,
    )
}

extern "C" fn decide(voice: usize, words: *mut [usize; 7]) -> i32 {
    // SAFETY: `decode` passes the address of the decode call's seven stack
    // words (vf, buf, length, 0, 2, 1, &state; RVA 0x3644a..0x3646a and
    // 0x36c7a..0x36c9a), live until this call returns.
    let words = unsafe { &*words };
    let state: *mut u32 = ptr::with_exposed_provenance_mut(words[6]);
    // SAFETY: the play's state int, which the caller zeroed before its loop
    // and passes only to this call (RVA 0x363ad, 0x36bdd).
    match sound::call(unsafe { state.read() }) {
        Call::Serve {
            sound,
            length,
            cursor,
        } => serve(words, state, sound, length, cursor),
        Call::First if GATE.armed() || LATCH.factor(FRAMES.load(Ordering::Acquire)).is_some() => {
            first(voice, words, state)
        }
        Call::First | Call::Stock => stock(words, state),
    }
}

/// The stock call, the play's state int marked [`sound::STOCK`] after it.
fn stock(words: &[usize; 7], state: *mut u32) -> i32 {
    // SAFETY: the play's state int (`decide`); the decoder writes it, and
    // only after its stock call is it marked.
    unsafe { state.write(state.read() & !sound::STOCK) };
    let result = decoder_call(words);
    // SAFETY: as above.
    unsafe { state.write(state.read() | sound::STOCK) };
    result
}

/// The decoder with these seven words.
fn decoder_call(words: &[usize; 7]) -> i32 {
    // SAFETY: `sub_2c90`, cdecl, called with the words of a call the game
    // made on the voice thread that made it, or on the worker with the
    // worker's own stream, buffer and state int.
    let decoder: Decoder = unsafe { std::mem::transmute(DECODER.load(Ordering::Acquire)) };
    // SAFETY: as above.
    unsafe {
        decoder(
            words[0], words[1], words[2], words[3], words[4], words[5], words[6],
        )
    }
}

/// A play's first call while the chime's gate or the latch is set: a voice
/// that reads one of the sounds' checked Ogg bytes, with its gate open,
/// the stock arguments and a stream of the sound's, is served the sound's
/// shortened length from its start; anything else plays stock.
fn first(voice: usize, words: &[usize; 7], state: *mut u32) -> i32 {
    let started = Instant::now();
    let data = read_word(voice + 8);
    let ogg = data.and_then(|data| read_word(data + 0x14));
    let Some(index) = ogg.and_then(|ogg| {
        ADDRESS.iter().position(|address| {
            let address = address.load(Ordering::Acquire);
            address != 0 && address == ogg
        })
    }) else {
        return stock(words, state);
    };
    let frame = FRAMES.load(Ordering::Acquire);
    let (factor, gate_at) = if index == CHIME {
        let factor = GATE.take(frame);
        (factor, GATE_AT.load(Ordering::Acquire))
    } else {
        (LATCH.factor(frame), 0)
    };
    let Some((factor, length)) = factor.and_then(|f| Some((f, sound::length_index(f)?))) else {
        return stock(words, state);
    };
    let sound = &SOUNDS[index];
    let size = data.and_then(|data| read_word(data + 0x10));
    if size != usize::try_from(sound.ogg_bytes).ok()
        || !sound::stock_args(words)
        || !stream_is(words[0], sound)
    {
        fail(index, "the decode call or stream is not the sound's");
        return stock(words, state);
    }
    match STATE[index].load(Ordering::Acquire) {
        READY => {}
        FAILED => return stock(words, state),
        _ => {
            stock_reason(index, "its lengths were not ready at its first gated play");
            return stock(words, state);
        }
    }
    let result = serve(words, state, index, length, 0);
    served(index, factor, started.elapsed(), gate_at);
    result
}

/// The stream is mono at the sound's rate.
fn stream_is(vf: usize, sound: &Sound) -> bool {
    // SAFETY: `sub_2c50`, cdecl, with an open stream and link -1, on the
    // thread that reads it.
    let info: Info = unsafe { std::mem::transmute(BASE.load(Ordering::Acquire) + INFO) };
    // SAFETY: as above.
    let record = unsafe { info(vf, -1) };
    let word = |at: usize| read_word(record + at).and_then(|w| u32::try_from(w).ok());
    record != 0
        && matches!((word(4), word(8)), (Some(channels), Some(rate)) if sound::stream_matches(sound, channels, rate))
}

/// The next slice of `sound` at `length` for this call, the state int
/// moved past it ([`sound::serve`]); 0 once it is spent.
fn serve(words: &[usize; 7], state: *mut u32, sound: usize, length: usize, cursor: u32) -> i32 {
    let Some(bytes) = SHORT
        .get(sound)
        .and_then(|lengths| lengths.get(length))
        .and_then(OnceLock::get)
    else {
        return 0;
    };
    let asked = u32::try_from(words[2]).unwrap_or(0);
    let (from, count, next) = sound::serve(sound, length, cursor, bytes.len(), asked);
    if count > 0 {
        let buffer: *mut u8 = ptr::with_exposed_provenance_mut(words[1]);
        // SAFETY: the call's buffer holds the `words[2]` bytes the caller
        // asked for (`sub_2c90`'s length), and `count` is at most that.
        unsafe { ptr::copy_nonoverlapping(bytes[from..].as_ptr(), buffer, count) };
        // SAFETY: the play's state int (`decide`).
        unsafe { state.write(next) };
    }
    i32::try_from(count).unwrap_or(0)
}

/// `run` with SSE and x87 set as a fresh Windows thread has them (every
/// exception masked, round to nearest, no flush to zero; x87 53-bit
/// precision), then the caller's put back: the transform's floating point
/// is the same whatever the thread had set.
fn with_float_control<R>(run: impl FnOnce() -> R) -> R {
    let (new_mxcsr, new_x87) = (0x1f80_u32, 0x027f_u16);
    let (mut mxcsr, mut x87) = (0_u32, 0_u16);
    // SAFETY: stores of the two control words to locals, then loads of
    // the constants; no memory but these is touched.
    unsafe {
        asm!(
            "stmxcsr [{mxcsr}]",
            "fnstcw [{x87}]",
            "ldmxcsr [{new_mxcsr}]",
            "fldcw [{new_x87}]",
            mxcsr = in(reg) &raw mut mxcsr,
            x87 = in(reg) &raw mut x87,
            new_mxcsr = in(reg) &raw const new_mxcsr,
            new_x87 = in(reg) &raw const new_x87,
            options(nostack, preserves_flags),
        );
    }
    let result = run();
    // SAFETY: loads of the words stored above.
    unsafe {
        asm!(
            "ldmxcsr [{mxcsr}]",
            "fldcw [{x87}]",
            mxcsr = in(reg) &raw const mxcsr,
            x87 = in(reg) &raw const x87,
            options(nostack, preserves_flags, readonly),
        );
    }
    result
}
