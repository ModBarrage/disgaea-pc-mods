//! Lossless PC TALK.DAT and SCRIPT.DAT binary codec: the record model, [`File::parse`] and
//! [`File::to_bytes`]. No file I/O. `disgaea1-script` re-exports this crate and adds the JSON
//! document, the disassembly and the command.
#![forbid(unsafe_code)]

mod bytecode;

pub use bytecode::MAX_IF_DEPTH;

use std::fmt;

/// A failure at a binary byte or a field in an editable document.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Error {
    /// Absolute byte offset for binary errors, or `None` for document errors.
    pub offset: Option<usize>,
    /// First failed check.
    pub message: String,
}

impl Error {
    fn at(offset: usize, message: impl Into<String>) -> Self {
        Self {
            offset: Some(offset),
            message: message.into(),
        }
    }

    fn model(message: impl Into<String>) -> Self {
        Self {
            offset: None,
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(offset) = self.offset {
            write!(f, "at 0x{offset:x}: ")?;
        }
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

/// Standalone START.DAT member; entries remain in the archive's original order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum File {
    /// TALK.DAT, START member 1.
    Talk(Vec<TalkEntry>),
    /// SCRIPT.DAT, START member 0.
    Script(Vec<ScriptEntry>),
}

/// One TALK.DAT dispatch entry and its code.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TalkEntry {
    /// TALK script identifier, not necessarily unique.
    pub id: u32,
    /// Dungeon selector.
    pub dungeon: u16,
    /// Unnamed search selector.
    pub raw_search: u16,
    /// The active positive game-state filters.
    pub positive: Vec<u16>,
    /// The active negative game-state filters.
    pub negative: Vec<u16>,
    /// Inactive positive slots, kept as stored (active + inactive = four).
    pub positive_unused: Vec<u16>,
    /// Inactive negative slots, kept as stored (active + inactive = four).
    pub negative_unused: Vec<u16>,
    /// The complete instruction sequence, not only the first execution path.
    pub code: Vec<TalkCommand>,
}

/// One instruction of the held TALK bytecode dialect.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TalkCommand {
    /// A known fixed-width opcode with byte-exact arguments.
    Fixed {
        /// On-disk opcode.
        opcode: u8,
        /// Bytes following the opcode.
        args: Vec<u8>,
    },
    /// A NUL-terminated string, with its terminator implicit.
    Text {
        /// On-disk opcode.
        opcode: u8,
        /// Shift-JIS bytes (or raw bytes if the mapping is not reversible).
        text: Vec<u8>,
    },
    /// A menu start or entry; the optional `01` marker is stored as observed.
    Menu {
        /// Value after 0x14 (one for a subsequent menu entry).
        count: u8,
        /// Whether the optional 0x01 byte immediately follows the count.
        marker: bool,
        /// Menu text bytes before the NUL terminator.
        text: Vec<u8>,
    },
}

/// One SCRIPT.DAT directory entry and its code.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptEntry {
    /// Script identifier from the parallel ID array.
    pub id: u32,
    /// Commands before the top-level return (which is implicit).
    pub code: Vec<Instruction>,
    /// Bytes after the return and before the next offset (excluding final alignment).
    pub trailer: Vec<u8>,
}

/// A SCRIPT instruction whose behavior is not evaluated by the codec.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Instruction {
    /// Length-prefixed opcode with byte-exact untyped argument values.
    Op {
        /// On-disk opcode.
        opcode: u8,
        /// Payload bytes; even the 0xd0 length exception is encoded from these bytes.
        args: Vec<u8>,
    },
    /// Opcode 0x07. Its count and 16-bit extent are derived on write.
    If {
        /// Comparisons, with their preceding connector (absent on the first).
        conditions: Vec<Condition>,
        /// The bounded inline instructions, including their `EndIf` if present.
        code: Vec<Instruction>,
    },
}

/// One uninterpreted SCRIPT comparison.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Condition {
    /// The byte between this and the previous comparison, if there is one.
    pub connector: Option<u8>,
    /// The seven-byte comparison (two 24-bit operands and the operator).
    pub raw: [u8; 7],
}

fn slice(bytes: &[u8], offset: usize, len: usize) -> Result<&[u8], Error> {
    bytes
        .get(offset..offset.saturating_add(len))
        .ok_or_else(|| Error::at(offset, "truncated field"))
}

fn u16_at(bytes: &[u8], at: usize) -> Result<u16, Error> {
    let s = slice(bytes, at, 2)?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn u32_at(bytes: &[u8], at: usize) -> Result<u32, Error> {
    let s = slice(bytes, at, 4)?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn header_size(bytes: &[u8], count: usize, prefix: usize, stride: usize) -> Result<usize, Error> {
    count
        .checked_mul(stride)
        .and_then(|n| n.checked_add(prefix))
        .filter(|&n| n < bytes.len())
        .ok_or_else(|| Error::at(0, "entry count does not fit the member"))
}

fn spans(
    bytes: &[u8],
    count: usize,
    prefix: usize,
    stride: usize,
    base: usize,
) -> Result<Vec<usize>, Error> {
    let mut starts = Vec::with_capacity(count + 1);
    for i in 0..count {
        let at = prefix + i * stride;
        let start = u32_at(bytes, at)? as usize;
        if start >= bytes.len() - base
            || (i == 0 && start != 0)
            || starts.last().is_some_and(|&prev| prev >= base + start)
        {
            return Err(Error::at(
                at,
                "unsupported non-contiguous, aliased or unordered script starts",
            ));
        }
        starts.push(base + start);
    }
    starts.push(bytes.len());
    Ok(starts)
}

fn filters(bytes: &[u8], at: usize, count_at: usize) -> Result<(Vec<u16>, Vec<u16>), Error> {
    let active = usize::from(u16_at(bytes, count_at)?);
    if active > 4 {
        return Err(Error::at(
            count_at,
            "more than four active game-state filters",
        ));
    }
    let mut values = (0..4)
        .map(|i| u16_at(bytes, at + i * 2))
        .collect::<Result<Vec<_>, _>>()?;
    let unused = values.split_off(active);
    Ok((values, unused))
}

/// Explicit script selector for a positional PC START.DAT member index.
#[must_use]
pub const fn start_member_format(index: usize) -> Option<&'static str> {
    match index {
        0 => Some("script"),
        1 => Some("talk"),
        _ => None,
    }
}

impl File {
    /// Decode a complete, 16-byte-aligned START member as `talk` or `script`.
    ///
    /// # Errors
    /// Returns the first invalid binary offset or unsupported format name.
    pub fn parse(bytes: &[u8], format: &str) -> Result<Self, Error> {
        let talk = match format {
            "talk" => true,
            "script" => false,
            _ => {
                return Err(Error::model(format!(
                    "unsupported script format {format:?}; use talk or script"
                )));
            }
        };
        let count = u32_at(bytes, 0)? as usize;
        if count == 0 {
            return Err(Error::at(0, "zero script count"));
        }
        let (prefix, stride) = if talk { (8, 32) } else { (4, 8) };
        if talk && u32_at(bytes, 4)? as usize != count {
            return Err(Error::at(4, "duplicate TALK count differs"));
        }
        let base = header_size(bytes, count, prefix, stride)?;
        let starts = spans(bytes, count, prefix, if talk { 32 } else { 4 }, base)?;
        if talk {
            let mut entries = Vec::with_capacity(count);
            for (index, span) in starts.windows(2).enumerate() {
                let at = 8 + index * 32;
                let (positive, positive_unused) = filters(bytes, at + 16, at + 12)?;
                let (negative, negative_unused) = filters(bytes, at + 24, at + 14)?;
                entries.push(TalkEntry {
                    id: u32_at(bytes, at + 4)?,
                    dungeon: u16_at(bytes, at + 8)?,
                    raw_search: u16_at(bytes, at + 10)?,
                    positive,
                    negative,
                    positive_unused,
                    negative_unused,
                    code: bytecode::talk(&bytes[span[0]..span[1]], span[0], index + 1 == count)?,
                });
            }
            require_alignment(bytes)?;
            Ok(Self::Talk(entries))
        } else {
            let mut entries = Vec::with_capacity(count);
            for (index, span) in starts.windows(2).enumerate() {
                let id = u32_at(bytes, 4 + (count + index) * 4)?;
                let (code, trailer) =
                    bytecode::script(&bytes[span[0]..span[1]], span[0], index + 1 == count)?;
                entries.push(ScriptEntry { id, code, trailer });
            }
            require_alignment(bytes)?;
            Ok(Self::Script(entries))
        }
    }

    /// The CLI's explicit wire-format name.
    #[must_use]
    pub const fn format(&self) -> &'static str {
        match self {
            Self::Talk(_) => "talk",
            Self::Script(_) => "script",
        }
    }

    /// Script IDs in directory order.
    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        let (talk, script) = match self {
            Self::Talk(entries) => (entries.as_slice(), &[][..]),
            Self::Script(entries) => (&[][..], entries.as_slice()),
        };
        talk.iter().map(|e| e.id).chain(script.iter().map(|e| e.id))
    }

    /// Encode counts, lengths, relative offsets and outer alignment from this model.
    ///
    /// # Errors
    /// Returns a model error for an unrepresentable or unsupported edit.
    pub fn to_bytes(&self) -> Result<Vec<u8>, Error> {
        let mut head = Vec::new();
        let mut body = Vec::new();
        let count = match self {
            Self::Talk(entries) => entries.len(),
            Self::Script(entries) => entries.len(),
        };
        if count == 0 {
            return Err(Error::model("zero script count"));
        }
        put_u32(&mut head, count)?;
        match self {
            Self::Talk(entries) => {
                put_u32(&mut head, count)?;
                for entry in entries {
                    put_u32(&mut head, body.len())?;
                    head.extend(entry.id.to_le_bytes());
                    head.extend(entry.dungeon.to_le_bytes());
                    head.extend(entry.raw_search.to_le_bytes());
                    for (used, unused) in [
                        (&entry.positive, &entry.positive_unused),
                        (&entry.negative, &entry.negative_unused),
                    ] {
                        if used.len().checked_add(unused.len()) != Some(4) {
                            return Err(Error::model("TALK must retain four slots per filter"));
                        }
                        let n = u16::try_from(used.len())
                            .map_err(|_| Error::model("too many TALK filters"))?;
                        head.extend(n.to_le_bytes());
                    }
                    for value in entry
                        .positive
                        .iter()
                        .chain(&entry.positive_unused)
                        .chain(&entry.negative)
                        .chain(&entry.negative_unused)
                    {
                        head.extend(value.to_le_bytes());
                    }
                    bytecode::emit_talk(&entry.code, &mut body)?;
                }
            }
            Self::Script(entries) => {
                for (i, entry) in entries.iter().enumerate() {
                    put_u32(&mut head, body.len())?;
                    bytecode::emit_script(&entry.code, &mut body, 0)?;
                    body.extend([2, 0]);
                    if !valid_trailer(&entry.trailer)
                        || (i + 1 == count && !entry.trailer.is_empty())
                    {
                        return Err(Error::model(
                            "unsupported SCRIPT bytes after the top-level return",
                        ));
                    }
                    body.extend(&entry.trailer);
                }
                for entry in entries {
                    head.extend(entry.id.to_le_bytes());
                }
            }
        }
        head.extend(body);
        let aligned = head
            .len()
            .checked_next_multiple_of(16)
            .ok_or_else(|| Error::model("script alignment exceeds platform limit"))?;
        head.resize(aligned, 0);
        Ok(head)
    }
}

fn put_u32(out: &mut Vec<u8>, n: usize) -> Result<(), Error> {
    let value = u32::try_from(n).map_err(|_| Error::model("script offset or count exceeds u32"))?;
    out.extend(value.to_le_bytes());
    Ok(())
}

fn require_alignment(bytes: &[u8]) -> Result<(), Error> {
    if bytes.len().is_multiple_of(16) {
        Ok(())
    } else {
        Err(Error::at(
            bytes.len(),
            "unaligned START member (expected 16 bytes)",
        ))
    }
}

fn valid_trailer(bytes: &[u8]) -> bool {
    bytes.is_empty() || bytes == [2, 0]
}
