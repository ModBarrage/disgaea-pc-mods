//! The merged TALK and SCRIPT tables and the menu file (SPEC `menu records`, B30-B33), built
//! as the Python launcher's menu.py and assemble.py build them.

use crate::{Built, Fatal, MenuOption};
use disgaea1_script_core::{File, Instruction, ScriptEntry, TalkCommand, TalkEntry};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Cursor, Read};

const START_TALK: u32 = 101;
const STORY_TALK: u32 = 299_801;
const LEAVE_SCRIPT: u32 = 299_802;
const MODE_TALK: u32 = 299_803;
const MODS_SCRIPT: u32 = 299_804;
const BACK_SCRIPT: u32 = 299_805;
const OPEN_FLAG: u16 = 3600;
const DONE_FLAG: u16 = 3601;
const PRINNY: u16 = 2210;
const HERO: u16 = 1;
const MENU_LIMIT: usize = 4096;
const PROMPT: &str = "Choose a mode, dood!";

/// The merged tables for these options, and the menu file.
///
/// # Errors
/// [`Fatal::Tables`] when the archive does not hold the tables, [`Fatal::MenuTooLong`] past the
/// DLL's limit.
pub fn build_tables(
    subdata: &[u8],
    options: &[MenuOption],
    saved: &BTreeMap<String, bool>,
    installed: &[String],
) -> Result<Built, Fatal> {
    if !crate::setup::fits_menu(options) {
        return Err(Fatal::Tables(
            "the mod list takes at most five options, including at most four modes".to_owned(),
        ));
    }
    let (script, talk) = stock(subdata)?;
    let File::Talk(mut talk) = File::parse(&talk, "talk").map_err(|e| step("TALK.DAT", &e))? else {
        return Err(Fatal::Tables("TALK.DAT is not a TALK table".to_owned()));
    };
    let File::Script(mut script) =
        File::parse(&script, "script").map_err(|e| step("SCRIPT.DAT", &e))?
    else {
        return Err(Fatal::Tables("SCRIPT.DAT is not a SCRIPT table".to_owned()));
    };
    let menu = menu_file(options, saved, installed)?;
    let opening: Vec<TalkEntry> = talk
        .iter()
        .filter(|entry| entry.id == START_TALK)
        .cloned()
        .collect();
    if opening.is_empty() {
        return Err(Fatal::Tables(format!(
            "the stock table has no TALK {START_TALK}"
        )));
    }
    let mut patch = vec![header(
        START_TALK,
        &[],
        &[],
        vec![start(LEAVE_SCRIPT), goto(MODE_TALK), end(), start(0)],
    )];
    let modes: Vec<&MenuOption> = options.iter().filter(|o| o.mode.is_some()).collect();
    let flags: Vec<u16> = modes.iter().map(|o| o.flag).collect();
    for (on, off) in states(&flags) {
        let mut rows: Vec<(String, Vec<TalkCommand>)> =
            vec![("Story".to_owned(), vec![goto(STORY_TALK)])];
        for option in &modes {
            if let (true, Some((label, script))) = (on.contains(&option.flag), &option.mode) {
                rows.push((label.clone(), vec![start(*script)]));
            }
        }
        rows.push(("Mods".to_owned(), vec![start(MODS_SCRIPT), goto(MODE_TALK)]));
        rows.push(("Back".to_owned(), vec![start(BACK_SCRIPT)]));
        patch.push(header(MODE_TALK, &on, &off, prompted(&rows)?));
    }
    patch.extend(opening.into_iter().map(|entry| TalkEntry {
        id: STORY_TALK,
        ..entry
    }));
    upsert_talk(&mut talk, patch);
    for entry in scripts() {
        match script.iter_mut().find(|old| old.id == entry.id) {
            Some(old) => *old = entry,
            None => script.push(entry),
        }
    }
    Ok(Built {
        talk: File::Talk(talk)
            .to_bytes()
            .map_err(|e| step("the merged TALK.DAT", &e))?,
        script: File::Script(script)
            .to_bytes()
            .map_err(|e| step("the merged SCRIPT.DAT", &e))?,
        menu,
    })
}

fn step(what: &str, error: &dyn std::fmt::Display) -> Fatal {
    Fatal::Tables(format!("{what}: {error}"))
}

/// SCRIPT.DAT and TALK.DAT: START.DAT's members 0 and 1 (sprites.py `unpack`).
fn stock(subdata: &[u8]) -> Result<(Vec<u8>, Vec<u8>), Fatal> {
    let mut archive =
        pspfsv1_core::Archive::open(Cursor::new(subdata)).map_err(|e| step("SUBDATA.DAT", &e))?;
    let found: Vec<(usize, u32, u32)> = archive
        .entries_named("START.DAT")
        .map(|e| (e.index, e.stored_len, e.decompressed_size))
        .collect();
    let [(index, stored, size)] = found[..] else {
        return Err(Fatal::Tables(format!(
            "SUBDATA.DAT holds {} START.DAT members, not one",
            found.len()
        )));
    };
    let mut packed = vec![0; stored as usize];
    archive
        .member(index)
        .and_then(|mut member| {
            member
                .read_exact(&mut packed)
                .map_err(pspfsv1_core::Error::Io)
        })
        .map_err(|e| step("START.DAT", &e))?;
    let cola = disgaea1_ola_core::Cola::parse(&packed).map_err(|e| step("START.DAT", &e))?;
    let plain = cola
        .decompress_to(size as usize)
        .map_err(|e| step("START.DAT", &e))?;
    let start = disgaea1_ola_core::Archive::parse(&plain, disgaea1_ola_core::Kind::Ola)
        .map_err(|e| step("START.DAT", &e))?;
    match (start.member(0), start.member(1)) {
        (Some(script), Some(talk)) => Ok((script.to_vec(), talk.to_vec())),
        _ => Err(Fatal::Tables(
            "START.DAT has fewer than two members".to_owned(),
        )),
    }
}

/// Each patch entry replaces the base entry of the same id and occurrence, or is appended
/// (assemble.py `build` with `--base`).
fn upsert_talk(base: &mut Vec<TalkEntry>, patch: Vec<TalkEntry>) {
    let mut seen: BTreeMap<u32, usize> = BTreeMap::new();
    for entry in patch {
        let occurrence = seen.entry(entry.id).or_insert(0);
        let at = base
            .iter()
            .enumerate()
            .filter(|(_, old)| old.id == entry.id)
            .nth(*occurrence)
            .map(|(i, _)| i);
        *occurrence += 1;
        match at {
            Some(at) => base[at] = entry,
            None => base.push(entry),
        }
    }
}

/// Every on/off split of the flags, by size, then in combination order (menu.py `states`).
fn states(flags: &[u16]) -> Vec<(Vec<u16>, Vec<u16>)> {
    let n = flags.len();
    let mut out = Vec::new();
    for size in 0..=n {
        let mut pick: Vec<usize> = (0..size).collect();
        loop {
            let on: Vec<u16> = pick.iter().map(|&i| flags[i]).collect();
            let off = flags.iter().copied().filter(|f| !on.contains(f)).collect();
            out.push((on, off));
            // The next combination in lexicographic order, as itertools.combinations gives.
            let Some(at) = (0..size).rev().find(|&i| pick[i] != i + n - size) else {
                break;
            };
            pick[at] += 1;
            for i in at + 1..size {
                pick[i] = pick[i - 1] + 1;
            }
        }
    }
    out
}

fn header(id: u32, on: &[u16], off: &[u16], code: Vec<TalkCommand>) -> TalkEntry {
    TalkEntry {
        id,
        dungeon: 0,
        raw_search: 0,
        positive: on.to_vec(),
        negative: off.to_vec(),
        positive_unused: vec![0; 4 - on.len()],
        negative_unused: vec![0; 4 - off.len()],
        code,
    }
}

fn fixed(opcode: u8, args: &[u8]) -> TalkCommand {
    TalkCommand::Fixed {
        opcode,
        args: args.to_vec(),
    }
}

fn u24(value: u32) -> [u8; 3] {
    let [a, b, c, _] = value.to_le_bytes();
    [a, b, c]
}

fn start(script: u32) -> TalkCommand {
    fixed(0x0b, &u24(script))
}

fn goto(talk: u32) -> TalkCommand {
    fixed(0x0c, &u24(talk))
}

fn end() -> TalkCommand {
    fixed(0xff, &[])
}

fn icon(unit: u16) -> TalkCommand {
    fixed(0x05, &unit.to_le_bytes())
}

/// Text as the assembler writes a plain string: ASCII through the full-width map, then CP932.
fn wide(text: &str) -> Result<Vec<u8>, Fatal> {
    let mapped: String = text
        .chars()
        .map(|c| match c {
            ' ' => '\u{3000}',
            '\'' => '\u{2019}',
            '!'..='~' => char::from_u32(u32::from(c) + 0xfee0).unwrap_or(c),
            _ => c,
        })
        .collect();
    charset::shift_jis::encode(&mapped).map_err(|e| step("the menu text", &e))
}

/// A dialogue menu a Prinny speaks; each row puts the hero's icon back first (menu.py `menu`).
fn prompted(rows: &[(String, Vec<TalkCommand>)]) -> Result<Vec<TalkCommand>, Fatal> {
    let mut code = vec![
        fixed(0x07, &[1, 0]),
        icon(PRINNY),
        TalkCommand::Text {
            opcode: 1,
            text: wide(PROMPT)?,
        },
    ];
    for (index, (label, row)) in rows.iter().enumerate() {
        code.push(TalkCommand::Menu {
            count: if index == 0 {
                u8::try_from(rows.len()).map_err(|e| step("the mode menu", &e))?
            } else {
                1
            },
            marker: index == 0,
            text: wide(&format!("・{label}"))?,
        });
        code.push(icon(HERO));
        code.extend(row.iter().cloned());
        code.push(end());
        code.push(start(0));
    }
    Ok(code)
}

fn op(opcode: u8, args: &[u8]) -> Instruction {
    Instruction::Op {
        opcode,
        args: args.to_vec(),
    }
}

fn script(id: u32, code: Vec<Instruction>) -> ScriptEntry {
    ScriptEntry {
        id,
        code,
        trailer: Vec::new(),
    }
}

/// SCRIPT 299802, 299804 and 299805 (menu.py `SCRIPTS`).
fn scripts() -> [ScriptEntry; 3] {
    let wait = |frames: u16| op(0x01, &frames.to_le_bytes());
    let fade = |level: u8, frames: u16| {
        let [a, b] = frames.to_le_bytes();
        op(0x0a, &[level, a, b])
    };
    let set = |flag: u16, value: u8| {
        let [a, b] = flag.to_le_bytes();
        op(0x08, &[1, a, b, 1, 0, value, 0])
    };
    [
        script(
            LEAVE_SCRIPT,
            vec![
                op(0x05, &[]),
                fade(127, 15),
                wait(15),
                op(0xc9, &2000u16.to_le_bytes()),
                op(0x3a, &[255]),
                wait(8),
                fade(0, 15),
                wait(15),
                op(0x06, &[]),
            ],
        ),
        script(
            MODS_SCRIPT,
            vec![
                set(DONE_FLAG, 0),
                set(OPEN_FLAG, 1),
                op(0x54, &DONE_FLAG.to_le_bytes()),
            ],
        ),
        // Back is scene state 100 alone. The title keeps its music playing when the game still
        // holds it as the current track; the game's reset (C8/0x63) would forget that track,
        // and the title would start the music again from the beginning. The title's Start
        // clears the game data itself, so the reset is not needed for Story.
        script(BACK_SCRIPT, vec![op(0xc9, &100u16.to_le_bytes())]),
    ]
}

/// The DLL's menu file (menu.py `build`, SPEC `menu file`).
fn menu_file(
    options: &[MenuOption],
    saved: &BTreeMap<String, bool>,
    installed: &[String],
) -> Result<String, Fatal> {
    let state = |on: bool| if on { "on" } else { "off" };
    let mut text = format!("disgaea1-mod-menu 2\nopen {OPEN_FLAG}\ndone {DONE_FLAG}\n");
    for option in options {
        let _infallible = writeln!(
            text,
            "option {} {} {} {}",
            option.flag,
            option.key(),
            state(option.on),
            option.label
        );
    }
    for (key, on) in saved {
        let pack = key.split_once('/').map_or(key.as_str(), |(pack, _)| pack);
        if !options.iter().any(|o| o.key() == *key) && installed.iter().any(|name| name == pack) {
            let _infallible = writeln!(text, "keep {key} {}", state(*on));
        }
    }
    if text.len() > MENU_LIMIT {
        return Err(Fatal::MenuTooLong);
    }
    Ok(text)
}
