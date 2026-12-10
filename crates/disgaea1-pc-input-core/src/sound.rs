//! The long sounds of a Geo sequence at 2x or 4x played shortened with
//! their pitch kept ([`crate::shorten`]): which sounds ([`SOUNDS`]), where
//! the game decodes a sound, how each is recognised, the gates and the
//! per-play state. The hooks that use this module are in `windows::sound`
//! and `windows::geo`.
//!
//! The game keeps its sound effects Ogg Vorbis encoded in memory and decodes
//! each play on the voice's own thread (`sub_36040` or `sub_36870`), 4096
//! bytes a call, through `sub_2c90(vf, buf, 0x1000, 0, 2, 1, &state)` (cdecl;
//! EDI the voice; the PCM bytes returned, 0 at the end), whose output goes to
//! OpenAL (read in the game's code and measured live; the crate's README
//! names the record). A menu launch points both of those decode calls at a
//! hook. The hook makes the stock call unchanged, except on the first call
//! of a play whose voice reads one of [`SOUNDS`]' Ogg bytes while its gate
//! is open: that play is served the shortened sound instead, made ahead of
//! time from the same bytes. The rank-up chime keeps its own gate, set by
//! the gauge's chime call (RVA 0x4567b) with the factor, only in a Geo
//! sequence at 2x or 4x ([`crate::geo::chime_factor`]); the next chime voice
//! takes it. The other sounds share one [`Latch`], held open by the Geo
//! sequence at 2x or 4x frame by frame.
//!
//! The play's state int, which the caller zeroes before each play (RVA
//! 0x363ad, 0x36bdd) and passes only to the decoder, holds the hook's
//! choice: [`SUBSTITUTE`] with the sound, the length and a byte cursor, or
//! [`STOCK`], marked after every stock call so a later call of the same play
//! is never taken for a first one.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::modmenu::Memory;
use crate::shorten::{Level, Noise, Settings};

/// The decoder (`sub_2c90`).
pub(crate) const DECODE: usize = 0x2c90;
/// The two decode calls, one in each voice thread routine, and their stock
/// bytes as the specimen holds them (`e8 rel32` to RVA 0x2c90).
pub(crate) const DECODE_SITES: [(usize, [u8; 5]); 2] = [
    (0x3_646a, [0xe8, 0x21, 0xc8, 0xfc, 0xff]),
    (0x3_6c9a, [0xe8, 0xf1, 0xbf, 0xfc, 0xff]),
];
/// The arguments every stock decode call passes after `vf` and `buf`: the
/// length, little-endian, 16-bit words, signed.
pub(crate) const DECODE_ARGS: [usize; 4] = [0x1000, 0, 2, 1];

/// A decode call's seven stack words are the stock ones the sounds are made
/// with ([`DECODE_ARGS`] after `vf` and `buf`).
pub(crate) fn stock_args(words: &[usize; 7]) -> bool {
    words[2..6] == DECODE_ARGS
}
/// The pointer to bank 0's pack (VA 0x749aa0: an 8-byte slot a bank, bank
/// `n` at + 8n; RVA 0xde16f reads it). The pack holds the bank's bytes at +
/// 4, its member count at + 8 and its directory at + 0x10: rows of 0x30
/// bytes, a NUL-terminated name in the first 0x28, the size at + 0x28 and
/// the offset from the bytes at + 0x2c.
pub(crate) const BANK_SLOT: usize = 0x34_9aa0;
const ROW_SIZE: usize = 0x30;
const NAME_SIZE: usize = 0x28;
/// More rows than this is not a bank (bank 2, the largest, has 107).
const MAX_ROWS: usize = 1024;

/// One long sound: its bank member, the SHA-256 of the member's Ogg bytes
/// as the stock archive holds them, what their decode is (mono, `rate`,
/// `samples` 16-bit samples) and the settings it is shortened with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Sound {
    /// The game's sound id, for the log.
    pub(crate) id: u32,
    pub(crate) bank: usize,
    pub(crate) name: &'static [u8],
    pub(crate) ogg_bytes: u32,
    pub(crate) ogg_sha256: [u8; 32],
    pub(crate) samples: usize,
    pub(crate) settings: Settings,
}

/// The rank-up chime's place in [`SOUNDS`].
pub(crate) const CHIME: usize = 0;

/// Settings every row shares: the chime's analysis (a 2048-point transform
/// every 256 samples at 22,050 Hz, peaks within 70 dB of the loudest, at
/// most 60 a frame, tracks continued within 12 Hz) and its 25 ms level
/// window.
const SHARED: Settings = Settings {
    rate: 22_050,
    attack: 0,
    xfade: 220,
    fft: 2048,
    hop: 256,
    floor_db: -70.0,
    max_peaks: 60,
    track_hz: 12.0,
    min_frames: 0,
    noise: None,
    level: Level::Ceiling,
    level_window: 551,
};

/// The stochastic part of a noise-like sound: the residual's envelope in
/// sections of `band_bins` bins (86 Hz at each row's transform),
/// synthesised every 64 samples; the generator's seed is the id times 16
/// plus the factor.
const fn noise(id: u32, band_bins: usize) -> Noise {
    Noise {
        band_bins,
        hop_out: 64,
        id,
    }
}

/// The long sounds a Geo sequence plays, and how each is shortened: the
/// opening kept (`attack`, its last `xfade` the cross-fade; the first local
/// loudness maximum, Glover 2013), the rest rebuilt as sines, plus noise for
/// the noise-like explosions, chain and tile flip, levelled by the chime's
/// ceiling rule or, for the sounds whose stock decode reaches the 16-bit
/// rails, clipped to them as stock is. The chime's row is the 2026-11-29
/// pick unchanged; the others are the 2026-12-04 ear test's.
pub(crate) const SOUNDS: [Sound; 6] = [
    Sound {
        id: 0x18,
        bank: 0,
        name: b"00_23.OGG",
        ogg_bytes: 11_503,
        ogg_sha256: hex32("c20a067f0d188bd53160b82c6a869a375398f5b7f471aba41962abe71a9ee068"),
        samples: 37_617,
        settings: Settings {
            attack: 4851,
            ..SHARED
        },
    },
    Sound {
        id: 0x132,
        bank: 0,
        name: b"03_06.OGG",
        ogg_bytes: 15_706,
        ogg_sha256: hex32("29dbdfd180ce10e9204b3902f70955ab4393cc7334a4c6b5b427ad77fbdc37e0"),
        samples: 52_728,
        settings: Settings {
            attack: 2820,
            noise: Some(noise(0x132, 8)),
            level: Level::Rails,
            ..SHARED
        },
    },
    Sound {
        id: 0x390,
        bank: 1,
        name: b"09_12.OGG",
        ogg_bytes: 13_398,
        ogg_sha256: hex32("707c82ee09231b2409ae47b789e9349ee18e49cf073c55645f1543389ad19c27"),
        samples: 42_875,
        settings: Settings {
            attack: 5359,
            noise: Some(noise(0x390, 8)),
            level: Level::Rails,
            ..SHARED
        },
    },
    Sound {
        id: 0x135,
        bank: 1,
        name: b"03_09.OGG",
        ogg_bytes: 10_291,
        ogg_sha256: hex32("3532c45129b8abaefd2380e06c11888667c9c173ea1679d0045a4c71066e6bd9"),
        samples: 28_034,
        settings: Settings {
            attack: 801,
            fft: 4096,
            min_frames: 8,
            noise: Some(noise(0x135, 16)),
            level: Level::Rails,
            ..SHARED
        },
    },
    Sound {
        id: 0x136,
        bank: 1,
        name: b"03_10.OGG",
        ogg_bytes: 10_794,
        ogg_sha256: hex32("0e62f7ae5da16bfa4dd837038868f7e0c55da869f4bc5f46ef9ac11f3099521b"),
        samples: 32_562,
        settings: Settings {
            attack: 1180,
            noise: Some(noise(0x136, 8)),
            level: Level::Rails,
            ..SHARED
        },
    },
    Sound {
        id: 0x34,
        bank: 0,
        name: b"00_52.OGG",
        ogg_bytes: 10_891,
        ogg_sha256: hex32("166a3ad801c531994f9bdc20ede1d12a7eb444b24c13a0a590927dcb3ea55d85"),
        samples: 47_411,
        settings: Settings {
            rate: 48_000,
            attack: 5926,
            xfade: 480,
            fft: 4096,
            hop: 512,
            level_window: 1200,
            ..SHARED
        },
    },
];

/// 64 hex digits as 32 bytes, at compile time.
const fn hex32(text: &str) -> [u8; 32] {
    const fn digit(byte: u8) -> u8 {
        match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            _ => panic!("not a lower-case hex digit"),
        }
    }
    let text = text.as_bytes();
    assert!(text.len() == 64, "not 64 hex digits");
    let mut out = [0; 32];
    let mut i = 0;
    while i < 32 {
        out[i] = digit(text[2 * i]) << 4 | digit(text[2 * i + 1]);
        i += 1;
    }
    out
}

/// The two lengths a sound is made at: half and a quarter.
pub(crate) const LENGTHS: usize = 2;

/// [`LENGTHS`]' index for a factor: 2 is 0, 4 is 1, anything else none.
pub(crate) const fn length_index(factor: u32) -> Option<usize> {
    match factor {
        2 => Some(0),
        4 => Some(1),
        _ => None,
    }
}

/// The factor of a length index.
pub(crate) const fn factor(length: usize) -> u32 {
    if length == 0 { 2 } else { 4 }
}

/// The play's state int: served a shortened sound, the sound in
/// [`SOUND_SHIFT`], the length in [`LENGTH_BIT`] and the byte cursor in
/// [`CURSOR_MASK`].
pub(crate) const SUBSTITUTE: u32 = 1 << 31;
/// The play's state int: the stock decoder has run for this play.
pub(crate) const STOCK: u32 = 1 << 30;
const SOUND_SHIFT: u32 = 25;
const SOUND_MASK: u32 = 0x1f;
const LENGTH_BIT: u32 = 1 << 24;
const CURSOR_MASK: u32 = LENGTH_BIT - 1;

/// A substituted play's state int: `cursor` bytes into `sound` at
/// `length`.
pub(crate) const fn substituted(sound: usize, length: usize, cursor: u32) -> u32 {
    // The index masked to its five bits first: the cast keeps all of them.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "masked to five bits before the cast"
    )]
    let sound = ((sound & SOUND_MASK as usize) as u32) << SOUND_SHIFT;
    let length = if length == 0 { 0 } else { LENGTH_BIT };
    SUBSTITUTE | sound | length | (cursor & CURSOR_MASK)
}

/// What one decode call does, from the play's state int.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Call {
    /// A substituted play: serve `sound` at `length` from `cursor` bytes.
    Serve {
        sound: usize,
        length: usize,
        cursor: u32,
    },
    /// The first call of a play: the hook may take a gate.
    First,
    /// Any other call: the stock decoder.
    Stock,
}

/// The call a decode with this state int is.
pub(crate) const fn call(state: u32) -> Call {
    if state & SUBSTITUTE != 0 {
        let sound = ((state >> SOUND_SHIFT) & SOUND_MASK) as usize;
        if state & STOCK == 0 && sound < SOUNDS.len() {
            Call::Serve {
                sound,
                length: if state & LENGTH_BIT == 0 { 0 } else { 1 },
                cursor: state & CURSOR_MASK,
            }
        } else {
            Call::Stock
        }
    } else if state == 0 {
        Call::First
    } else {
        Call::Stock
    }
}

/// One served slice of `sound` at `length`: the bytes `[from, from +
/// count)` of its `total` bytes, for a call that asks for at most `asked`,
/// and the state int after it. Zero bytes once they are spent: the voice's
/// loop then waits for its OpenAL source to stop and ends the play as stock
/// does.
pub(crate) fn serve(
    sound: usize,
    length: usize,
    cursor: u32,
    total: usize,
    asked: u32,
) -> (usize, usize, u32) {
    let from = usize::try_from(cursor).map_or(total, |cursor| cursor.min(total));
    let asked = usize::try_from(asked).unwrap_or(0) & !1;
    let count = (total - from).min(asked);
    let next = u32::try_from(from + count).unwrap_or(CURSOR_MASK);
    (from, count, substituted(sound, length, next))
}

/// The gate a chime call sets and a chime voice takes, with the frame it
/// was set on: a gate older than [`GATE_FRAMES`] is dropped, not taken.
#[derive(Debug)]
pub(crate) struct Gate {
    word: AtomicU64,
}

/// Frames a set gate waits for its voice. The voice's first decode follows
/// the chime call within a frame (the 2026-11-29 run: rank-up at frame
/// 3796, the voice's first buffers at 3797); a stale gate is never taken by
/// a later chime, whose own rank-up is many frames after.
pub(crate) const GATE_FRAMES: u32 = 30;

impl Gate {
    pub(crate) const fn new() -> Self {
        Self {
            word: AtomicU64::new(0),
        }
    }

    /// Set the gate for a chime at `factor` (2 or 4), on frame `frame`; any
    /// other factor clears it.
    pub(crate) fn set(&self, factor: u32, frame: u32) {
        if length_index(factor).is_some() {
            self.word.store(
                u64::from(frame) << 32 | u64::from(factor),
                Ordering::Release,
            );
        } else {
            self.clear();
        }
    }

    /// Clear the gate: a chime requested now plays stock, so an earlier
    /// request's gate, still untaken, is not left for it.
    pub(crate) fn clear(&self) {
        self.word.store(0, Ordering::Release);
    }

    /// Whether the gate is set, fresh or stale: the decode hook's one load
    /// before it reads a voice.
    pub(crate) fn armed(&self) -> bool {
        self.word.load(Ordering::Acquire) != 0
    }

    /// Take the gate on frame `frame`: its factor, or None when it is clear
    /// or stale. Either way it is clear afterwards.
    pub(crate) fn take(&self, frame: u32) -> Option<u32> {
        let word = self.word.swap(0, Ordering::AcqRel);
        let factor = u32::try_from(word & 0xffff_ffff).ok()?;
        let set = u32::try_from(word >> 32).ok()?;
        (length_index(factor).is_some() && frame.wrapping_sub(set) <= GATE_FRAMES).then_some(factor)
    }
}

/// The Geo sequence's latch for the sounds other than the chime: set with
/// the factor on every frame of a sequence at 2x or 4x (the chain hook and
/// the per-frame hook), open for [`LATCH_FRAMES`] after the last. Unlike
/// the chime's gate it is not taken: every long sound the sequence starts
/// is shortened.
#[derive(Debug)]
pub(crate) struct Latch {
    word: AtomicU64,
}

/// Frames the latch stays open after it was last set: the frame a sound is
/// started on and the one its voice's first decode may fall in.
pub(crate) const LATCH_FRAMES: u32 = 2;

impl Latch {
    pub(crate) const fn new() -> Self {
        Self {
            word: AtomicU64::new(0),
        }
    }

    /// Open the latch at `factor` (2 or 4) on frame `frame`; any other
    /// factor closes it. True when it was closed before: a new sequence.
    pub(crate) fn set(&self, factor: u32, frame: u32) -> bool {
        let new = if length_index(factor).is_some() {
            u64::from(frame) << 32 | u64::from(factor)
        } else {
            0
        };
        let old = self.word.swap(new, Ordering::AcqRel);
        new != 0 && Self::open_at(old, frame).is_none()
    }

    /// Close the latch: no sound is shortened until it is set again.
    pub(crate) fn close(&self) {
        self.word.store(0, Ordering::Release);
    }

    /// The factor on frame `frame`, or None when the latch is closed.
    pub(crate) fn factor(&self, frame: u32) -> Option<u32> {
        Self::open_at(self.word.load(Ordering::Acquire), frame)
    }

    fn open_at(word: u64, frame: u32) -> Option<u32> {
        let factor = u32::try_from(word & 0xffff_ffff).ok()?;
        let set = u32::try_from(word >> 32).ok()?;
        (length_index(factor).is_some() && frame.wrapping_sub(set) <= LATCH_FRAMES)
            .then_some(factor)
    }
}

/// Why [`member_address`] found no bytes for a sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lookup {
    /// The bank is not loaded, its directory is not one, or it holds no
    /// member of the sound's name: it may be loaded later.
    Absent,
    /// The member is there and its size is not the stock sound's.
    Size,
}

/// Where a sound's Ogg bytes are: its member's address, read through
/// `memory` at absolute addresses from its bank's slot (`BANK_SLOT` plus 8
/// a bank, from `base`), when the member of the sound's name has the
/// sound's size.
pub(crate) fn member_address(
    memory: &mut impl Memory,
    base: usize,
    sound: &Sound,
) -> Result<usize, Lookup> {
    member_row(memory, base, sound).ok_or(Lookup::Absent)?
}

/// [`member_address`]'s directory walk: None when the member is not found,
/// else the member's address or its wrong size.
fn member_row(
    memory: &mut impl Memory,
    base: usize,
    sound: &Sound,
) -> Option<Result<usize, Lookup>> {
    fn word(memory: &mut impl Memory, address: usize) -> Option<usize> {
        let mut bytes = [0; 4];
        memory
            .read(address, &mut bytes)
            .then(|| usize::try_from(u32::from_le_bytes(bytes)).ok())
            .flatten()
    }
    let slot = base
        .checked_add(BANK_SLOT)?
        .checked_add(sound.bank.checked_mul(8)?)?;
    let pack = word(memory, slot).filter(|&pack| pack != 0)?;
    let bytes = word(memory, pack.checked_add(4)?).filter(|&bytes| bytes != 0)?;
    let count = word(memory, pack.checked_add(8)?).filter(|&count| count <= MAX_ROWS)?;
    let rows = word(memory, pack.checked_add(0x10)?).filter(|&rows| rows != 0)?;
    let length = count.checked_mul(ROW_SIZE)?;
    let mut table = Vec::new();
    table.try_reserve_exact(length).ok()?;
    table.resize(length, 0);
    if !memory.read(rows, &mut table) {
        return None;
    }
    let row = table.as_chunks::<ROW_SIZE>().0.iter().find(|row| {
        let name = &row[..NAME_SIZE];
        let end = name.iter().position(|&byte| byte == 0).unwrap_or(NAME_SIZE);
        &name[..end] == sound.name
    })?;
    let field = |at: usize| u32::from_le_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]]);
    if field(NAME_SIZE) != sound.ogg_bytes {
        return Some(Err(Lookup::Size));
    }
    bytes
        .checked_add(usize::try_from(field(NAME_SIZE + 4)).ok()?)
        .map(Ok)
}

/// A stream's info is the sound's: mono at its rate.
pub(crate) const fn stream_matches(sound: &Sound, channels: u32, rate: u32) -> bool {
    channels == 1 && rate == sound.settings.rate
}

/// `bytes` of a whole decode as samples, when it is the sound's length
/// (None too when the allocation fails).
pub(crate) fn decoded_samples(sound: &Sound, bytes: &[u8]) -> Option<Vec<i16>> {
    if bytes.len() != 2 * sound.samples {
        return None;
    }
    let mut samples = Vec::new();
    samples.try_reserve_exact(sound.samples).ok()?;
    samples.extend(
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair)),
    );
    Some(samples)
}

/// Samples as the little-endian bytes the decoder returns (None when the
/// allocation fails).
pub(crate) fn sample_bytes(samples: &[i16]) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(2 * samples.len()).ok()?;
    bytes.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    Some(bytes)
}

/// The read position of an in-memory Ogg stream the game's Vorbis code
/// reads through callbacks, as the game's own memory stream moves it (read
/// RVA 0x35f20, seek 0x35fb0, tell 0x36010): read copies what is left up to
/// `size * count` bytes, returns the bytes copied and leaves the position
/// at the end of them (at the end, from a position past it, where the
/// game's would copy a negative count: none here); seek from the start (0)
/// or the position (1) moves by the offset, from the end (2) goes to the
/// end whatever the offset; tell is the position's low 32 bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Cursor {
    pub(crate) position: u64,
    pub(crate) total: u64,
}

impl Cursor {
    /// The bytes `[from, from + count)` a read of `size * count` takes, and
    /// the position after.
    pub(crate) fn read(&mut self, size: usize, count: usize) -> (usize, usize) {
        let asked = u64::try_from(size.saturating_mul(count)).unwrap_or(u64::MAX);
        let from = self.position.min(self.total);
        let taken = asked.min(self.total - from);
        self.position = from + taken;
        (
            usize::try_from(from).unwrap_or(0),
            usize::try_from(taken).unwrap_or(0),
        )
    }

    /// A seek; the new position's low 32 bits, as the game's returns.
    pub(crate) fn seek(&mut self, offset: i64, whence: i32) -> i32 {
        match whence {
            0 => self.position = offset.cast_unsigned(),
            1 => self.position = self.position.wrapping_add(offset.cast_unsigned()),
            2 => self.position = self.total,
            _ => {}
        }
        self.tell()
    }

    /// The position's low 32 bits.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the low 32 bits, as the game's tell returns"
    )]
    pub(crate) const fn tell(self) -> i32 {
        (self.position as u32).cast_signed()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BANK_SLOT, CHIME, Call, Cursor, DECODE, DECODE_SITES, GATE_FRAMES, Gate, LATCH_FRAMES,
        LENGTHS, Latch, Lookup, SOUNDS, STOCK, SUBSTITUTE, call, decoded_samples, factor,
        length_index, member_address, sample_bytes, serve, stock_args, stream_matches, substituted,
    };
    use crate::modmenu::Memory;
    use crate::shorten::{Level, target_length};

    /// The `call rel32` at `base + rva` that reaches `base + target`.
    fn call_bytes(base: usize, rva: usize, target: usize) -> [u8; 5] {
        let at = base.wrapping_add(rva).wrapping_add(5);
        let rel = base.wrapping_add(target).wrapping_sub(at).to_le_bytes();
        [0xe8, rel[0], rel[1], rel[2], rel[3]]
    }

    /// 24 bytes of `dis1_st.exe` (SHA-256 61328136…297d1) from 8 before each
    /// decode site, read with `xxd -s <RVA - 0xc00 - 8> -l 24 -p`.
    const SPECIMEN: [(usize, &str); 2] = [
        (0x3_646a, "8d84248400000050e821c8fcff8bf083c41c85f67f4d807c"),
        (0x3_6c9a, "8d84248400000050e8f1bffcff8bf083c41c85f67f4d807c"),
    ];

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn both_decode_sites_are_calls_of_the_decoder_in_the_specimen() {
        for ((rva, stock), (window_rva, window)) in DECODE_SITES.iter().zip(SPECIMEN) {
            assert_eq!(*rva, window_rva);
            // The specimen's bytes at the site are the transcribed ones.
            assert_eq!(hex(window)[8..13], stock[..]);
            // Each is `call rel32` to RVA 0x2c90 from the end of its five
            // bytes, at the preferred base and at a moved one.
            for base in [0x40_0000, 0x86_0000] {
                assert_eq!(call_bytes(base, *rva, DECODE), *stock, "{rva:#x}");
            }
            // A site one byte off, or a different callee, is not these bytes.
            assert_ne!(call_bytes(0x40_0000, rva + 1, DECODE), *stock);
            assert_ne!(call_bytes(0x40_0000, *rva, DECODE + 0x10), *stock);
        }
        // The two routines' calls take the voice in EDI and pass &state as the
        // seventh word: the same seven pushes before each (RVA 0x3644a..0x36469,
        // 0x36c7a..0x36c99) end in `lea eax, [esp+0x84]; push eax`.
        assert_eq!(&hex(SPECIMEN[0].1)[..8], &hex(SPECIMEN[1].1)[..8]);
    }

    #[test]
    fn only_a_stock_shaped_decode_call_is_taken() {
        assert!(stock_args(&[
            0x19f0_0000,
            0x19f1_0000,
            0x1000,
            0,
            2,
            1,
            0x19f2_0000
        ]));
        assert!(!stock_args(&[0, 0, 0x800, 0, 2, 1, 0]), "another length");
        assert!(!stock_args(&[0, 0, 0x1000, 1, 2, 1, 0]), "big-endian");
        assert!(!stock_args(&[0, 0, 0x1000, 0, 1, 1, 0]), "8-bit");
        assert!(!stock_args(&[0, 0, 0x1000, 0, 2, 0, 0]), "unsigned");
    }

    /// One row of the table as the test reads it.
    type Row = (
        u32,
        usize,
        &'static [u8],
        usize,
        usize,
        usize,
        bool,
        Level,
        usize,
        usize,
    );

    /// The table: the 2026-12-04 ear test's rows (its `params.json`; the
    /// lengths there at 2x and 4x), the chime's as it was.
    #[test]
    fn the_table_is_the_ear_tests() {
        let rows: Vec<_> = SOUNDS
            .iter()
            .map(|sound| {
                (
                    sound.id,
                    sound.bank,
                    sound.name,
                    sound.samples,
                    sound.settings.attack,
                    sound.settings.xfade,
                    sound.settings.noise.is_some(),
                    sound.settings.level,
                    target_length(sound.samples, 2),
                    target_length(sound.samples, 4),
                )
            })
            .collect();
        let expected: [Row; 6] = [
            (
                0x18,
                0,
                b"00_23.OGG",
                37_617,
                4851,
                220,
                false,
                Level::Ceiling,
                18_808,
                9404,
            ),
            (
                0x132,
                0,
                b"03_06.OGG",
                52_728,
                2820,
                220,
                true,
                Level::Rails,
                26_364,
                13_182,
            ),
            (
                0x390,
                1,
                b"09_12.OGG",
                42_875,
                5359,
                220,
                true,
                Level::Rails,
                21_438,
                10_719,
            ),
            (
                0x135,
                1,
                b"03_09.OGG",
                28_034,
                801,
                220,
                true,
                Level::Rails,
                14_017,
                7008,
            ),
            (
                0x136,
                1,
                b"03_10.OGG",
                32_562,
                1180,
                220,
                true,
                Level::Rails,
                16_281,
                8140,
            ),
            (
                0x34,
                0,
                b"00_52.OGG",
                47_411,
                5926,
                480,
                false,
                Level::Ceiling,
                23_706,
                11_853,
            ),
        ];
        assert_eq!(rows, expected);
        assert_eq!(SOUNDS[CHIME].id, 0x18);
    }

    /// The table's analysis settings, seeds and pinned hashes.
    #[test]
    fn each_row_has_its_transform_seed_and_hash() {
        // The seeds: the id times 16 plus the factor (0x132: 4898 at 2x),
        // each noisy row's id its own.
        let noise = SOUNDS[1].settings.noise.unwrap();
        assert_eq!(noise.id * 16 + 2, 4898);
        for sound in SOUNDS {
            if let Some(noise) = sound.settings.noise {
                assert_eq!(noise.id, sound.id);
            }
        }
        // The transforms: the chime's at 22,050 Hz; 0x34's of the same
        // durations at 48 kHz; 0x135's twice as long at the same hop, its
        // envelope sections the same 86 Hz, and its tracks shorter than 8
        // frames left to the noise part (its hum steadier).
        let shapes: Vec<_> = SOUNDS
            .iter()
            .map(|sound| {
                let s = sound.settings;
                let noise = s.noise.map(|noise| (noise.band_bins, noise.hop_out));
                (s.rate, s.fft, s.hop, s.level_window, s.min_frames, noise)
            })
            .collect();
        assert_eq!(
            shapes,
            [
                (22_050, 2048, 256, 551, 0, None),
                (22_050, 2048, 256, 551, 0, Some((8, 64))),
                (22_050, 2048, 256, 551, 0, Some((8, 64))),
                (22_050, 4096, 256, 551, 8, Some((16, 64))),
                (22_050, 2048, 256, 551, 0, Some((8, 64))),
                (48_000, 4096, 512, 1200, 0, None),
            ]
        );
        for sound in SOUNDS {
            let s = sound.settings;
            assert_eq!((s.floor_db, s.max_peaks, s.track_hz), (-70.0, 60, 12.0));
        }
        // The pinned hashes are distinct and their text round-trips: every
        // byte of the six, in table order, under 64-bit FNV-1a worked out
        // apart from the table.
        assert_eq!(SOUNDS[CHIME].ogg_sha256[..4], [0xc2, 0x0a, 0x06, 0x7f]);
        assert_eq!(SOUNDS[5].ogg_sha256[28..], [0x3e, 0xa5, 0x5d, 0x85]);
        let fnv = SOUNDS
            .iter()
            .flat_map(|sound| sound.ogg_sha256)
            .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
            });
        assert_eq!(fnv, 0x5aec_ae1a_fece_4a7f);
        for (i, a) in SOUNDS.iter().enumerate() {
            for b in &SOUNDS[i + 1..] {
                assert_ne!(a.ogg_sha256, b.ogg_sha256);
            }
        }
    }

    #[test]
    fn a_play_is_first_then_stock_or_substituted_to_its_end() {
        assert_eq!(call(0), Call::First);
        assert_eq!(call(STOCK), Call::Stock);
        // The decoder writes the stream's link (0 here) to the int on every
        // stock call; the hook marks it afterwards, so it stays non-zero.
        assert_eq!(call(7), Call::Stock);
        for sound in 0..SOUNDS.len() {
            for length in 0..LENGTHS {
                let state = substituted(sound, length, 4096);
                assert_ne!(state, 0);
                assert_eq!(
                    call(state),
                    Call::Serve {
                        sound,
                        length,
                        cursor: 4096
                    }
                );
            }
        }
        // A sound past the table, or both marks, is stock.
        assert_eq!(call(substituted(SOUNDS.len(), 0, 0)), Call::Stock);
        assert_eq!(call(SUBSTITUTE | STOCK), Call::Stock);
        assert_eq!((length_index(2), length_index(4)), (Some(0), Some(1)));
        assert_eq!((length_index(1), length_index(3)), (None, None));
        assert_eq!((factor(0), factor(1)), (2, 4));
    }

    #[test]
    fn a_substitute_is_served_in_the_slices_asked_then_nothing() {
        let total = 2 * 13_182;
        let mut state = substituted(1, 1, 0);
        let mut served = 0;
        let mut calls = 0;
        loop {
            let Call::Serve {
                sound,
                length,
                cursor,
            } = call(state)
            else {
                panic!("a substituted play stays substituted");
            };
            assert_eq!((sound, length), (1, 1));
            let (from, count, next) = serve(sound, length, cursor, total, 0x1000);
            assert_eq!(from, served);
            served += count;
            state = next;
            calls += 1;
            if count == 0 {
                break;
            }
            assert!(count <= 0x1000 && count % 2 == 0);
        }
        assert_eq!((served, calls), (total, 8));
        // Spent stays spent.
        let Call::Serve { cursor, .. } = call(state) else {
            panic!();
        };
        assert_eq!(serve(1, 1, cursor, total, 0x1000).1, 0);
        // A cursor past the end, or an odd ask, never reads out of bounds.
        assert_eq!(serve(0, 0, 1 << 23, 10, 0x1000).1, 0);
        assert_eq!(serve(0, 0, 0, 10, 7).1, 6);
    }

    #[test]
    fn the_gate_is_taken_once_and_only_while_fresh() {
        let gate = Gate::new();
        assert!(!gate.armed());
        assert_eq!(gate.take(5), None);
        gate.set(4, 100);
        assert!(gate.armed());
        assert_eq!(gate.take(101), Some(4));
        assert!(!gate.armed());
        assert_eq!(gate.take(101), None, "a second chime voice finds it clear");
        gate.set(2, 100);
        assert_eq!(gate.take(100 + GATE_FRAMES), Some(2));
        gate.set(2, 100);
        assert_eq!(gate.take(101 + GATE_FRAMES), None, "stale");
        // 30 frames, half a second.
        assert_eq!(GATE_FRAMES, 30);
        gate.set(2, 100);
        assert_eq!(gate.take(130), Some(2));
        gate.set(2, 100);
        assert_eq!(gate.take(131), None);
        assert_eq!(gate.take(101), None, "and dropped");
        // Only 2 and 4 set it; the frame counter may wrap.
        gate.set(1, 3);
        gate.set(3, 3);
        assert_eq!(gate.take(3), None);
        // A request that is not shortened clears an untaken gate.
        gate.set(4, 3);
        gate.set(1, 4);
        assert!(!gate.armed());
        gate.set(2, 3);
        gate.clear();
        assert_eq!(gate.take(4), None);
        gate.set(4, u32::MAX);
        assert_eq!(gate.take(2), Some(4));
    }

    #[test]
    fn the_latch_is_open_through_the_sequence_and_shortly_after() {
        let latch = Latch::new();
        assert_eq!(latch.factor(0), None);
        assert!(latch.set(4, 100), "the first frame starts a sequence");
        assert!(!latch.set(4, 100), "the chain and the tick on one frame");
        assert!(!latch.set(4, 101));
        // Read many times, it stays open: every sound is shortened.
        for _ in 0..3 {
            assert_eq!(latch.factor(101), Some(4));
        }
        assert_eq!(latch.factor(101 + LATCH_FRAMES), Some(4));
        assert_eq!(latch.factor(102 + LATCH_FRAMES), None);
        // Two frames after the last: open on 103, closed from 104.
        assert_eq!((latch.factor(103), latch.factor(104)), (Some(4), None));
        // A sequence after a gap is a new one.
        assert!(latch.set(2, 200));
        assert_eq!(latch.factor(200), Some(2));
        // 1x, or any other factor, closes it.
        assert!(!latch.set(1, 201));
        assert_eq!(latch.factor(201), None);
        assert!(latch.set(2, 202));
        // Closed while a sequence's sounds are found again, then set: a new
        // sequence.
        latch.close();
        assert_eq!(latch.factor(202), None);
        assert!(latch.set(2, 202));
        // Across the frame counter's wrap.
        assert!(latch.set(4, u32::MAX));
        assert_eq!(latch.factor(1), Some(4));
        assert!(!latch.set(4, 1));
    }

    /// A fake process: bank slots, packs and their directories.
    struct Process {
        bytes: Vec<(usize, u8)>,
    }

    impl Process {
        fn put(&mut self, at: usize, data: &[u8]) {
            for (i, &byte) in data.iter().enumerate() {
                self.bytes.retain(|(a, _)| *a != at + i);
                self.bytes.push((at + i, byte));
            }
        }

        fn word(&mut self, at: usize, value: u32) {
            self.put(at, &value.to_le_bytes());
        }

        /// Bank `bank` with these members (name, size, offset), the bank's
        /// bytes at `0x1650_0000` plus a megabyte a bank, sorted by name as
        /// the game keeps it.
        fn bank(&mut self, base: usize, bank: usize, members: &[(&[u8], u32, u32)]) {
            let (pack, rows) = (0x0200_0000 + bank * 0x1000, 0x0300_0000 + bank * 0x1_0000);
            let bytes = 0x1650_0000 + bank * 0x10_0000;
            self.word(base + BANK_SLOT + 8 * bank, u32::try_from(pack).unwrap());
            self.word(pack + 4, u32::try_from(bytes).unwrap());
            self.word(pack + 8, u32::try_from(members.len()).unwrap());
            self.word(pack + 0x10, u32::try_from(rows).unwrap());
            for (i, (name, size, offset)) in members.iter().enumerate() {
                let row = rows + i * 0x30;
                let mut field = [0_u8; 0x28];
                field[..name.len()].copy_from_slice(name);
                self.put(row, &field);
                self.word(row + 0x28, *size);
                self.word(row + 0x2c, *offset);
            }
        }
    }

    impl Memory for Process {
        fn read(&mut self, address: usize, bytes: &mut [u8]) -> bool {
            for (i, out) in bytes.iter_mut().enumerate() {
                let Some((_, byte)) = self.bytes.iter().find(|(a, _)| *a == address + i) else {
                    return false;
                };
                *out = *byte;
            }
            true
        }

        fn write(&mut self, _: usize, _: &[u8]) -> bool {
            false
        }
    }

    #[test]
    fn each_sound_is_found_by_name_in_its_own_bank() {
        let base = 0x86_0000;
        let mut process = Process { bytes: Vec::new() };
        process.bank(
            base,
            0,
            &[
                (b"00_22.OGG", 9000, 0x1_0000),
                (b"00_23.OGG", 11_503, 120_832),
                (b"00_52.OGG", 10_891, 200_000),
                (b"03_06.OGG", 15_706, 300_000),
            ],
        );
        process.bank(
            base,
            1,
            &[
                (b"03_09.OGG", 10_291, 4096),
                (b"03_10.OGG", 10_794, 20_480),
                (b"09_12.OGG", 13_398, 40_960),
            ],
        );
        let found: Vec<_> = SOUNDS
            .iter()
            .map(|sound| member_address(&mut process, base, sound))
            .collect();
        assert_eq!(
            found,
            [
                Ok(0x1650_0000 + 120_832),
                Ok(0x1650_0000 + 300_000),
                Ok(0x1660_0000 + 40_960),
                Ok(0x1660_0000 + 4096),
                Ok(0x1660_0000 + 20_480),
                Ok(0x1650_0000 + 200_000),
            ]
        );
        // The slot read at the loaded base, not the preferred one.
        assert_eq!(
            member_address(&mut process, 0x40_0000, &SOUNDS[CHIME]),
            Err(Lookup::Absent)
        );
        // A member in the other bank only is not found.
        let mut moved = Process { bytes: Vec::new() };
        moved.bank(base, 0, &[(b"09_12.OGG", 13_398, 0)]);
        moved.bank(base, 1, &[]);
        assert_eq!(
            member_address(&mut moved, base, &SOUNDS[2]),
            Err(Lookup::Absent)
        );
        // A name that only starts with it, a bank not loaded, a directory
        // too long: absent; the member at another size: its size.
        let mut renamed = Process { bytes: Vec::new() };
        renamed.bank(base, 0, &[(b"00_23.OGGX", 11_503, 0)]);
        assert_eq!(
            member_address(&mut renamed, base, &SOUNDS[CHIME]),
            Err(Lookup::Absent)
        );
        let mut resized = Process { bytes: Vec::new() };
        resized.bank(base, 0, &[(b"00_23.OGG", 11_504, 0)]);
        assert_eq!(
            member_address(&mut resized, base, &SOUNDS[CHIME]),
            Err(Lookup::Size)
        );
        process.word(base + BANK_SLOT + 8, 0);
        assert_eq!(
            member_address(&mut process, base, &SOUNDS[3]),
            Err(Lookup::Absent)
        );
        assert!(member_address(&mut process, base, &SOUNDS[1]).is_ok());
        process.word(0x0200_0008, 100_000);
        assert_eq!(
            member_address(&mut process, base, &SOUNDS[1]),
            Err(Lookup::Absent)
        );
    }

    #[test]
    fn only_a_sounds_whole_decode_is_taken() {
        let chime = &SOUNDS[CHIME];
        assert!(stream_matches(chime, 1, 22_050));
        assert!(!stream_matches(chime, 2, 22_050));
        assert!(!stream_matches(chime, 1, 48_000));
        assert!(stream_matches(&SOUNDS[5], 1, 48_000));
        assert!(!stream_matches(&SOUNDS[5], 1, 22_050));
        let samples: Vec<i16> = (0..chime.samples)
            .map(|i| i16::try_from(i % 300).unwrap() - 150)
            .collect();
        let bytes = sample_bytes(&samples).unwrap();
        assert_eq!(decoded_samples(chime, &bytes), Some(samples));
        assert_eq!(decoded_samples(chime, &bytes[2..]), None);
        assert_eq!(
            decoded_samples(chime, &[bytes.as_slice(), &[0, 0]].concat()),
            None
        );
        assert_eq!(decoded_samples(&SOUNDS[1], &bytes), None);
        assert_eq!(sample_bytes(&[-2, 258]), Some(vec![0xfe, 0xff, 2, 1]));
    }

    /// The memory stream the worker's Vorbis stream reads, as the game's
    /// callbacks move theirs.
    #[test]
    fn the_memory_stream_moves_as_the_games() {
        let mut cursor = Cursor {
            position: 0,
            total: 100,
        };
        assert_eq!(cursor.read(1, 30), (0, 30));
        assert_eq!(cursor.read(4, 10), (30, 40));
        assert_eq!(cursor.read(1, 4096), (70, 30));
        assert_eq!(cursor.read(1, 10), (100, 0));
        assert_eq!(cursor.seek(10, 0), 10);
        assert_eq!(cursor.seek(-4, 1), 6);
        assert_eq!(cursor.seek(-50, 2), 100, "the end, whatever the offset");
        assert_eq!(cursor.seek(5, 7), 100, "an unknown origin leaves it");
        // A position past the end reads nothing and stays put for tell.
        assert_eq!(cursor.seek(150, 0), 150);
        assert_eq!(cursor.read(1, 10), (100, 0));
        assert_eq!(cursor.tell(), 100);
        cursor.position = 0x1_0000_0005;
        assert_eq!(cursor.tell(), 5);
        // A product that overflows asks for everything left.
        cursor.position = 0;
        assert_eq!(cursor.read(usize::MAX, 2), (0, 100));
    }
}
