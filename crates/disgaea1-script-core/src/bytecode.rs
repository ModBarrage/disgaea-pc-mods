use crate::{Condition, Error, Instruction, TalkCommand, valid_trailer};

/// The deepest SCRIPT conditional nesting the codec reads or writes (two JSON containers per
/// level in `disgaea1-script`'s document).
pub const MAX_IF_DEPTH: usize = 24;

enum TalkWidth {
    Fixed(usize),
    Text,
    Menu,
}

fn talk_width(opcode: u8) -> Option<TalkWidth> {
    use TalkWidth::{Fixed, Menu, Text};
    match opcode {
        0x01 => Some(Text),
        0x14 => Some(Menu),
        0x02 | 0x03 | 0xfd..=0xff => Some(Fixed(0)),
        0x04 | 0x0e | 0x18 | 0x65 => Some(Fixed(5)),
        0x05..=0x07 | 0x09 | 0x0a => Some(Fixed(2)),
        0x08 | 0x0b | 0x0c | 0x64 => Some(Fixed(3)),
        // 0xFA (Skip1) is absent from stock TALK; its handler reads one byte.
        0xc9 | 0xfa => Some(Fixed(1)),
        _ => None,
    }
}

struct Cursor<'a> {
    bytes: &'a [u8],
    base: usize,
    pos: usize,
}

impl<'a> Cursor<'a> {
    const fn offset(&self) -> usize {
        self.base + self.pos
    }
    const fn done(&self) -> bool {
        self.pos == self.bytes.len()
    }
    fn rest(&self) -> &'a [u8] {
        &self.bytes[self.pos..]
    }

    fn take(&mut self, count: usize, what: &'static str) -> Result<&'a [u8], Error> {
        let start = self.pos;
        let value = self
            .rest()
            .get(..count)
            .ok_or_else(|| Error::at(self.base + start, what))?;
        self.pos += count;
        Ok(value)
    }

    fn byte(&mut self, what: &'static str) -> Result<u8, Error> {
        Ok(self.take(1, what)?[0])
    }

    fn text(&mut self) -> Result<Vec<u8>, Error> {
        let end = self
            .rest()
            .iter()
            .position(|&b| b == 0)
            .ok_or_else(|| Error::at(self.offset(), "unterminated TALK text"))?;
        Ok(self.take(end + 1, "unterminated TALK text")?[..end].to_vec())
    }
}

pub(super) fn talk(bytes: &[u8], base: usize, last: bool) -> Result<Vec<TalkCommand>, Error> {
    let mut cursor = Cursor {
        bytes,
        base,
        pos: 0,
    };
    let mut commands = Vec::new();
    while !cursor.done() {
        let at = cursor.offset();
        let opcode = cursor.byte("missing TALK opcode")?;
        if last && opcode == 0 && cursor.rest().len() < 15 && cursor.rest().iter().all(|&b| b == 0)
        {
            break;
        }
        let command = match talk_width(opcode)
            .ok_or_else(|| Error::at(at, format!("unsupported TALK opcode 0x{opcode:02x}")))?
        {
            TalkWidth::Fixed(len) => TalkCommand::Fixed {
                opcode,
                args: cursor.take(len, "truncated TALK arguments")?.to_vec(),
            },
            TalkWidth::Text => TalkCommand::Text {
                opcode,
                text: cursor.text()?,
            },
            TalkWidth::Menu => {
                let count = cursor.byte("missing TALK menu count")?;
                let marker = count != 1 && cursor.rest().first() == Some(&1);
                if marker {
                    cursor.pos += 1;
                }
                TalkCommand::Menu {
                    count,
                    marker,
                    text: cursor.text()?,
                }
            }
        };
        commands.push(command);
    }
    if commands.is_empty() {
        return Err(Error::at(base, "empty TALK program"));
    }
    Ok(commands)
}

fn emit_text(text: &[u8], out: &mut Vec<u8>) -> Result<(), Error> {
    if text.contains(&0) {
        return Err(Error::model("TALK text contains a NUL byte"));
    }
    out.extend(text);
    out.push(0);
    Ok(())
}

pub(super) fn emit_talk(code: &[TalkCommand], out: &mut Vec<u8>) -> Result<(), Error> {
    if code.is_empty() {
        return Err(Error::model("empty TALK program"));
    }
    for command in code {
        match command {
            TalkCommand::Fixed { opcode, args } => {
                if !matches!(talk_width(*opcode), Some(TalkWidth::Fixed(n)) if n == args.len()) {
                    return Err(Error::model(format!(
                        "unsupported TALK fixed arguments for opcode 0x{opcode:02x}"
                    )));
                }
                out.push(*opcode);
                out.extend(args);
            }
            TalkCommand::Text { opcode, text } => {
                if !matches!(talk_width(*opcode), Some(TalkWidth::Text)) {
                    return Err(Error::model(format!(
                        "unsupported TALK text opcode 0x{opcode:02x}"
                    )));
                }
                out.push(*opcode);
                emit_text(text, out)?;
            }
            TalkCommand::Menu {
                count,
                marker,
                text,
            } => {
                if (*count == 1 && *marker) || (*count != 1 && !*marker && text.first() == Some(&1))
                {
                    return Err(Error::model("ambiguous TALK menu marker"));
                }
                out.extend([0x14, *count]);
                if *marker {
                    out.push(1);
                }
                emit_text(text, out)?;
            }
        }
    }
    Ok(())
}

pub(super) fn script(
    bytes: &[u8],
    base: usize,
    last: bool,
) -> Result<(Vec<Instruction>, Vec<u8>), Error> {
    let mut cursor = Cursor {
        bytes,
        base,
        pos: 0,
    };
    let code = instructions(&mut cursor, 0)?;
    let remainder = cursor.rest();
    let trailer = if last && remainder.len() < 16 && remainder.iter().all(|&b| b == 0) {
        Vec::new()
    } else if !last && valid_trailer(remainder) {
        remainder.to_vec()
    } else {
        return Err(Error::at(
            cursor.offset(),
            "unsupported SCRIPT bytes after the top-level return",
        ));
    };
    Ok((code, trailer))
}

fn instructions(cursor: &mut Cursor<'_>, depth: usize) -> Result<Vec<Instruction>, Error> {
    if depth > MAX_IF_DEPTH {
        return Err(Error::at(
            cursor.base,
            "SCRIPT conditional nesting exceeds 24",
        ));
    }
    let mut code = Vec::new();
    while !cursor.done() {
        let at = cursor.offset();
        let opcode = cursor.byte("missing SCRIPT opcode")?;
        let len = cursor.byte("missing SCRIPT body length")?;
        if opcode == 2 && depth == 0 {
            if len != 0 {
                return Err(Error::at(at + 1, "top-level SCRIPT return has a body"));
            }
            return Ok(code);
        }
        if opcode == 7 {
            let high = cursor.byte("missing SCRIPT extended IF length")?;
            let len = usize::from(u16::from_le_bytes([len, high]));
            let base = cursor.offset();
            let body = cursor.take(len, "SCRIPT conditional extends beyond its enclosing block")?;
            let mut inner = Cursor {
                bytes: body,
                base,
                pos: 0,
            };
            let count = usize::from(inner.byte("missing SCRIPT comparison count")?);
            let needed = count.saturating_mul(8).saturating_sub(1);
            if needed > inner.rest().len() {
                return Err(Error::at(
                    base,
                    "SCRIPT comparison count exceeds conditional body",
                ));
            }
            let mut conditions = Vec::with_capacity(count);
            for i in 0..count {
                let connector = if i == 0 {
                    None
                } else {
                    Some(inner.byte("missing SCRIPT comparison connector")?)
                };
                let mut raw = [0; 7];
                raw.copy_from_slice(inner.take(7, "truncated SCRIPT comparison")?);
                conditions.push(Condition { connector, raw });
            }
            code.push(Instruction::If {
                conditions,
                code: instructions(&mut inner, depth + 1)?,
            });
        } else {
            let size = match (opcode, len) {
                (0xd0, 6) => 3,
                (0xd0, _) => {
                    return Err(Error::at(
                        at + 1,
                        "unsupported SCRIPT opcode 0xd0 length (expected 6)",
                    ));
                }
                _ => usize::from(len),
            };
            let args = cursor.take(size, "truncated SCRIPT arguments")?.to_vec();
            code.push(Instruction::Op { opcode, args });
        }
    }
    if depth == 0 {
        return Err(Error::at(
            cursor.offset(),
            "missing top-level SCRIPT return",
        ));
    }
    Ok(code)
}

pub(super) fn emit_script(
    code: &[Instruction],
    out: &mut Vec<u8>,
    depth: usize,
) -> Result<(), Error> {
    if depth > MAX_IF_DEPTH {
        return Err(Error::model("SCRIPT conditional nesting exceeds 24"));
    }
    for command in code {
        match command {
            Instruction::Op { opcode, args } => {
                let size = match (*opcode, args.len()) {
                    (7, _) => {
                        return Err(Error::model("SCRIPT opcode 0x07 requires a conditional"));
                    }
                    (2, _) if depth == 0 => {
                        return Err(Error::model("top-level SCRIPT return is implicit"));
                    }
                    (0xd0, 3) => 6,
                    (0xd0, _) => {
                        return Err(Error::model(
                            "SCRIPT opcode 0xd0 requires three argument bytes",
                        ));
                    }
                    (_, n) => u8::try_from(n)
                        .map_err(|_| Error::model("SCRIPT argument length exceeds u8"))?,
                };
                out.extend([*opcode, size]);
                out.extend(args);
            }
            Instruction::If { conditions, code } => {
                let count = u8::try_from(conditions.len())
                    .map_err(|_| Error::model("SCRIPT comparison count exceeds u8"))?;
                out.push(7);
                let size_at = out.len();
                out.extend([0, 0, count]);
                for (index, condition) in conditions.iter().enumerate() {
                    match (index, condition.connector) {
                        (0, None) => (),
                        (1.., Some(c)) => out.push(c),
                        _ => {
                            return Err(Error::model(
                                "SCRIPT connector must appear on every comparison after the first",
                            ));
                        }
                    }
                    out.extend(condition.raw);
                }
                emit_script(code, out, depth + 1)?;
                let size = u16::try_from(out.len() - size_at - 2)
                    .map_err(|_| Error::model("SCRIPT conditional extent exceeds u16"))?;
                out[size_at..size_at + 2].copy_from_slice(&size.to_le_bytes());
            }
        }
    }
    Ok(())
}
