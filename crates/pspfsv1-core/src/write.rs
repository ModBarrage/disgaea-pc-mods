use crate::{Archive, Error, HEADER_LEN, MAGIC, NAME_LEN, RECORD_LEN};
use std::io::{self, Read, Seek, SeekFrom, Write};

const SECTOR: u64 = 512;
const ZERO: [u8; 8192] = [0; 8192];

/// One physical position in a PSPFS archive. Multiple indices can share it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Group {
    /// Directory indices sharing the original stored extent.
    pub indices: Vec<usize>,
    /// Extra zero bytes before this group, excluding required alignment.
    pub extra_zeros: u32,
}

/// Original physical order and zero padding, independent of member lengths.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Layout {
    /// Align physical groups and the archive end to 512-byte sectors.
    pub sectors: bool,
    /// Physical groups in increasing offset order (not directory order).
    pub groups: Vec<Group>,
    /// Extra zero bytes at the end, excluding required alignment.
    pub tail_zeros: u32,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            sectors: true,
            groups: Vec::new(),
            tail_zeros: 0,
        }
    }
}

/// Directory metadata for writing. The stored size comes from the supplied stream.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Member<'a> {
    /// Nonempty ASCII archive name, at most 39 bytes, without a NUL.
    pub name: &'a str,
    /// Declared decoded size, or zero for an uncompressed member.
    pub decompressed_size: u32,
}

impl<R: Read + Seek> Archive<R> {
    /// Measure physical order, same-extent aliases and zero padding for a rewrite.
    /// The caller's archive source stays open and subsequent member reads still work.
    ///
    /// # Errors
    /// Returns a named error for partial overlaps or nonzero padding (not found
    /// in the installed archives); can also fail on underlying source I/O.
    pub fn layout(&mut self) -> Result<Layout, Error> {
        let mut order: Vec<_> = self
            .entries
            .iter()
            .map(|e| (u64::from(e.offset), e.stored_len, e.index))
            .collect();
        order.sort_unstable();
        let sectors = self.source_len.is_multiple_of(SECTOR)
            && order.iter().all(|r| r.0.is_multiple_of(SECTOR));
        let mut groups: Vec<Group> = Vec::new();
        let mut pending = None;
        let mut end = directory_end(self.entries.len() as u64);
        for (offset, size, index) in order {
            if pending == Some((offset, size))
                && let Some(previous) = groups.last_mut()
            {
                previous.indices.push(index);
                continue;
            }
            if offset < end {
                return Err(Error::UnsupportedLayout {
                    offset,
                    reason: "partially overlapping member extents",
                });
            }
            let extra_zeros = read_gap(&mut self.reader, end, offset, sectors)?;
            groups.push(Group {
                indices: vec![index],
                extra_zeros,
            });
            pending = Some((offset, size));
            end = offset + u64::from(size);
        }
        let tail_zeros = read_gap(&mut self.reader, end, self.source_len, sectors)?;
        Ok(Layout {
            sectors,
            groups,
            tail_zeros,
        })
    }
}

fn directory_end(n: u64) -> u64 {
    HEADER_LEN as u64 + n * RECORD_LEN as u64
}

fn aligned(n: u64, sectors: bool) -> u64 {
    if sectors {
        n.next_multiple_of(SECTOR)
    } else {
        n
    }
}

fn read_gap(
    reader: &mut (impl Read + Seek),
    start: u64,
    end: u64,
    sectors: bool,
) -> Result<u32, Error> {
    let extra = end
        .checked_sub(aligned(start, sectors))
        .and_then(|n| u32::try_from(n).ok())
        .ok_or(Error::UnsupportedLayout {
            offset: start,
            reason: "padding exceeds u32 or the group is unaligned",
        })?;
    if start != end {
        reader.seek(SeekFrom::Start(start)).map_err(Error::Io)?;
        let mut scratch = ZERO;
        let mut offset = start;
        while offset < end {
            let step = limit(end - offset);
            reader.read_exact(&mut scratch[..step]).map_err(Error::Io)?;
            if let Some(i) = scratch[..step].iter().position(|&b| b != 0) {
                return Err(Error::UnsupportedLayout {
                    offset: offset + i as u64,
                    reason: "nonzero inter-member or terminal padding",
                });
            }
            offset += step as u64;
        }
    }
    Ok(extra)
}

fn limit(bytes: u64) -> usize {
    usize::try_from(bytes.min(ZERO.len() as u64)).unwrap_or(ZERO.len())
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

#[derive(Debug)]
struct Item {
    index: usize,
    gap: u64,
}

/// Write a PSPFS archive to a caller-owned stream. `open(index)` supplies a
/// stable member stream from byte zero and may be called more than once.
/// Directory order is index order; layout members absent from `groups` are
/// appended physically. Changed members split from their original alias slot
/// if their new bytes differ from the first index in the group.
///
/// # Errors
/// Returns an error for invalid names, layout or format widths, or if source
/// or sink I/O fails. The caller owns transactional handling of output.
pub fn write_archive<R: Read + Seek>(
    mut out: impl Write,
    members: &[Member<'_>],
    layout: &Layout,
    mut open: impl FnMut(usize) -> io::Result<R>,
) -> io::Result<()> {
    let count =
        u32::try_from(members.len()).map_err(|_| invalid("PSPFS count exceeds u32 at 0x8"))?;
    for (i, m) in members.iter().enumerate() {
        if m.name.is_empty()
            || m.name.len() >= NAME_LEN
            || !m.name.is_ascii()
            || m.name.contains('\0')
        {
            return Err(invalid(format!(
                "invalid name for PSPFS entry {i} at {:#x}",
                directory_end(i as u64)
            )));
        }
    }
    let lengths = (0..members.len())
        .map(|i| {
            let size = open(i)?.seek(SeekFrom::End(0))?;
            u32::try_from(size).map_err(|_| {
                invalid(format!(
                    "PSPFS entry {i} size exceeds u32 at {:#x}",
                    directory_end(i as u64) + 44
                ))
            })
        })
        .collect::<io::Result<Vec<_>>>()?;
    let mut plan = Plan::new(u64::from(count), layout.sectors, &lengths);
    for group in &layout.groups {
        let (&first, rest) = group
            .indices
            .split_first()
            .ok_or_else(|| invalid("empty PSPFS physical group"))?;
        let offset = plan.place(first, u64::from(group.extra_zeros))?;
        if rest.is_empty() {
            continue;
        }
        let mut representatives = vec![(first, offset)];
        for &i in rest {
            plan.check(i)?;
            let mut shared = None;
            for &(representative, offset) in &representatives {
                if lengths[i] == lengths[representative]
                    && equal(&mut open(i)?, &mut open(representative)?, lengths[i])?
                {
                    shared = Some(offset);
                    break;
                }
            }
            if let Some(offset) = shared {
                plan.offsets[i] = Some(offset);
            } else {
                representatives.push((i, plan.place(i, 0)?));
            }
        }
    }
    for i in 0..members.len() {
        if plan.offsets[i].is_none() {
            plan.place(i, 0)?;
        }
    }
    let tail = plan.gap(u64::from(layout.tail_zeros))?;
    out.write_all(MAGIC)?;
    out.write_all(&u64::from(count).to_le_bytes())?;
    write_directory(&mut out, members, &lengths, &plan.offsets)?;
    for item in plan.items {
        write_zero(&mut out, item.gap)?;
        let n = u64::from(lengths[item.index]);
        let mut input = open(item.index)?.take(n);
        let actual = io::copy(&mut input, &mut out)?;
        if actual != n || input.into_inner().read(&mut [0])? != 0 {
            return Err(invalid(format!(
                "PSPFS entry {} changed length while writing",
                item.index
            )));
        }
    }
    write_zero(&mut out, tail)
}

struct Plan<'a> {
    offsets: Vec<Option<u32>>,
    items: Vec<Item>,
    cursor: u64,
    sectors: bool,
    lengths: &'a [u32],
}

impl<'a> Plan<'a> {
    fn new(count: u64, sectors: bool, lengths: &'a [u32]) -> Self {
        Self {
            offsets: vec![None; lengths.len()],
            items: Vec::new(),
            cursor: directory_end(count),
            sectors,
            lengths,
        }
    }

    fn check(&self, i: usize) -> io::Result<()> {
        match self.offsets.get(i) {
            Some(None) => Ok(()),
            Some(Some(_)) => Err(invalid(format!(
                "PSPFS entry {i} is in two physical positions"
            ))),
            None => Err(invalid(format!("PSPFS physical index {i} does not exist"))),
        }
    }

    fn gap(&self, extra: u64) -> io::Result<u64> {
        if self.sectors && !extra.is_multiple_of(SECTOR) {
            return Err(invalid(
                "PSPFS extra padding must be a multiple of 512 in a sector layout",
            ));
        }
        Ok(aligned(self.cursor, self.sectors) - self.cursor + extra)
    }

    fn place(&mut self, i: usize, extra: u64) -> io::Result<u32> {
        self.check(i)?;
        let gap = self.gap(extra)?;
        let offset = u32::try_from(self.cursor + gap).map_err(|_| {
            invalid(format!(
                "PSPFS entry {i} offset exceeds u32 at {:#x}",
                directory_end(i as u64) + 48
            ))
        })?;
        self.cursor += gap + u64::from(self.lengths[i]);
        self.offsets[i] = Some(offset);
        self.items.push(Item { index: i, gap });
        Ok(offset)
    }
}

fn write_directory(
    out: &mut impl Write,
    members: &[Member<'_>],
    lengths: &[u32],
    offsets: &[Option<u32>],
) -> io::Result<()> {
    let mut row = [0; RECORD_LEN];
    for (i, m) in members.iter().enumerate() {
        let name = m.name.as_bytes();
        row[..NAME_LEN].fill(0);
        row[..name.len()].copy_from_slice(name);
        row[40..44].copy_from_slice(&m.decompressed_size.to_le_bytes());
        row[44..48].copy_from_slice(&lengths[i].to_le_bytes());
        row[48..52].copy_from_slice(
            &offsets[i]
                .ok_or_else(|| invalid("PSPFS placement missing"))?
                .to_le_bytes(),
        );
        out.write_all(&row)?;
    }
    Ok(())
}

fn equal(a: &mut impl Read, b: &mut impl Read, size: u32) -> io::Result<bool> {
    let [mut left, mut right] = [ZERO; 2];
    let mut remain = u64::from(size);
    while remain != 0 {
        let n = limit(remain);
        a.read_exact(&mut left[..n])?;
        b.read_exact(&mut right[..n])?;
        if left[..n] != right[..n] {
            return Ok(false);
        }
        remain -= n as u64;
    }
    Ok(true)
}

fn write_zero(out: &mut impl Write, mut remaining: u64) -> io::Result<()> {
    while remaining != 0 {
        let step = limit(remaining);
        out.write_all(&ZERO[..step])?;
        remaining -= step as u64;
    }
    Ok(())
}
