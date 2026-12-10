//! Disgaea PC offset-list archives: the format code only. The archive parser does no file I/O;
//! `disgaea1-ola` re-exports this crate and adds the command and its manifest files.
#![forbid(unsafe_code)]

mod cola;
mod scene;

pub use cola::{CHUNK_SIZE, Cola};
use std::fmt;

/// Plain member layout (COLA has separate framing).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    /// Absolute offsets, no IDs.
    Ola,
    /// Absolute offsets followed by a sprite ID per member.
    Sola,
    /// Sizes followed by an effect ID per aligned member.
    Km3,
    /// Four primary textures, optionally followed by four secondary textures.
    Scene,
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Ola => "ola",
            Self::Sola => "sola",
            Self::Km3 => "km3",
            Self::Scene => "scene",
        })
    }
}

/// Archive bytes and optional game ID, identified by position in the collection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Member<'a> {
    /// Sprite/effect ID for SOLA/KM3, absent for OLA and scene archives.
    pub id: Option<u16>,
    /// Full extent, including any bytes before the next member or end of input.
    pub data: &'a [u8],
}

/// First failing format check with its byte offset.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Error {
    /// Byte offset relative to the archive start.
    pub offset: usize,
    message: String,
}

impl Error {
    fn at(offset: usize, message: impl Into<String>) -> Self {
        Self {
            offset,
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "offset-list archive at {:#x}: {}",
            self.offset, self.message
        )
    }
}
impl std::error::Error for Error {}

/// A validated plain archive borrowing its payloads in index order.
#[derive(Debug)]
pub struct Archive<'a> {
    kind: Kind,
    members: Vec<Member<'a>>,
}

impl<'a> Archive<'a> {
    /// Read an explicitly selected layout. `SCRIPT.DAT`'s relative script
    /// pointers and u32 ID table are not plain OLA and are not accepted here.
    ///
    /// # Errors
    /// Returns an offset-aware error on an invalid table, padding or member extent.
    pub fn parse(bytes: &'a [u8], kind: Kind) -> Result<Self, Error> {
        if kind == Kind::Scene {
            return Ok(Self {
                kind,
                members: scene::parse(bytes)?,
            });
        }
        let count = word(bytes, 0)?;
        let base = if kind == Kind::Km3 { 8 } else { 4 };
        let row_size = if kind == Kind::Ola { 4 } else { 6 };
        let table_end = table_end(bytes, base, count, row_size)?;
        let align_end =
            align16(table_end).ok_or_else(|| Error::at(0, "aligned table size overflow"))?;
        let first_field = if kind == Kind::Km3 || count != 0 {
            4
        } else {
            0
        };
        let first = if first_field == 0 {
            bytes.len()
        } else {
            word(bytes, first_field)?
        };
        if first != align_end || first > bytes.len() {
            return Err(Error::at(
                first_field,
                format!(
                    "unsupported unaligned {kind} header: {first:#x}, expected {align_end:#x} within input"
                ),
            ));
        }
        if let Some(at) = bytes[table_end..first].iter().position(|&v| v != 0) {
            return Err(Error::at(
                table_end + at,
                format!("nonzero {kind} header padding"),
            ));
        }
        let mut members = Vec::new();
        members
            .try_reserve_exact(count)
            .map_err(|_| Error::at(0, "cannot allocate member directory"))?;
        let mut start = first;
        let id_base = base + count * 4;
        for index in 0..count {
            let at = base + 4 * index;
            let boundary = if kind == Kind::Km3 {
                let size = word(bytes, at)?;
                if size == 0 || !size.is_multiple_of(16) {
                    return Err(Error::at(
                        at,
                        "KM3 member size must be a positive multiple of 16",
                    ));
                }
                start
                    .checked_add(size)
                    .ok_or_else(|| Error::at(at, "member extent overflow"))?
            } else if index + 1 == count {
                bytes.len()
            } else {
                word(bytes, at + 4)?
            };
            let boundary_field = if kind == Kind::Km3 {
                at
            } else if index + 1 == count {
                bytes.len()
            } else {
                at + 4
            };
            let data = bytes.get(start..boundary).ok_or_else(|| {
                Error::at(
                    boundary_field,
                    "member end is before its start or outside the input",
                )
            })?;
            if !boundary.is_multiple_of(16) {
                return Err(Error::at(
                    boundary_field,
                    format!("unsupported unaligned {kind} member end {boundary:#x}"),
                ));
            }
            let id = if kind == Kind::Ola {
                None
            } else {
                let pos = id_base + index * 2;
                Some(u16::from_le_bytes([bytes[pos], bytes[pos + 1]]))
            };
            members.push(Member { id, data });
            start = boundary;
        }
        if start != bytes.len() {
            return Err(Error::at(start, "KM3 sizes do not consume the input"));
        }
        Ok(Self { kind, members })
    }

    /// Archive kind.
    #[must_use]
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// All members in order. Their indices, not IDs, are archive identities.
    #[must_use]
    pub fn entries(&self) -> &[Member<'a>] {
        &self.members
    }

    /// Member bytes by index.
    #[must_use]
    pub fn member(&self, index: usize) -> Option<&'a [u8]> {
        self.members.get(index).map(|entry| entry.data)
    }

    /// Exactly rewrite the unedited, validated input.
    ///
    /// # Errors
    /// Returns an error if the encoded size does not fit the platform or the format.
    pub fn write(&self) -> Result<Vec<u8>, Error> {
        encode(self.kind, &self.members)
    }
}

/// Encode a plain archive from indexed members. Offsets, sizes, header
/// alignment and count are derived. Supply complete member extents in
/// multiples of 16 bytes; the writer does not add member padding.
///
/// # Errors
/// Returns an error for incompatible IDs, unaligned extents, empty KM3 or
/// scene members, unsupported scene member counts or an unrepresentable size.
pub fn encode(kind: Kind, members: &[Member<'_>]) -> Result<Vec<u8>, Error> {
    if kind == Kind::Scene {
        return scene::encode(members);
    }
    let count = to_u32(members.len(), 0)?;
    let row_size = if kind == Kind::Ola { 4 } else { 6 };
    let base = if kind == Kind::Km3 { 8 } else { 4 };
    let header_end = members
        .len()
        .checked_mul(row_size)
        .and_then(|n| n.checked_add(base))
        .and_then(align16)
        .ok_or_else(|| Error::at(0, "archive table length overflow"))?;
    let mut end = header_end;
    for (index, m) in members.iter().enumerate() {
        let at = base + index * 4;
        if m.id.is_none() != (kind == Kind::Ola) {
            return Err(Error::at(
                at,
                format!("member {index} ID does not match {kind}"),
            ));
        }
        if kind == Kind::Km3 && m.data.is_empty() {
            return Err(Error::at(at, "KM3 member cannot be empty"));
        }
        if !m.data.len().is_multiple_of(16) {
            return Err(Error::at(
                at,
                format!(
                    "member {index} extent {} is not a multiple of 16",
                    m.data.len()
                ),
            ));
        }
        end = end
            .checked_add(m.data.len())
            .ok_or_else(|| Error::at(at, "archive length overflow"))?;
    }
    to_u32(end, 0)?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(end)
        .map_err(|_| Error::at(0, "cannot allocate encoded archive"))?;
    bytes.extend_from_slice(&count.to_le_bytes());
    if kind == Kind::Km3 {
        push_word(&mut bytes, header_end)?;
    }
    let mut cursor = header_end;
    for m in members {
        push_word(
            &mut bytes,
            if kind == Kind::Km3 {
                m.data.len()
            } else {
                cursor
            },
        )?;
        cursor += m.data.len();
    }
    for id in members.iter().filter_map(|m| m.id) {
        bytes.extend_from_slice(&id.to_le_bytes());
    }
    bytes.resize(header_end, 0);
    for m in members {
        bytes.extend_from_slice(m.data);
    }
    Ok(bytes)
}

fn table_end(bytes: &[u8], base: usize, count: usize, row_size: usize) -> Result<usize, Error> {
    if bytes.len() < base || count > (bytes.len() - base) / row_size {
        return Err(Error::at(0, "member table exceeds the input"));
    }
    Ok(base + count * row_size)
}

fn align16(value: usize) -> Option<usize> {
    value.checked_add(15).map(|n| n & !15)
}

fn word(bytes: &[u8], at: usize) -> Result<usize, Error> {
    bytes
        .get(at..)
        .and_then(|tail| tail.first_chunk::<4>())
        .map(|&n| u32::from_le_bytes(n) as usize)
        .ok_or_else(|| Error::at(at, "incomplete u32 field"))
}

fn to_u32(value: usize, at: usize) -> Result<u32, Error> {
    u32::try_from(value).map_err(|_| Error::at(at, "value exceeds u32"))
}

fn push_word(out: &mut Vec<u8>, word: usize) -> Result<(), Error> {
    out.extend_from_slice(&to_u32(word, out.len())?.to_le_bytes());
    Ok(())
}
