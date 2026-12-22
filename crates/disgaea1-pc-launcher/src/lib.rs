//! The Disgaea 1 PC mods launcher: everything but the window and the process calls, written
//! against [`Host`] so it is tested on any machine (`SPEC.json`). The Windows window and the real
//! host are `windows`, compiled on Windows only.

use std::collections::BTreeMap;
use std::fmt;
use std::io;

mod launch;
mod setup;
mod tables;
mod window;
#[cfg(windows)]
pub mod windows;

pub use launch::{command_line, decide, play};
pub use setup::startup;
pub use tables::build_tables;
pub use window::{Control, Event, Outcome, Window};

/// The proxy DLL's menu-file flag (PLAN D5).
pub const MENU_FLAG: &str = "--disgaea1-mods-menu";
/// The proxy DLL's tables flag, followed by the TALK and SCRIPT paths (PLAN D5).
pub const TABLES_FLAG: &str = "--disgaea1-mods-tables";
/// The window's title, and the home folder's name.
pub const TITLE: &str = "Disgaea PC Mods";
/// SHA-256 of the Steam `dis1_st.exe` the mods were made for.
pub const GAME_SHA256: &str = "61328136fe2b947df7e69711d3eb337ea3a03ca888cf4875a96f5231a64297d1";
/// SHA-256 of the stock `SUBDATA.DAT`.
pub const SUBDATA_SHA256: &str = "cd5e60a8306606a7c698b9b0494ee002e84262023bfc75638a1faf9b05bd9441";
/// The proxy DLL's file name in the game folder.
pub const DLL: &str = "XINPUT9_1_0.dll";

/// Every file, process and clock operation the launcher makes. Paths are Windows path text.
pub trait Host {
    /// A file's bytes, `None` when it does not exist.
    ///
    /// # Errors
    /// Any other read failure.
    fn read(&mut self, path: &str) -> io::Result<Option<Vec<u8>>>;
    /// A file's bytes and their SHA-256 in lowercase hex, `None` when it does not exist. The
    /// default reads the file and hashes it.
    ///
    /// # Errors
    /// As [`Host::read`].
    fn read_hashed(&mut self, path: &str) -> io::Result<Option<(Vec<u8>, String)>> {
        Ok(self.read(path)?.map(|bytes| {
            let digest = hex(&sha256::sha256(&bytes));
            (bytes, digest)
        }))
    }
    /// The names of the folders directly in `path`, empty when it does not exist.
    ///
    /// # Errors
    /// A listing failure.
    fn folders(&mut self, path: &str) -> io::Result<Vec<String>>;
    /// Create a folder and its missing parents.
    ///
    /// # Errors
    /// A creation failure.
    fn create_folder(&mut self, path: &str) -> io::Result<()>;
    /// Create or replace a file with these bytes.
    ///
    /// # Errors
    /// A write failure.
    fn write(&mut self, path: &str, bytes: &[u8]) -> io::Result<()>;
    /// Rename a file over another.
    ///
    /// # Errors
    /// A rename failure.
    fn rename(&mut self, from: &str, to: &str) -> io::Result<()>;
    /// Whether a Disgaea game process is running.
    ///
    /// # Errors
    /// The process list could not be read.
    fn running(&mut self) -> io::Result<bool>;
    /// The length and modified time of a file, `None` when it does not exist.
    ///
    /// # Errors
    /// Any other metadata failure.
    fn log_state(&mut self, path: &str) -> io::Result<LogState>;
    /// Start `exe` with this command line in `folder`; returns its process id.
    ///
    /// # Errors
    /// The process was not created.
    fn start(&mut self, exe: &str, line: &str, folder: &str) -> io::Result<u32>;
    /// Whether the child [`Host::start`] created has exited.
    fn exited(&mut self) -> bool;
    /// Stop the child [`Host::start`] created.
    fn stop(&mut self);
    /// Wait this many milliseconds.
    fn sleep(&mut self, ms: u64);
    /// Milliseconds since an arbitrary fixed point.
    fn elapsed_ms(&mut self) -> u64;
}

/// A file's length and modified time in nanoseconds, `None` when it does not exist.
pub type LogState = Option<(u64, u128)>;

/// What the startup read: the game folder, the home folder and the saved state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setup {
    /// The game folder, the launcher's own.
    pub game: String,
    /// The launcher's home folder.
    pub home: String,
    /// The saved Mod Menu switch.
    pub mod_menu: bool,
    /// `mods\loader.json` as read, kept whole.
    pub loader: Option<json::Value>,
    /// The shipped packs' options with their saved states, in release order.
    pub options: Vec<MenuOption>,
    /// `mods\loader-options.txt` as read.
    pub saved: BTreeMap<String, bool>,
    /// Folders in `mods\` this release does not load.
    pub unsupported: Vec<String>,
    /// Every folder in `mods\`.
    pub installed: Vec<String>,
}

/// One option of the in-game Mods menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuOption {
    /// Its pack's id.
    pub pack: String,
    /// Its id in the pack.
    pub id: String,
    /// Its label.
    pub label: String,
    /// Its scenario flag.
    pub flag: u16,
    /// Its mode row: label and SCRIPT id.
    pub mode: Option<(String, u32)>,
    /// Its state.
    pub on: bool,
}

impl MenuOption {
    /// `<pack>/<id>`, its key in the options file.
    #[must_use]
    pub fn key(&self) -> String {
        format!("{}/{}", self.pack, self.id)
    }
}

/// What Play chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// The Mod Menu box.
    pub mod_menu: bool,
    /// Every option's key and chosen state.
    pub options: BTreeMap<String, bool>,
}

/// The merged tables and the menu file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    /// TALK.DAT.
    pub talk: Vec<u8>,
    /// SCRIPT.DAT.
    pub script: Vec<u8>,
    /// MENU.TXT.
    pub menu: String,
}

/// A started game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started {
    /// The child's process id.
    pub pid: u32,
    /// The command line it was started with.
    pub line: String,
}

/// A failed Play: the error, and the launcher's log when this launch wrote one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// What stopped it.
    pub fatal: Fatal,
    /// `home\launcher.log`, once written.
    pub log: Option<String>,
}

/// The DLL's log as read after the start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogRead {
    /// Its text, empty when absent.
    pub text: String,
    /// Its state.
    pub state: LogState,
}

/// One awaited answer of the DLL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    /// The line it writes when done.
    pub ready: &'static str,
    /// The text of its refusal.
    pub refused: &'static str,
}

/// The menu file's answer.
pub const MENU_ANSWER: Answer = Answer {
    ready: "mod menu ready",
    refused: "mod menu refused",
};
/// The tables' answer.
pub const TABLES_ANSWER: Answer = Answer {
    ready: "lab tables bound",
    refused: "lab refused",
};

/// What the log says about this launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Every awaited line is there, written for this child.
    Ready,
    /// The DLL refused part of the launch; the log's text.
    Refused(String),
    /// Not yet.
    Wait,
}

/// A failure that stops the launcher, shown in a window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fatal {
    /// No `dis1_st.exe` in the game folder.
    NoGame(String),
    /// Another `dis1_st.exe`; its SHA-256.
    OtherGame(String),
    /// `mods\loader.json` cannot be used.
    LoaderJson(String),
    /// `mods\loader-options.txt` cannot be used.
    Options(String),
    /// A shipped pack manifest cannot be used.
    Manifest(&'static str, String),
    /// The shipped packs' combined flags or option count are invalid.
    PackOptions,
    /// A Disgaea game is running.
    Running,
    /// `SUBDATA.DAT` is missing or not stock.
    Archive,
    /// The proxy DLL is not in the game folder.
    NoDll,
    /// A shipped pack's `mod.json` is not in the game folder (startup, B05).
    NoPack(&'static str),
    /// The tables could not be built.
    Tables(String),
    /// The menu file would pass the DLL's limit.
    MenuTooLong,
    /// The DLL refused; its log.
    Refused(String),
    /// The game exited first; its log, if ours.
    Exited(Option<String>),
    /// No log of this launch in time.
    NoLog,
    /// A line never came; the line and the log.
    NoAnswer(&'static str, String),
    /// A file or process operation failed; what and why.
    Io(String),
}

impl fmt::Display for Fatal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoGame(game) => write!(
                f,
                "No dis1_st.exe in {game}. Put disgaea-pc-mods.exe in the Disgaea PC game folder, beside dis1_st.exe."
            ),
            Self::OtherGame(hash) => write!(
                f,
                "This dis1_st.exe is not the Steam release these mods were made for (SHA-256 {hash}). Verify the game's files in Steam."
            ),
            Self::LoaderJson(why) => write!(f, "mods\\loader.json: {why}"),
            Self::Options(why) => write!(f, "mods\\loader-options.txt: {why}"),
            Self::Manifest(pack, why) => write!(
                f,
                "mods\\{pack}\\mod.json: {why}. The mods cannot load without this file: copy the mods folder from the release into the game folder again, beside dis1_st.exe."
            ),
            Self::PackOptions => f.write_str(
                "The shipped packs need distinct option flags, at most five options and at most four modes. Copy the mods folder from the release into the game folder again, beside dis1_st.exe.",
            ),
            Self::Running => f.write_str("A Disgaea game is already running. Close it, then start disgaea-pc-mods again."),
            Self::Archive => f.write_str(
                "SUBDATA.DAT is not the game's own archive (it is missing or changed). This release needs the unmodified file: verify the game's files in Steam, then start disgaea-pc-mods again.",
            ),
            Self::NoDll => write!(
                f,
                "{DLL} is missing from the game folder, and the mods cannot load without it. Security software may have removed it. Copy it again from the release into the game folder, beside dis1_st.exe."
            ),
            Self::NoPack(pack) => write!(
                f,
                "mods\\{pack}\\mod.json is missing from the game folder, and the mods cannot load without it. Copy the mods folder from the release into the game folder, beside dis1_st.exe, then start disgaea-pc-mods again.",
            ),
            Self::Tables(why) => write!(f, "The game's tables could not be read: {why}"),
            Self::MenuTooLong => f.write_str(
                "The mod menu file would pass the proxy DLL's 4096 bytes: too many saved options of packs that are not loaded.",
            ),
            Self::Refused(log) => write!(f, "The proxy DLL refused part of this launch: {log}"),
            Self::Exited(log) => write!(
                f,
                "The game exited before the proxy DLL answered: {}",
                log.as_deref().unwrap_or("no log")
            ),
            Self::NoLog => f.write_str(
                "The proxy DLL wrote no log for this launch. Another mod's XINPUT9_1_0.dll may be in its place, or security software may have blocked it.",
            ),
            Self::NoAnswer(line, log) => write!(f, "The proxy DLL never reported '{line}': {log}"),
            Self::Io(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Fatal {}

impl Fatal {
    /// The text the error window shows: the message cut to 12 lines and 1200 characters, then
    /// the launcher's log when one was written.
    #[must_use]
    pub fn shown(&self, log: Option<&str>) -> String {
        const LINES: usize = 12;
        const CHARACTERS: usize = 1200;
        let reason = self.to_string();
        let mut text = if reason.lines().count() > LINES || reason.chars().count() > CHARACTERS {
            let head = reason.lines().take(LINES).collect::<Vec<_>>().join("\n");
            let cut: String = head.chars().take(CHARACTERS).collect();
            if log.is_some() {
                format!("{cut}\n... (the rest is in the log)")
            } else {
                format!("{cut}\n... (cut)")
            }
        } else {
            reason
        };
        if let Some(log) = log {
            text.push_str("\n\nThe launcher's log: ");
            text.push_str(log);
        }
        text
    }
}

/// `folder\name`.
#[must_use]
pub fn join(folder: &str, name: &str) -> String {
    format!("{}\\{name}", folder.trim_end_matches('\\'))
}

fn hex(digest: &[u8; 32]) -> String {
    use std::fmt::Write as _;
    digest.iter().fold(String::new(), |mut text, byte| {
        let _infallible = write!(text, "{byte:02x}");
        text
    })
}

fn io_error(what: &str, path: &str, error: &io::Error) -> Fatal {
    Fatal::Io(format!("Could not {what} {path}: {error}"))
}
