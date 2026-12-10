//! Disgaea PC IMY streams: word prediction, with or without an indexed palette. The format code
//! only; `disgaea1-imy` re-exports this crate and adds the command.
#![forbid(unsafe_code)]

use std::fmt;

const MAGIC: &[u8; 4] = b"IMY\0";
const HEADER_SIZE: usize = 32;

/// Measured methods. Both produce the predicted byte plane, not RGBA pixels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Method {
    /// Method 0: a BGRA palette precedes the control stream.
    Indexed = 0,
    /// Method 16: no palette, used for compressed archive chunks.
    Words = 16,
}

/// Stream geometry and framing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Header {
    /// Compression method (header byte 10).
    pub method: Method,
    /// Bit depth (header byte 11).
    pub depth: u8,
    /// Width in decoded bytes, also the up-row prediction distance.
    pub stride: u16,
    /// Height in rows.
    pub rows: u16,
    /// Entries in the palette, zero for archive chunks.
    pub palette_entries: u16,
    /// Output byte count, excluding the header and palette.
    pub decoded_size: usize,
}

/// First failed check, with its stream-relative byte location.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Error {
    /// Stream byte offset (decoded input offset for an encoding error).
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
        write!(f, "IMY at {:#x}: {}", self.offset, self.message)
    }
}

impl std::error::Error for Error {}

/// A stream validated without allocating its decoded plane.
#[derive(Clone, Copy, Debug)]
pub struct Stream<'a> {
    bytes: &'a [u8],
    header: Header,
    palette_end: usize,
    controls_end: usize,
}

impl<'a> Stream<'a> {
    /// Validates the framing, commands, literal reads and output extent.
    ///
    /// # Errors
    /// Returns the first framing or command error, with a stream-relative offset.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, Error> {
        let head = bytes
            .get(..HEADER_SIZE)
            .ok_or_else(|| Error::at(bytes.len(), "incomplete header"))?;
        if &head[..4] != MAGIC {
            return Err(Error::at(0, "expected IMY magic"));
        }
        let method = match head[10] {
            0 => Method::Indexed,
            16 => Method::Words,
            other => {
                return Err(Error::at(
                    10,
                    format!("unsupported IMY method {other:#04x}"),
                ));
            }
        };
        let depth = head[11];
        if depth != 8 {
            return Err(Error::at(11, format!("unsupported IMY bit depth {depth}")));
        }
        let stride = u16::from_le_bytes([head[8], head[9]]);
        let rows = u16::from_le_bytes([head[12], head[13]]);
        if stride < 2 || !stride.is_multiple_of(2) {
            return Err(Error::at(
                8,
                "stride is not a positive whole number of words",
            ));
        }
        if rows == 0 {
            return Err(Error::at(12, "zero decoded rows"));
        }
        let palette_entries = u16::from_le_bytes([head[14], head[15]]);
        if match method {
            Method::Words => palette_entries != 0,
            Method::Indexed => !(1..=256).contains(&palette_entries),
        } {
            return Err(Error::at(14, "palette count does not match the IMY method"));
        }
        let palette_end = HEADER_SIZE + 4 * usize::from(palette_entries);
        let decoded_size = usize::from(stride) * usize::from(rows);
        let extent = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        if decoded_size.checked_add(palette_end) != Some(extent) {
            return Err(Error::at(
                4,
                "decoded extent disagrees with the header, palette and geometry",
            ));
        }
        let [lo, hi] = bytes
            .get(palette_end..palette_end + 2)
            .and_then(|b| b.try_into().ok())
            .ok_or_else(|| Error::at(palette_end, "incomplete control count after the palette"))?;
        let controls = usize::from(u16::from_le_bytes([lo, hi]));
        if controls == 0 {
            return Err(Error::at(
                palette_end,
                "unsupported IMY extended control count",
            ));
        }
        let controls_end = palette_end + 2 + controls;
        if controls_end > bytes.len() {
            return Err(Error::at(palette_end, "control bytes exceed the input"));
        }
        if decoded_size > controls * 32 {
            return Err(Error::at(
                palette_end,
                "controls cannot produce the declared decoded size",
            ));
        }
        let stream = Self {
            bytes,
            header: Header {
                method,
                depth,
                stride,
                rows,
                palette_entries,
                decoded_size,
            },
            palette_end,
            controls_end,
        };
        stream.walk(None)?;
        Ok(stream)
    }

    /// Framing and decoded geometry.
    #[must_use]
    pub fn header(&self) -> Header {
        self.header
    }

    /// The original complete stream, including opaque header bytes and padding.
    #[must_use]
    pub fn original(&self) -> &'a [u8] {
        self.bytes
    }

    /// The original BGRA palette bytes, or an empty slice for method 16.
    #[must_use]
    pub fn palette(&self) -> &'a [u8] {
        &self.bytes[HEADER_SIZE..self.palette_end]
    }

    /// Decode the word plane without the header or palette.
    ///
    /// # Errors
    /// Returns an error if the plane cannot be allocated.
    pub fn decode(&self) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        out.try_reserve_exact(self.header.decoded_size)
            .map_err(|_| Error::at(4, "cannot allocate the decoded plane"))?;
        self.walk(Some(&mut out))?;
        Ok(out)
    }

    /// Write a new literal stream with this stream's geometry, method and palette.
    ///
    /// This is a re-encode, not an exact rewrite; use [`Self::original`] for that.
    ///
    /// # Errors
    /// The edited plane must have the original size and fit the held control-count framing.
    pub fn reencode(&self, decoded: &[u8]) -> Result<Vec<u8>, Error> {
        if decoded.len() != self.header.decoded_size {
            return Err(Error::at(
                0,
                "edited plane does not match the reference geometry",
            ));
        }
        encode_literal(&self.bytes[..self.palette_end], decoded)
    }

    fn walk(&self, mut output: Option<&mut Vec<u8>>) -> Result<(), Error> {
        let control_start = self.palette_end + 2;
        let mut literal = self.controls_end;
        let mut written = 0;
        let mut used = control_start;
        let stride = usize::from(self.header.stride);
        let distances = [2, stride, stride + 2, stride - 2];
        for (offset, &op) in
            (control_start..self.controls_end).zip(&self.bytes[control_start..self.controls_end])
        {
            if written == self.header.decoded_size {
                break;
            }
            let run = (usize::from(op & 15) + 1) * 2;
            let length = if (16..192).contains(&op) { 2 } else { run };
            if length > self.header.decoded_size - written {
                return Err(Error::at(offset, "command exceeds the decoded size"));
            }
            match op {
                0..16 => {
                    let end = literal + length;
                    let bytes = self
                        .bytes
                        .get(literal..end)
                        .ok_or_else(|| Error::at(offset, "literal read exceeds the input"))?;
                    if let Some(out) = output.as_deref_mut() {
                        out.extend_from_slice(bytes);
                    }
                    literal = end;
                }
                16..192 => {
                    let back = usize::from(op - 15) * 2;
                    if back > literal - self.controls_end {
                        return Err(Error::at(
                            offset,
                            "literal lookback precedes consumed literals",
                        ));
                    }
                    if let Some(out) = output.as_deref_mut() {
                        out.extend_from_slice(&self.bytes[literal - back..literal - back + 2]);
                    }
                }
                _ => {
                    let back = distances[usize::from((op - 192) >> 4)];
                    if back < 2 || back > written {
                        return Err(Error::at(offset, "spatial lookback precedes decoded words"));
                    }
                    if let Some(out) = output.as_deref_mut() {
                        for i in written..written + length {
                            out.push(out[i - back]);
                        }
                    }
                }
            }
            written += length;
            used = offset + 1;
        }
        if written != self.header.decoded_size {
            return Err(Error::at(used, "controls end before the decoded size"));
        }
        padding(&self.bytes[used..self.controls_end], used, "control")?;
        padding(&self.bytes[literal..], literal, "literal")
    }
}

fn padding(bytes: &[u8], start: usize, label: &str) -> Result<(), Error> {
    if bytes.len() > 3 {
        return Err(Error::at(
            start + 3,
            format!("unsupported excess {label} padding"),
        ));
    }
    if let Some(i) = bytes.iter().position(|&byte| byte != 0) {
        return Err(Error::at(start + i, format!("nonzero {label} padding")));
    }
    Ok(())
}

/// Encode a new palette-free method-16 stream with the given byte stride.
///
/// # Errors
/// Returns an error for an empty plane, a non-word stride, partial rows, or an
/// extent outside the measured header and control-count layout.
pub fn compress_words(decoded: &[u8], stride: u16) -> Result<Vec<u8>, Error> {
    let pitch = usize::from(stride);
    if pitch < 2
        || !pitch.is_multiple_of(2)
        || decoded.is_empty()
        || !decoded.len().is_multiple_of(pitch)
    {
        return Err(Error::at(
            0,
            "plane must contain a positive number of full rows of words",
        ));
    }
    let rows = u16::try_from(decoded.len() / pitch)
        .map_err(|_| Error::at(0, "too many rows for an IMY header"))?;
    let extent = u32::try_from(decoded.len().saturating_add(HEADER_SIZE))
        .map_err(|_| Error::at(0, "IMY extent exceeds u32"))?;
    let mut header = [0; HEADER_SIZE];
    header[..4].copy_from_slice(MAGIC);
    header[4..8].copy_from_slice(&extent.to_le_bytes());
    header[8..10].copy_from_slice(&stride.to_le_bytes());
    header[10..12].copy_from_slice(&[Method::Words as u8, 8]);
    header[12..14].copy_from_slice(&rows.to_le_bytes());
    encode_literal(&header, decoded)
}

fn encode_literal(header: &[u8], plane: &[u8]) -> Result<Vec<u8>, Error> {
    let control_count = u16::try_from(plane.len().div_ceil(32)).map_err(|_| {
        Error::at(
            0,
            "IMY literal encoder requires an unsupported extended control count",
        )
    })?;
    let size = (header.len() + 2 + usize::from(control_count) + plane.len()).next_multiple_of(4);
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(size)
        .map_err(|_| Error::at(0, "cannot allocate the encoded stream"))?;
    bytes.extend_from_slice(header);
    bytes.extend_from_slice(&control_count.to_le_bytes());
    bytes.extend(
        plane
            .chunks(32)
            .map(|block| u8::try_from(block.len() / 2 - 1).unwrap_or(0)),
    );
    bytes.extend_from_slice(plane);
    bytes.resize(size, 0);
    Ok(bytes)
}
