use crate::{Error, push_word, table_end, to_u32, word};
use disgaea1_imy_core::{Method, Stream};

/// Decoded size of a full chunk, as measured in all 49 installed COLA archives.
pub const CHUNK_SIZE: usize = 0x2_0000;
const STRIDE: u16 = 128;
const STRIDE_BYTES: usize = STRIDE as usize;

/// Validated compressed offset-list archive, without I/O or decoded allocation.
#[derive(Debug)]
pub struct Cola<'a> {
    chunks: Vec<Stream<'a>>,
    decoded_len: usize,
}

impl<'a> Cola<'a> {
    /// Read the offset-list framing and validate each IMY stream.
    ///
    /// # Errors
    /// Returns the first invalid offset, chunk size, or IMY command.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, Error> {
        let n = word(bytes, 0)?;
        let chunk_size = word(bytes, 4)?;
        if chunk_size != CHUNK_SIZE {
            return Err(Error::at(
                4,
                format!("unsupported COLA chunk size {chunk_size:#x}"),
            ));
        }
        let header_end = table_end(bytes, 8, n, 4)?;
        if n == 0 {
            return Err(Error::at(0, "COLA must contain at least one IMY chunk"));
        }
        let mut start = word(bytes, 8)?;
        if start != header_end {
            return Err(Error::at(
                8,
                "first COLA chunk does not follow the offset table",
            ));
        }
        let mut chunks = Vec::new();
        chunks
            .try_reserve_exact(n)
            .map_err(|_| Error::at(0, "cannot allocate chunk directory"))?;
        let mut decoded_len = 0_usize;
        for i in 0..n {
            let at = 8 + 4 * i;
            let end = if i + 1 == n {
                bytes.len()
            } else {
                word(bytes, at + 4)?
            };
            let raw = bytes
                .get(start..end)
                .ok_or_else(|| Error::at(at + 4, "invalid COLA chunk boundary"))?;
            let stream = Stream::parse(raw)
                .map_err(|e| Error::at(start + e.offset, format!("chunk {i}: {e}")))?;
            let head = stream.header();
            if head.stride != STRIDE {
                return Err(Error::at(
                    start + 8,
                    format!(
                        "unsupported COLA IMY stride {}; expected {STRIDE}",
                        head.stride
                    ),
                ));
            }
            if head.method != Method::Words {
                return Err(Error::at(
                    start + 10,
                    format!(
                        "unsupported COLA IMY method {}; expected 16",
                        head.method as u8
                    ),
                ));
            }
            if head.decoded_size > CHUNK_SIZE || (head.decoded_size != CHUNK_SIZE && i + 1 != n) {
                return Err(Error::at(
                    start + 12,
                    "decoded COLA chunk length does not match its position",
                ));
            }
            decoded_len = decoded_len
                .checked_add(head.decoded_size)
                .ok_or_else(|| Error::at(at, "decoded COLA length overflow"))?;
            chunks.push(stream);
            start = end;
        }
        Ok(Self {
            chunks,
            decoded_len,
        })
    }

    /// Validated IMY streams in chunk order, including their stored bytes.
    #[must_use]
    pub fn chunks(&self) -> &[Stream<'a>] {
        &self.chunks
    }

    /// Decoded byte length including the last IMY chunk's partial-row padding.
    #[must_use]
    pub fn decoded_len(&self) -> usize {
        self.decoded_len
    }

    /// Fully decode the archive, including the last IMY chunk's padding.
    ///
    /// # Errors
    /// Returns an error if the decoded archive cannot be allocated.
    pub fn decompress(&self) -> Result<Vec<u8>, Error> {
        self.decompress_to(self.decoded_len)
    }

    /// Decode only the logical bytes. Use the enclosing PSPFS record's
    /// `decompressed_size`; standalone COLA does not record this value.
    ///
    /// # Errors
    /// Returns an error if `logical_len` does not round up to this decoded
    /// extent, or the decoded bytes cannot be allocated.
    pub fn decompress_to(&self, logical_len: usize) -> Result<Vec<u8>, Error> {
        self.check_size(logical_len)?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(logical_len)
            .map_err(|_| Error::at(0, "cannot allocate decoded COLA"))?;
        for (i, chunk) in self.chunks.iter().enumerate() {
            let plain = chunk
                .decode()
                .map_err(|e| Error::at(8 + i * 4, e.to_string()))?;
            bytes.extend_from_slice(&plain[..plain.len().min(logical_len - bytes.len())]);
        }
        Ok(bytes)
    }

    /// Encode a new archive from logical bytes. The last row is zero-padded as
    /// needed. Retain the caller's logical byte count separately for PSPFS.
    ///
    /// # Errors
    /// Returns an error for empty input, an unrepresentable extent, or allocation failure.
    pub fn compress(input: &[u8]) -> Result<Vec<u8>, Error> {
        build(input, None)
    }

    /// Rewrite using original streams for unchanged chunks. `logical_len` is
    /// the *original* logical length. For equal-length edits, preserve the old
    /// decoded tail bytes; for a new length, zero-fill the final partial row.
    /// # Errors
    /// Returns an error if the original length does not match the framing, new
    /// input is empty or unrepresentable, or an allocation fails.
    pub fn rewrite(&self, input: &[u8], logical_len: usize) -> Result<Vec<u8>, Error> {
        self.check_size(logical_len)?;
        build(input, Some((self, logical_len)))
    }

    fn check_size(&self, logical_len: usize) -> Result<(), Error> {
        if logical_len == 0
            || logical_len > self.decoded_len
            || self.decoded_len - logical_len >= STRIDE_BYTES
        {
            return Err(Error::at(
                4,
                "PSPFS logical length must end in the last decoded IMY row",
            ));
        }
        Ok(())
    }
}

fn build(input: &[u8], reference: Option<(&Cola<'_>, usize)>) -> Result<Vec<u8>, Error> {
    if input.is_empty() {
        return Err(Error::at(0, "COLA cannot encode an empty archive"));
    }
    to_u32(input.len(), 0)?;
    let n = input.len().div_ceil(CHUNK_SIZE);
    let header_size = 8 + 4 * n;
    let mut out = Vec::new();
    out.try_reserve_exact(header_size)
        .map_err(|_| Error::at(0, "cannot allocate COLA header"))?;
    push_word(&mut out, n)?;
    push_word(&mut out, CHUNK_SIZE)?;
    out.resize(header_size, 0);
    for (i, plain) in input.chunks(CHUNK_SIZE).enumerate() {
        let at = 8 + i * 4;
        let offset = to_u32(out.len(), at)?;
        out[at..at + 4].copy_from_slice(&offset.to_le_bytes());
        let old = reference.and_then(|(archive, _)| archive.chunks.get(i));
        let old_plain = old
            .map(Stream::decode)
            .transpose()
            .map_err(|e| Error::at(at, e.to_string()))?;
        let rounded = plain.len().next_multiple_of(STRIDE_BYTES);
        let retain_tail = reference.is_some_and(|(_, original_len)| original_len == input.len());
        let mut work = Vec::new();
        let plane = if plain.len() == rounded {
            plain
        } else {
            work.try_reserve_exact(rounded)
                .map_err(|_| Error::at(at, "cannot allocate padded IMY row"))?;
            work.extend_from_slice(plain);
            if let Some(original) = old_plain
                .as_ref()
                .filter(|old| retain_tail && old.len() == rounded)
            {
                work.extend_from_slice(&original[plain.len()..]);
            } else {
                work.resize(rounded, 0);
            }
            &work
        };
        let new;
        let raw = match (old, old_plain) {
            (Some(stream), Some(old_plane)) if plane == old_plane => stream.original(),
            (Some(stream), _) if stream.header().decoded_size == plane.len() => {
                new = stream
                    .reencode(plane)
                    .map_err(|e| Error::at(at, e.to_string()))?;
                &new
            }
            _ => {
                new = disgaea1_imy_core::compress_words(plane, STRIDE)
                    .map_err(|e| Error::at(at, e.to_string()))?;
                &new
            }
        };
        let end = out
            .len()
            .checked_add(raw.len())
            .ok_or_else(|| Error::at(at, "COLA output size overflow"))?;
        to_u32(end, at)?;
        out.try_reserve(raw.len())
            .map_err(|_| Error::at(at, "cannot allocate stored COLA chunks"))?;
        out.extend_from_slice(raw);
    }
    Ok(out)
}
