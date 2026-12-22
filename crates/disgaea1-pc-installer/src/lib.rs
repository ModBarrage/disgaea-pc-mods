//! Disgaea PC Mods Setup: finds the Steam copy of Disgaea PC, checks it, and installs or
//! removes the launcher and the mod pack. Everything but the window and the Win32 calls is
//! written against [`Host`], so it is tested on any machine (`SPEC.json`). The Windows window
//! and the real host are `windows`, compiled on Windows only.

use std::io;

mod check;
mod install;
pub mod layout;
mod payload;
mod remove;
mod steam;
pub mod text;
mod window;
#[cfg(windows)]
pub mod windows;

pub use check::{Ready, Refusal, check, check_remove, holds_install};
pub use disgaea1_pc_launcher::{DLL, GAME_SHA256, SUBDATA_SHA256, join};
pub use install::{Failed, Installed, Options, Shortcut, ShortcutResult, install};
pub use payload::{Payload, PayloadFile, expected_paths};
pub use remove::{Removed, remove};
pub use steam::{Value, find_game, parse_keyvalues};
pub use window::{Control, Event, Page, Request, Window};

/// The packs the release carries, in release order: their folders in `mods\`, each with its
/// `mod.json` (the launcher loads the same five).
pub const PACKS: [&str; 5] = [
    "geo-speed",
    "walk-speed",
    "skip-skill",
    "enemy-speed",
    "skip-cutscene",
];
/// The game's executable.
pub const GAME_EXE: &str = "dis1_st.exe";
/// The game's tables archive.
pub const SUBDATA: &str = "SUBDATA.DAT";
/// The launcher, in the game folder.
pub const LAUNCHER: &str = "disgaea-pc-mods.exe";
/// The licence file, in the game folder.
pub const LICENCE: &str = "disgaea-pc-mods-LICENSE.txt";
/// The mod's log, in the game folder.
pub const DLL_LOG: &str = "disgaea1-pc-input.log";
/// The player's settings, kept on an update and removed by Remove (the README's list).
pub const SETTINGS: [&str; 5] = [
    "mods\\loader.json",
    "mods\\loader-options.txt",
    "mods\\geo-speed.txt",
    "mods\\walk-speed.txt",
    "mods\\enemy-speed.txt",
];
/// The shortcuts' file name, on the Desktop and in the Start menu's Programs folder.
pub const SHORTCUT: &str = "Disgaea PC Mods.lnk";
/// The launcher's home folder below the local application data folder.
pub const HOME: &str = disgaea1_pc_launcher::TITLE;
/// Setup's log, in the home folder.
pub const SETUP_LOG: &str = "setup.log";
/// Disgaea PC's Steam app id.
pub const APP_ID: u32 = 405_900;
/// SHA-256 of `XINPUT9_1_0.dll` in the published zips, v0.10.0 through v0.13.0.
/// The DLL Setup carries counts as ours too.
pub const EARLIER_DLLS: [&str; 4] = [
    "77629ae54bbd5e709b37842c6e8fb6b80ca5441c403ced36ba87f54783eda361",
    "b60d10f98d1e4b40e761613be337a004016b642c7bcf28d2daed6052fa40c0cf",
    "99906e9f27b28762588fe44321e9594ea5b8ac346d3042d308dacf0888ce04fe",
    "d1ad6952abd2130f0a2eb40709ebc776cd27433e6b9efe03543caf0d4c1397d6",
];
/// The libraries the 32-bit game imports that Steam's first start of the game installs into
/// the 32-bit system folder: OpenAL and the Visual C++ 2013 runtime (`dis1_st.exe`'s import
/// table, measured 2026-12-19).
pub const FIRST_START_LIBRARIES: [&str; 3] = ["OpenAL32.dll", "msvcr120.dll", "msvcp120.dll"];

/// What a path is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// Nothing is there.
    Missing,
    /// A file.
    File,
    /// A folder.
    Folder,
}

/// A registry hive Setup reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hive {
    /// `HKEY_CURRENT_USER`.
    CurrentUser,
    /// `HKEY_LOCAL_MACHINE`.
    LocalMachine,
}

/// A folder Windows names for the user or the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Known {
    /// The user's Desktop, wherever it is redirected.
    Desktop,
    /// The Start menu's Programs folder.
    Programs,
    /// The user's local application data folder.
    LocalAppData,
    /// The 32-bit system folder (`SysWOW64` on 64-bit Windows).
    SystemX86,
}

/// Every file, registry, process and shell operation Setup makes. Paths are Windows path text.
pub trait Host {
    /// A file's bytes, `None` when it does not exist.
    ///
    /// # Errors
    /// Any other read failure.
    fn read(&mut self, path: &str) -> io::Result<Option<Vec<u8>>>;
    /// A file's SHA-256 in lowercase hex, `None` when it does not exist. The default reads the
    /// file and hashes it.
    ///
    /// # Errors
    /// As [`Host::read`].
    fn hash(&mut self, path: &str) -> io::Result<Option<String>> {
        Ok(self.read(path)?.map(|bytes| sha256_hex(&bytes)))
    }
    /// What is at `path`.
    ///
    /// # Errors
    /// The path's metadata could not be read.
    fn entry(&mut self, path: &str) -> io::Result<Entry>;
    /// The names of everything directly in a folder, empty when it does not exist.
    ///
    /// # Errors
    /// A listing failure.
    fn entries(&mut self, path: &str) -> io::Result<Vec<String>>;
    /// Create one folder in an existing one.
    ///
    /// # Errors
    /// A creation failure.
    fn create_folder(&mut self, path: &str) -> io::Result<()>;
    /// Create or replace a file with these bytes.
    ///
    /// # Errors
    /// A write failure.
    fn write(&mut self, path: &str, bytes: &[u8]) -> io::Result<()>;
    /// Rename a file, replacing what is at `to`.
    ///
    /// # Errors
    /// A rename failure.
    fn rename(&mut self, from: &str, to: &str) -> io::Result<()>;
    /// Delete a file.
    ///
    /// # Errors
    /// A deletion failure.
    fn remove_file(&mut self, path: &str) -> io::Result<()>;
    /// Delete an empty folder.
    ///
    /// # Errors
    /// A deletion failure, a folder that is not empty included.
    fn remove_folder(&mut self, path: &str) -> io::Result<()>;
    /// Delete a folder and everything in it.
    ///
    /// # Errors
    /// A deletion failure.
    fn remove_tree(&mut self, path: &str) -> io::Result<()>;
    /// Whether a process with this executable name is running.
    ///
    /// # Errors
    /// The process list could not be read.
    fn running(&mut self, exe: &str) -> io::Result<bool>;
    /// A text value from the registry, `None` when it is absent or not text. Read only.
    fn registry(&mut self, hive: Hive, key: &str, value: &str) -> Option<String>;
    /// A folder Windows names.
    ///
    /// # Errors
    /// Windows did not give it.
    fn known_folder(&mut self, folder: Known) -> io::Result<String>;
    /// The program a shortcut opens, `None` when there is no shortcut file there.
    ///
    /// # Errors
    /// The shortcut could not be read.
    fn shortcut_target(&mut self, link: &str) -> io::Result<Option<String>>;
    /// Create or replace a shortcut.
    ///
    /// # Errors
    /// The shortcut could not be written.
    fn write_shortcut(&mut self, shortcut: &Shortcut) -> io::Result<()>;
    /// The time in seconds since 1970-01-01 UTC, for the log.
    fn now(&mut self) -> u64;
}

/// A UTC time for the log, `YYYY-MM-DDTHH:MM:SSZ`.
#[must_use]
pub fn utc_stamp(unix: u64) -> String {
    let (days, seconds) = (unix / 86_400, unix % 86_400);
    // Howard Hinnant's days-to-civil algorithm, for days since 1970-01-01.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// The SHA-256 of `bytes` in lowercase hex, as [`GAME_SHA256`] is written.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    sha256::sha256(bytes)
        .iter()
        .fold(String::new(), |mut text, byte| {
            let _infallible = write!(text, "{byte:02x}");
            text
        })
}

/// Whether two Windows paths name the same place: separators, a trailing backslash and ASCII
/// case do not count.
#[must_use]
pub fn same_path(a: &str, b: &str) -> bool {
    fn normal(path: &str) -> String {
        path.replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    }
    normal(a) == normal(b)
}

/// The folder a field's text names: without spaces around it and one pair of double quotes,
/// as Explorer's "Copy as path" adds.
#[must_use]
pub fn folder_text(text: &str) -> &str {
    let text = text.trim();
    text.strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .map_or(text, str::trim)
}

/// The text of a Windows error for a sentence: without the code Rust adds and the final stop;
/// empty for a failure Windows gave no words for.
#[must_use]
pub fn reason(error: &io::Error) -> String {
    let text = error.to_string();
    let text = match text.rfind(" (os error ") {
        Some(at) if text.ends_with(')') => text[..at].to_owned(),
        _ => text,
    };
    text.trim_end_matches('.').to_owned()
}
