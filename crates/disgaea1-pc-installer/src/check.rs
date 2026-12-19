//! The checks before anything is written (SPEC B10-B17), in order: a folder, the payload,
//! `dis1_st.exe` there, the stock `dis1_st.exe` and `SUBDATA.DAT`, nothing running, no other
//! mod's `XINPUT9_1_0.dll`, and (when asked) a folder this account can write.

use crate::text;
use crate::{
    DLL, Entry, FIRST_START_LIBRARIES, GAME_EXE, GAME_SHA256, Host, Known, LAUNCHER, Payload,
    SUBDATA, SUBDATA_SHA256, folder_text, join, reason,
};

/// The probe file the write check creates and deletes at once.
pub(crate) const PROBE: &str = "disgaea-pc-mods-setup.check";

/// A folder that passed the checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ready {
    /// It holds an install of ours ([`holds_install`]).
    pub installed: bool,
    /// The game's first start from Steam has not installed the libraries it needs on this PC.
    pub first_start: bool,
}

/// Why Setup will not write to a folder. Each is one sentence in the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// No folder was given.
    NoFolder,
    /// The payload is not whole.
    Damaged,
    /// No `dis1_st.exe` in the folder.
    NoGame,
    /// `dis1_st.exe` or `SUBDATA.DAT` is not the stock file.
    NotStock,
    /// The game or the launcher is running.
    Running,
    /// A `XINPUT9_1_0.dll` that is not ours.
    OtherDll,
    /// The folder cannot be written; what Windows said.
    Unwritable(String),
    /// Remove on a folder without an install.
    NotInstalled,
    /// A file of the folder could not be read; what Windows said.
    Read(String),
}

impl Refusal {
    /// The sentence the window shows.
    #[must_use]
    pub fn sentence(&self) -> String {
        match self {
            Self::NoFolder => text::NOT_FOUND.to_owned(),
            Self::Damaged => text::DAMAGED.to_owned(),
            Self::NoGame => text::NO_GAME.to_owned(),
            Self::NotStock => text::NOT_STOCK.to_owned(),
            Self::Running => text::RUNNING.to_owned(),
            Self::OtherDll => text::OTHER_DLL.to_owned(),
            Self::Unwritable(_) => text::UNWRITABLE.to_owned(),
            Self::NotInstalled => text::NOT_INSTALLED.to_owned(),
            Self::Read(why) => format!("{} {}", text::READ_FAILED, text::windows_said(why)),
        }
    }
}

/// Run the checks on `folder`. `write` adds the write check, which creates and deletes one
/// probe file in the folder; the window runs it only when Install or Update is pressed.
///
/// # Errors
/// The first [`Refusal`] in the order above.
pub fn check(
    host: &mut impl Host,
    folder: &str,
    payload: &Payload,
    write: bool,
) -> Result<Ready, Refusal> {
    let folder = folder_text(folder);
    if folder.is_empty() {
        return Err(Refusal::NoFolder);
    }
    if !payload.whole() {
        return Err(Refusal::Damaged);
    }
    let exe = join(folder, GAME_EXE);
    if host.entry(&exe).map_err(|e| Refusal::Read(reason(&e)))? != Entry::File {
        return Err(Refusal::NoGame);
    }
    for (name, stock) in [(GAME_EXE, GAME_SHA256), (SUBDATA, SUBDATA_SHA256)] {
        let digest = host
            .hash(&join(folder, name))
            .map_err(|e| Refusal::Read(reason(&e)))?;
        if digest.as_deref() != Some(stock) {
            return Err(Refusal::NotStock);
        }
    }
    for program in [GAME_EXE, LAUNCHER] {
        if host
            .running(program)
            .map_err(|e| Refusal::Read(reason(&e)))?
        {
            return Err(Refusal::Running);
        }
    }
    if let Some(digest) = host
        .hash(&join(folder, DLL))
        .map_err(|e| Refusal::Read(reason(&e)))?
        && !payload.ours(&digest)
    {
        return Err(Refusal::OtherDll);
    }
    if write {
        let probe = join(folder, PROBE);
        host.write(&probe, b"")
            .and_then(|()| host.remove_file(&probe))
            .map_err(|e| Refusal::Unwritable(reason(&e)))?;
    }
    Ok(Ready {
        installed: holds_install(host, folder, payload),
        first_start: first_start_needed(host, folder),
    })
}

/// The checks before Remove (SPEC B40): a folder, `dis1_st.exe` there, an install of ours in
/// it, nothing running, and a folder this account can write. The game's own files need not be
/// stock.
///
/// # Errors
/// The first [`Refusal`] in that order.
pub fn check_remove(host: &mut impl Host, folder: &str, payload: &Payload) -> Result<(), Refusal> {
    let folder = folder_text(folder);
    if folder.is_empty() {
        return Err(Refusal::NoFolder);
    }
    if host
        .entry(&join(folder, GAME_EXE))
        .map_err(|e| Refusal::Read(reason(&e)))?
        != Entry::File
    {
        return Err(Refusal::NoGame);
    }
    if !holds_install(host, folder, payload) {
        return Err(Refusal::NotInstalled);
    }
    for program in [GAME_EXE, LAUNCHER] {
        if host
            .running(program)
            .map_err(|e| Refusal::Read(reason(&e)))?
        {
            return Err(Refusal::Running);
        }
    }
    let probe = join(folder, PROBE);
    host.write(&probe, b"")
        .and_then(|()| host.remove_file(&probe))
        .map_err(|e| Refusal::Unwritable(reason(&e)))
}

/// Whether the folder holds an install of ours (SPEC B14): it is a game folder (`dis1_st.exe`
/// is there) holding our launcher and either one of our DLLs or no DLL at all, a broken
/// install that Update or repair mends. A DLL that is not ours, or one that cannot be read,
/// makes it no install of ours; a folder the release zip was unpacked into is none either.
pub fn holds_install(host: &mut impl Host, folder: &str, payload: &Payload) -> bool {
    let folder = folder_text(folder);
    matches!(host.entry(&join(folder, GAME_EXE)), Ok(Entry::File))
        && matches!(host.entry(&join(folder, LAUNCHER)), Ok(Entry::File))
        && match host.hash(&join(folder, DLL)) {
            Ok(None) => true,
            Ok(Some(digest)) => payload.ours(&digest),
            Err(_) => false,
        }
}

/// Whether a library the game imports is in neither the game folder nor the 32-bit system
/// folder; also when the system folder cannot be named.
fn first_start_needed(host: &mut impl Host, folder: &str) -> bool {
    let Ok(system) = host.known_folder(Known::SystemX86) else {
        return true;
    };
    FIRST_START_LIBRARIES.iter().any(|name| {
        [folder, system.as_str()]
            .iter()
            .all(|place| !matches!(host.entry(&join(place, name)), Ok(Entry::File)))
    })
}
