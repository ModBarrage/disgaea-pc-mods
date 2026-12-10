//! Read and write `PSPFS_V1` archives from Disgaea PC: the format code only. `pspfsv1`
//! re-exports this crate and adds the command.

#![forbid(unsafe_code)]

mod write;

use std::fmt;
use std::io::{self, Read, Seek, SeekFrom};
pub use write::{Group, Layout, Member, write_archive};

const MAGIC: &[u8; 8] = b"PSPFS_V1";
const HEADER_LEN: usize = 16;
const RECORD_LEN: usize = 52;
const NAME_LEN: usize = 40;

/// A validated directory and its caller-provided archive source.
#[derive(Debug)]
pub struct Archive<R> {
    reader: R,
    entries: Vec<Entry>,
    source_len: u64,
}

/// Metadata for one directory record.
#[derive(Debug)]
pub struct Entry {
    /// Zero-based position in directory order.
    pub index: usize,
    /// Literal ASCII name, with its terminator and padding removed.
    pub name: String,
    /// Declared decompressed size. Zero is preserved as stored.
    pub decompressed_size: u32,
    /// Number of stored payload bytes.
    pub stored_len: u32,
    /// Absolute payload offset from byte zero.
    pub offset: u32,
}

/// Failure to parse a Disgaea PC archive or open a member stream.
#[derive(Debug)]
pub enum Error {
    /// The 16-byte header is incomplete.
    MissingHeader,
    /// The header does not start with `PSPFS_V1`.
    WrongMagic,
    /// A known PSPFS variant with the alternate `PS_FS_V1` signature.
    UnsupportedMagic,
    /// The high 32 bits of the count field are nonzero.
    UnsupportedCount {
        /// Upper word as stored.
        upper_word: u32,
    },
    /// The declared directory does not fit in the source.
    IncompleteDirectory,
    /// The name is empty, non-ASCII, unterminated or incorrectly padded.
    InvalidName {
        /// Position of the malformed record.
        index: usize,
    },
    /// The stored payload starts in the directory/header or extends past EOF.
    InvalidRange {
        /// Position of the malformed record.
        index: usize,
    },
    /// The requested index does not exist in the directory.
    InvalidIndex {
        /// Index requested by the caller.
        index: usize,
    },
    /// A source layout the writer does not support.
    UnsupportedLayout {
        /// First affected archive byte.
        offset: u64,
        /// Named unsupported property.
        reason: &'static str,
    },
    /// An underlying source operation failed.
    Io(io::Error),
}

impl<R: Read + Seek> Archive<R> {
    /// Parses the directory from absolute byte zero and validates each stored range.
    ///
    /// The source must provide the entire archive and remain unchanged while in use.
    /// Only the header and directory are read here.
    ///
    /// # Errors
    ///
    /// Returns an error for a malformed header, directory or entry, or if source I/O fails.
    pub fn open(mut reader: R) -> Result<Self, Error> {
        let source_len = reader.seek(SeekFrom::End(0)).map_err(Error::Io)?;
        reader.rewind().map_err(Error::Io)?;
        let mut header = [0; HEADER_LEN];
        read_structure(&mut reader, &mut header, Error::MissingHeader)?;
        if &header[..8] == b"PS_FS_V1" {
            return Err(Error::UnsupportedMagic);
        }
        if &header[..8] != MAGIC {
            return Err(Error::WrongMagic);
        }
        let upper_word = le_u32(&header[12..16]);
        if upper_word != 0 {
            return Err(Error::UnsupportedCount { upper_word });
        }

        let count = le_u32(&header[8..12]);
        let directory_end = HEADER_LEN as u64 + u64::from(count) * RECORD_LEN as u64;
        if directory_end > source_len {
            return Err(Error::IncompleteDirectory);
        }

        let mut entries = Vec::new();
        let mut record = [0; RECORD_LEN];
        for _ in 0..count {
            read_structure(&mut reader, &mut record, Error::IncompleteDirectory)?;
            let index = entries.len();
            let name = parse_name(&record[..NAME_LEN]).ok_or(Error::InvalidName { index })?;
            let decompressed_size = le_u32(&record[40..44]);
            let stored_len = le_u32(&record[44..48]);
            let offset = le_u32(&record[48..52]);
            let start = u64::from(offset);
            if start < directory_end || start + u64::from(stored_len) > source_len {
                return Err(Error::InvalidRange { index });
            }
            entries.push(Entry {
                index,
                name: name.to_owned(),
                decompressed_size,
                stored_len,
                offset,
            });
        }
        Ok(Self {
            reader,
            entries,
            source_len,
        })
    }

    /// Returns the entries in original directory order.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Returns all exact, case-sensitive name matches in directory order.
    pub fn entries_named(&self, name: &str) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(move |entry| entry.name == name)
    }

    /// Seeks to an entry's payload and returns its raw stored bytes as a stream.
    ///
    /// The stream borrows the archive and yields at most the stored length.
    /// Use [`Read::read_exact`] when an early EOF must be an error.
    ///
    /// # Errors
    ///
    /// Returns an error if the index is absent or seeking to the payload fails.
    /// Stream reads report their own I/O errors.
    pub fn member(&mut self, index: usize) -> Result<impl Read + '_, Error> {
        let entry = self
            .entries
            .get(index)
            .ok_or(Error::InvalidIndex { index })?;
        self.reader
            .seek(SeekFrom::Start(u64::from(entry.offset)))
            .map_err(Error::Io)?;
        Ok((&mut self.reader).take(u64::from(entry.stored_len)))
    }
}

fn parse_name(bytes: &[u8]) -> Option<&str> {
    let end = bytes.iter().position(|&byte| byte == 0)?;
    let (name, padding) = bytes.split_at(end);
    if name.is_empty() || !name.is_ascii() || padding.iter().any(|&byte| byte != 0) {
        return None;
    }
    std::str::from_utf8(name).ok()
}

fn le_u32(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes.try_into().expect("four-byte field"))
}

fn read_structure(reader: &mut impl Read, bytes: &mut [u8], short: Error) -> Result<(), Error> {
    reader.read_exact(bytes).map_err(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            short
        } else {
            Error::Io(error)
        }
    })
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingHeader => formatter.write_str("incomplete PSPFS_V1 header at 0x0"),
            Self::WrongMagic => formatter.write_str("expected PSPFS_V1 magic at 0x0"),
            Self::UnsupportedMagic => formatter.write_str("unsupported PS_FS_V1 magic at 0x0"),
            Self::UnsupportedCount { upper_word } => {
                write!(
                    formatter,
                    "nonzero PSPFS_V1 count high word {upper_word:#x} at 0xc"
                )
            }
            Self::IncompleteDirectory => {
                formatter.write_str("incomplete PSPFS_V1 directory for 52-byte records at 0x10")
            }
            Self::InvalidName { index } => write!(
                formatter,
                "invalid name for entry {index} at {:#x}",
                HEADER_LEN + index * RECORD_LEN
            ),
            Self::InvalidRange { index } => {
                write!(
                    formatter,
                    "invalid stored range for entry {index} at {:#x}",
                    HEADER_LEN + index * RECORD_LEN + 48
                )
            }
            Self::InvalidIndex { index } => write!(formatter, "entry index {index} out of bounds"),
            Self::UnsupportedLayout { offset, reason } => write!(
                formatter,
                "unsupported PSPFS_V1 layout at {offset:#x}: {reason}"
            ),
            Self::Io(error) => write!(formatter, "PSPFS_V1 I/O: {error}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}
