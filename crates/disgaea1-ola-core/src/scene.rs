//! Measured START.DAT scene texture archives. Payloads are opaque TX2 extents.

use crate::{Error, Member, push_word, to_u32, word};

const TABLE: usize = 12;
const PRIMARY: u8 = 4;

pub(crate) fn parse(bytes: &[u8]) -> Result<Vec<Member<'_>>, Error> {
    let Some(header) = bytes.first_chunk::<TABLE>() else {
        return Err(Error::at(bytes.len(), "truncated scene header"));
    };
    if header[0] != PRIMARY {
        return Err(Error::at(
            0,
            "unsupported scene primary count (expected four)",
        ));
    }
    if header[1] != 0 {
        return Err(Error::at(1, "nonzero scene reserved byte"));
    }
    let count = match u16::from_le_bytes([header[2], header[3]]) {
        0 => usize::from(PRIMARY),
        1 => 2 * usize::from(PRIMARY),
        _ => return Err(Error::at(2, "unsupported scene secondary-pass flag")),
    };
    if header[4] != 0 {
        return Err(Error::at(4, "unsupported scene animation entries"));
    }
    if let Some(i) = header[5..8].iter().position(|&b| b != 0) {
        return Err(Error::at(5 + i, "nonzero scene reserved byte"));
    }
    let end = word(bytes, 8)?;
    if end != bytes.len() || !end.is_multiple_of(16) {
        return Err(Error::at(
            8,
            "scene size must match the aligned input length",
        ));
    }
    let table_end = TABLE + 4 * count;
    let first = table_end.next_multiple_of(16);
    if end < first {
        return Err(Error::at(end, "truncated scene directory"));
    }
    if word(bytes, TABLE)? != first {
        return Err(Error::at(
            TABLE,
            "first scene member must follow the aligned directory",
        ));
    }
    if let Some(i) = bytes[table_end..first].iter().position(|&b| b != 0) {
        return Err(Error::at(table_end + i, "nonzero scene header padding"));
    }

    let mut members = Vec::with_capacity(count); // at most eight entries
    let mut start = first;
    for i in 0..count {
        let at = if i + 1 == count {
            8
        } else {
            TABLE + (i + 1) * 4
        };
        let boundary = word(bytes, at)?;
        if boundary <= start || boundary > end || !boundary.is_multiple_of(16) {
            return Err(Error::at(
                at,
                "scene member must be nonempty, aligned and within the archive",
            ));
        }
        members.push(Member {
            id: None,
            data: &bytes[start..boundary],
        });
        start = boundary;
    }
    Ok(members)
}

pub(crate) fn encode(members: &[Member<'_>]) -> Result<Vec<u8>, Error> {
    let secondary = match members.len() {
        4 => 0,
        8 => 1,
        _ => {
            return Err(Error::at(
                0,
                "unsupported scene member count (expected four or eight)",
            ));
        }
    };
    let first = (TABLE + 4 * members.len()).next_multiple_of(16);
    let mut end = first;
    for (i, member) in members.iter().enumerate() {
        let at = TABLE + 4 * i;
        if member.id.is_some() {
            return Err(Error::at(at, "scene members have no IDs"));
        }
        if member.data.is_empty() || !member.data.len().is_multiple_of(16) {
            return Err(Error::at(
                at,
                "scene member extent must be a positive multiple of 16",
            ));
        }
        end = end
            .checked_add(member.data.len())
            .ok_or_else(|| Error::at(at, "scene size overflow"))?;
    }
    to_u32(end, 8)?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(end)
        .map_err(|_| Error::at(8, "cannot allocate encoded scene"))?;
    bytes.extend_from_slice(&[PRIMARY, 0, secondary, 0, 0, 0, 0, 0]);
    push_word(&mut bytes, end)?;
    let mut offset = first;
    for member in members {
        push_word(&mut bytes, offset)?;
        offset += member.data.len();
    }
    bytes.resize(first, 0);
    for member in members {
        bytes.extend_from_slice(member.data);
    }
    Ok(bytes)
}
