//! Startup: the game check and the saved state (SPEC B01-B06), and the options file's form.

use crate::{Fatal, GAME_SHA256, Host, MenuOption, Setup, io_error, join};
use json::Value;
use std::collections::BTreeMap;

pub(crate) const OPTIONS_HEADER: &str = "disgaea1-mod-options 1";
const PACKS: [&str; 5] = [
    "geo-speed",
    "walk-speed",
    "skip-skill",
    "enemy-speed",
    "skip-cutscene",
];

/// Only modes use TALK's four positive and four negative filter slots.
pub(crate) fn fits_menu(options: &[MenuOption]) -> bool {
    options.len() <= PACKS.len() && options.iter().filter(|o| o.mode.is_some()).count() <= 4
}

/// The scenario flags the menu script and the list use (menu.py `LOADER_FLAGS`).
pub(crate) const LOADER_FLAGS: std::ops::RangeInclusive<u64> = 3600..=3601;

/// Check the game and read the saved state, in the order SPEC `precedence` gives.
///
/// # Errors
/// The first [`Fatal`] of B01-B05.
pub fn startup(host: &mut impl Host, game: &str, home: &str) -> Result<Setup, Fatal> {
    let exe = join(game, "dis1_st.exe");
    let (_, digest) = host
        .read_hashed(&exe)
        .map_err(|e| io_error("read", &exe, &e))?
        .ok_or_else(|| Fatal::NoGame(game.to_owned()))?;
    if digest != GAME_SHA256 {
        return Err(Fatal::OtherGame(digest));
    }
    let mods = join(game, "mods");
    let (mod_menu, loader) = match read(host, &join(&mods, "loader.json"))? {
        None => (true, None),
        Some(bytes) => loader_json(&bytes)?,
    };
    let saved = match read(host, &join(&mods, "loader-options.txt"))? {
        None => BTreeMap::new(),
        Some(bytes) => read_options(&bytes).map_err(Fatal::Options)?,
    };
    let mut installed = host
        .folders(&mods)
        .map_err(|e| io_error("list", &mods, &e))?;
    installed.sort();
    let mut options = Vec::new();
    for pack in PACKS {
        let Some(bytes) = host
            .read(&join(&join(&mods, pack), "mod.json"))
            .map_err(|e| Fatal::Manifest(pack, format!("could not be read: {e}")))?
        else {
            if matches!(pack, "skip-skill" | "enemy-speed" | "skip-cutscene")
                && !installed.iter().any(|id| id == pack)
            {
                continue;
            }
            return Err(Fatal::NoPack(pack));
        };
        options.extend(manifest(pack, &bytes, &saved).map_err(|e| Fatal::Manifest(pack, e))?);
    }
    let flags: std::collections::BTreeSet<_> = options.iter().map(|option| option.flag).collect();
    if flags.len() != options.len() || !fits_menu(&options) {
        return Err(Fatal::PackOptions);
    }
    let unsupported = installed
        .iter()
        .filter(|name| !PACKS.contains(&name.as_str()))
        .cloned()
        .collect();
    Ok(Setup {
        game: game.to_owned(),
        home: home.to_owned(),
        mod_menu,
        loader,
        options,
        saved,
        unsupported,
        installed,
    })
}

pub(crate) fn read(host: &mut impl Host, path: &str) -> Result<Option<Vec<u8>>, Fatal> {
    host.read(path).map_err(|e| io_error("read", path, &e))
}

fn loader_json(bytes: &[u8]) -> Result<(bool, Option<Value>), Fatal> {
    let value =
        json::parse(bytes).map_err(|e| Fatal::LoaderJson(format!("not valid JSON: {e}")))?;
    if !matches!(value, Value::Object(_)) {
        return Err(Fatal::LoaderJson("not a JSON object".to_owned()));
    }
    let mod_menu = match value.get("mod_menu") {
        None => true,
        Some(Value::Bool(on)) => *on,
        Some(_) => {
            return Err(Fatal::LoaderJson(
                "mod_menu must be true or false".to_owned(),
            ));
        }
    };
    Ok((mod_menu, Some(value)))
}

/// A pack or option id: 1 to 32 of `[a-z0-9-]`, not starting with a hyphen (menu.py `KEY`).
pub(crate) fn is_id(text: &str) -> bool {
    let bytes = text.as_bytes();
    (1..=32).contains(&bytes.len())
        && bytes[0] != b'-'
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

/// A label: 1 to 20 of `[A-Za-z0-9 ]`, not starting with a space (mods.py `LABEL`).
fn is_label(text: &str) -> bool {
    let bytes = text.as_bytes();
    (1..=20).contains(&bytes.len())
        && bytes[0] != b' '
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b' ')
}

/// Python's `str.splitlines` over ASCII-decoded text.
fn lines(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'\r' if bytes.get(at + 1) == Some(&b'\n') => {
                out.push(&text[start..at]);
                at += 2;
                start = at;
            }
            b'\n' | b'\r' | 0x0b | 0x0c | 0x1c | 0x1d | 0x1e => {
                out.push(&text[start..at]);
                at += 1;
                start = at;
            }
            _ => at += 1,
        }
    }
    if start < bytes.len() {
        out.push(&text[start..]);
    }
    out
}

/// The options file (menu.py `read_options`); bytes outside ASCII read as U+FFFD.
pub(crate) fn read_options(bytes: &[u8]) -> Result<BTreeMap<String, bool>, String> {
    let text: String = bytes
        .iter()
        .map(|&b| {
            if b.is_ascii() {
                char::from(b)
            } else {
                '\u{fffd}'
            }
        })
        .collect();
    let lines = lines(&text);
    if lines.first() != Some(&OPTIONS_HEADER) {
        return Err(format!("expected '{OPTIONS_HEADER}' on line 1"));
    }
    let mut options = BTreeMap::new();
    for line in &lines[1..] {
        let (key, state) = line.split_once(' ').unwrap_or((line, ""));
        let valid = key
            .split_once('/')
            .is_some_and(|(p, o)| is_id(p) && is_id(o))
            && (state == "on" || state == "off")
            && !options.contains_key(key);
        if !valid {
            return Err(format!(
                "expected one <pack>/<option> on|off line per option, found '{line}'"
            ));
        }
        options.insert(key.to_owned(), state == "on");
    }
    Ok(options)
}

/// The options file for these keys, in byte order (menu.py `options_text`).
pub(crate) fn options_text(options: &BTreeMap<String, bool>) -> String {
    let mut text = format!("{OPTIONS_HEADER}\n");
    for (key, on) in options {
        text.push_str(key);
        text.push_str(if *on { " on\n" } else { " off\n" });
    }
    text
}

fn integer(value: Option<&Value>) -> Option<u64> {
    match value {
        Some(Value::Number(number)) => number.as_u64().ok(),
        _ => None,
    }
}

fn text(value: Option<&Value>) -> Option<&str> {
    match value {
        Some(Value::String(text)) => Some(text),
        _ => None,
    }
}

/// One shipped pack's manifest (SPEC `manifest`).
fn manifest(
    pack: &str,
    bytes: &[u8],
    saved: &BTreeMap<String, bool>,
) -> Result<Vec<MenuOption>, String> {
    let value = json::parse(bytes).map_err(|e| format!("not valid JSON: {e}"))?;
    if !matches!(value, Value::Object(_)) {
        return Err("not a JSON object".to_owned());
    }
    if integer(value.get("format")) != Some(1) {
        return Err("format must be 1".to_owned());
    }
    if text(value.get("id")) != Some(pack) {
        return Err(format!("id must be {pack}"));
    }
    if text(value.get("exe_sha256")) != Some(GAME_SHA256) {
        return Err("built for another dis1_st.exe than the Steam release".to_owned());
    }
    match value.get("achievements") {
        None => {}
        Some(Value::String(keep)) if keep == "keep" => {}
        Some(_) => {
            return Err(
                "achievements must be \"keep\": this release does not switch achievements off"
                    .to_owned(),
            );
        }
    }
    if !matches!(value.get("title"), None | Some(Value::Null)) {
        return Err("this release sets no title".to_owned());
    }
    let listed = match value.get("options") {
        None => &[][..],
        Some(Value::Array(options)) => options.as_slice(),
        Some(_) => return Err("options must be a list".to_owned()),
    };
    let rule = "each option needs an id, a short plain label, a flag from 100 to 4095 outside 3600 to 3601, and optionally a mode label and script";
    let mut options: Vec<MenuOption> = Vec::new();
    for option in listed {
        let id = text(option.get("id")).filter(|id| is_id(id));
        let label = text(option.get("label")).filter(|label| is_label(label));
        let flag = integer(option.get("flag"))
            .filter(|f| (100..0x1000).contains(f) && !LOADER_FLAGS.contains(f))
            .and_then(|f| u16::try_from(f).ok());
        let mode = match option.get("mode") {
            None | Some(Value::Null) => Ok(None),
            Some(mode) => match (
                text(mode.get("label")).filter(|l| is_label(l)),
                integer(mode.get("script")),
            ) {
                (Some(label), Some(script)) => u32::try_from(script)
                    .ok()
                    .filter(|s| *s < 1 << 24)
                    .map(|s| Some((label.to_owned(), s)))
                    .ok_or(()),
                _ => Err(()),
            },
        };
        let (Some(id), Some(label), Some(flag), Ok(mode)) = (id, label, flag, mode) else {
            return Err(rule.to_owned());
        };
        if options.iter().any(|other| other.id == id) {
            return Err(format!("two options are named {id}"));
        }
        let key = format!("{pack}/{id}");
        options.push(MenuOption {
            pack: pack.to_owned(),
            id: id.to_owned(),
            label: label.to_owned(),
            flag,
            mode,
            on: saved.get(&key).copied().unwrap_or(false),
        });
    }
    if options.is_empty() {
        return Err("it lists no option".to_owned());
    }
    let mut flags: Vec<u16> = options.iter().map(|o| o.flag).collect();
    flags.sort_unstable();
    flags.dedup();
    if flags.len() != options.len() || !fits_menu(&options) {
        return Err(
            "the options need distinct flags, at most five options and at most four modes"
                .to_owned(),
        );
    }
    Ok(options)
}
