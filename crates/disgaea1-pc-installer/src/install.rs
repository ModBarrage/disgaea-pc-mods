//! Install and update (SPEC B20-B29): every file is written under a temporary name and read
//! back, then each is put in place by a rename and read back again; any failure puts back
//! every file Setup replaced and deletes every file and folder it added. The player's settings
//! and other packs are never touched. The shortcuts come after the files. The `.setup-new` and
//! `.setup-old` names beside the release's files are Setup's own: one an interrupted Setup
//! left is replaced, and deleted once every file is in place.

use crate::check::holds_install;
use crate::text;
use crate::{
    Entry, GAME_EXE, HOME, Host, Known, LAUNCHER, Payload, SETTINGS, SETUP_LOG, SHORTCUT,
    folder_text, join, reason, same_path,
};
use std::io;

/// The suffix of a file being written.
pub(crate) const NEW: &str = ".setup-new";
/// The suffix of a file being replaced, until the install is complete.
pub(crate) const OLD: &str = ".setup-old";

/// The two shortcut boxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// Create or update the desktop shortcut.
    pub desktop: bool,
    /// Create or update the Start menu shortcut.
    pub start_menu: bool,
}

/// A shortcut Setup writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    /// The `.lnk` file.
    pub link: String,
    /// The program it opens: the installed launcher.
    pub target: String,
    /// The folder the program starts in: the game folder.
    pub folder: String,
    /// The file whose first icon it shows: the game's executable.
    pub icon: String,
    /// The line shown when the pointer rests on it.
    pub description: String,
}

/// What became of one shortcut box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutResult {
    /// The box was not ticked.
    NotAsked,
    /// Written, new or over one that opened this install.
    Made,
    /// A same-named shortcut opens something else; it was left as it is.
    Kept,
    /// It could not be written or read; what Windows said.
    Failed(String),
}

/// A finished install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// The folder held an install before (an update or repair).
    pub updated: bool,
    /// A settings file was there before and was kept, so the mods start as the player left
    /// them; without one, all five start off (the launcher's default).
    pub settings: bool,
    /// The game's first start from Steam has not run on this PC (check B15).
    pub first_start: bool,
    /// The desktop shortcut.
    pub desktop: ShortcutResult,
    /// The Start menu shortcut.
    pub start_menu: ShortcutResult,
}

impl Installed {
    /// The last page's lines, in order.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if self.first_start {
            lines.push(text::FIRST_START.to_owned());
        }
        let shortcut = [&self.desktop, &self.start_menu]
            .iter()
            .any(|result| matches!(result, ShortcutResult::Made));
        lines.push(
            if shortcut {
                text::USE_SHORTCUT
            } else {
                text::USE_PROGRAM
            }
            .to_owned(),
        );
        lines.push(
            if self.settings {
                text::SETTINGS_KEPT
            } else {
                text::MODS_OFF
            }
            .to_owned(),
        );
        for (result, kept, failed) in [
            (&self.desktop, text::DESKTOP_KEPT, text::DESKTOP_FAILED),
            (
                &self.start_menu,
                text::START_MENU_KEPT,
                text::START_MENU_FAILED,
            ),
        ] {
            match result {
                ShortcutResult::Kept => lines.push(kept.to_owned()),
                ShortcutResult::Failed(why) => {
                    lines.push(format!("{failed} {}", text::windows_said(why)));
                }
                ShortcutResult::NotAsked | ShortcutResult::Made => {}
            }
        }
        lines
    }
}

/// A failed install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    /// The folder held an install before, which stays when every change was undone.
    pub updated: bool,
    /// The sentence saying what failed.
    pub reason: String,
    /// Every change was undone.
    pub restored: bool,
}

impl Failed {
    /// The last page's heading.
    #[must_use]
    pub fn heading(&self) -> &'static str {
        if self.updated {
            text::NOT_UPDATED
        } else {
            text::NOT_DONE
        }
    }

    /// The last page's lines, in order.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        vec![
            self.reason.clone(),
            if self.restored {
                text::UNDONE
            } else {
                text::NOT_UNDONE
            }
            .to_owned(),
        ]
    }
}

/// One file put in place: whether a file it replaced waits under the `.setup-old` name.
struct Placed {
    path: String,
    backup: bool,
}

/// Install the payload into `folder`, which [`crate::check`] passed with its write check.
///
/// # Errors
/// [`Failed`] when a file could not be written, read back or put in place; every change made
/// is then undone, and [`Failed::restored`] says whether that worked.
pub fn install(
    host: &mut impl Host,
    folder: &str,
    payload: &Payload,
    options: Options,
    first_start: bool,
) -> Result<Installed, Failed> {
    let folder = folder_text(folder);
    let updated = holds_install(host, folder, payload);
    let settings = SETTINGS
        .iter()
        .any(|name| matches!(host.entry(&join(folder, name)), Ok(Entry::File)));
    let mut log = vec![format!("install into {folder}")];
    let mut created = Vec::new();
    let mut staged = Vec::new();
    let mut placed = Vec::new();
    let result = write_all(
        host,
        folder,
        payload,
        &mut created,
        &mut staged,
        &mut placed,
    );
    let outcome = match result {
        Ok(()) => {
            // Every `.setup-old` file goes, this install's and any an interrupted Setup left; one
            // that cannot be deleted is noted, and the next install or Remove takes it.
            for file in payload.in_order() {
                let old = join(folder, &format!("{}{OLD}", file.path));
                if matches!(host.entry(&old), Ok(Entry::File))
                    && let Err(error) = host.remove_file(&old)
                {
                    log.push(format!("left {}{OLD}: {}", file.path, reason(&error)));
                }
            }
            for file in payload.in_order() {
                log.push(format!("wrote {} {}", file.path, file.sha256));
            }
            let target = join(folder, LAUNCHER);
            let desktop = shortcut(host, options.desktop, Known::Desktop, folder, &target);
            let start_menu = shortcut(host, options.start_menu, Known::Programs, folder, &target);
            log.push(format!("desktop shortcut: {desktop:?}"));
            log.push(format!("start menu shortcut: {start_menu:?}"));
            log.push("installed".to_owned());
            Ok(Installed {
                updated,
                settings,
                first_start,
                desktop,
                start_menu,
            })
        }
        Err(error) => {
            let restored = undo(host, folder, &created, &staged, &placed);
            let state = if restored {
                "every file put back"
            } else {
                "not every file put back"
            };
            log.push(format!("failed, {state}: {error}"));
            Err(Failed {
                updated,
                reason: error,
                restored,
            })
        }
    };
    write_log(host, &log);
    outcome
}

/// Stage every file, then put every file in place, recording each step for [`undo`].
fn write_all(
    host: &mut impl Host,
    folder: &str,
    payload: &Payload,
    created: &mut Vec<String>,
    staged: &mut Vec<String>,
    placed: &mut Vec<Placed>,
) -> Result<(), String> {
    let files = payload.in_order();
    for file in &files {
        let mut parent = String::new();
        for part in file
            .path
            .split('\\')
            .rev()
            .skip(1)
            .collect::<Vec<_>>()
            .iter()
            .rev()
        {
            parent = if parent.is_empty() {
                (*part).to_owned()
            } else {
                format!("{parent}\\{part}")
            };
            let path = join(folder, &parent);
            match host.entry(&path).map_err(said)? {
                Entry::Folder => {}
                Entry::Missing => {
                    host.create_folder(&path).map_err(said)?;
                    created.push(path);
                }
                Entry::File => return Err(text::not_a_folder(part)),
            }
        }
        let temporary = join(folder, &format!("{}{NEW}", file.path));
        staged.push(temporary.clone());
        host.write(&temporary, file.bytes).map_err(said)?;
        verify(host, &temporary, file.sha256)?;
    }
    for file in &files {
        let target = join(folder, file.path);
        let temporary = join(folder, &format!("{}{NEW}", file.path));
        let backup = host.entry(&target).map_err(said)? == Entry::File;
        if backup {
            host.rename(&target, &join(folder, &format!("{}{OLD}", file.path)))
                .map_err(said)?;
        }
        placed.push(Placed {
            path: file.path.to_owned(),
            backup,
        });
        host.rename(&temporary, &target).map_err(said)?;
        staged.retain(|path| path != &temporary);
        verify(host, &target, file.sha256)?;
    }
    Ok(())
}

/// Read a written file back and compare its SHA-256.
fn verify(host: &mut impl Host, path: &str, sha256: &str) -> Result<(), String> {
    match host.hash(path).map_err(said)? {
        Some(digest) if digest == sha256 => Ok(()),
        _ => Err(text::MISMATCH.to_owned()),
    }
}

/// A Windows failure as a sentence for the last page.
#[expect(clippy::needless_pass_by_value, reason = "used as a map_err function")]
fn said(error: io::Error) -> String {
    text::windows_said(&reason(&error))
}

/// Undo a failed install: put back each replaced file, delete each added file, temporary file
/// and folder. Whether everything was undone.
fn undo(
    host: &mut impl Host,
    folder: &str,
    created: &[String],
    staged: &[String],
    placed: &[Placed],
) -> bool {
    let mut restored = true;
    for file in placed.iter().rev() {
        let target = join(folder, &file.path);
        let backup = join(folder, &format!("{}{OLD}", file.path));
        // A recorded backup was made, so without it the replaced file is gone.
        let done = if file.backup {
            matches!(host.entry(&backup), Ok(Entry::File)) && host.rename(&backup, &target).is_ok()
        } else {
            match host.entry(&target) {
                Ok(Entry::Missing) => true,
                Ok(_) => host.remove_file(&target).is_ok(),
                Err(_) => false,
            }
        };
        restored &= done;
    }
    for temporary in staged {
        restored &= match host.entry(temporary) {
            Ok(Entry::Missing) => true,
            Ok(_) => host.remove_file(temporary).is_ok(),
            Err(_) => false,
        };
    }
    for path in created.iter().rev() {
        restored &= host.remove_folder(path).is_ok();
    }
    restored
}

/// Write one shortcut when its box is ticked, unless a same-named one opens something else.
fn shortcut(
    host: &mut impl Host,
    asked: bool,
    place: Known,
    folder: &str,
    target: &str,
) -> ShortcutResult {
    if !asked {
        return ShortcutResult::NotAsked;
    }
    let link = match host.known_folder(place) {
        Ok(place) => join(&place, SHORTCUT),
        Err(error) => return ShortcutResult::Failed(reason(&error)),
    };
    match host.shortcut_target(&link) {
        Ok(Some(existing)) if !same_path(&existing, target) => return ShortcutResult::Kept,
        Ok(_) => {}
        Err(error) => return ShortcutResult::Failed(reason(&error)),
    }
    let shortcut = Shortcut {
        link,
        target: target.to_owned(),
        folder: folder.to_owned(),
        icon: join(folder, GAME_EXE),
        description: text::SHORTCUT_DESCRIPTION.to_owned(),
    };
    match host.write_shortcut(&shortcut) {
        Ok(()) => ShortcutResult::Made,
        Err(error) => ShortcutResult::Failed(reason(&error)),
    }
}

/// Append these lines to `setup.log` in the launcher's home folder; a failure is not reported,
/// since the log is for troubleshooting only.
fn write_log(host: &mut impl Host, lines: &[String]) {
    let Ok(local) = host.known_folder(Known::LocalAppData) else {
        return;
    };
    let home = join(&local, HOME);
    if !matches!(host.entry(&home), Ok(Entry::Folder)) && host.create_folder(&home).is_err() {
        return;
    }
    let path = join(&home, SETUP_LOG);
    // A log that cannot be read is left as it is rather than written over.
    let Ok(bytes) = host.read(&path) else {
        return;
    };
    let mut bytes = bytes.unwrap_or_default();
    let stamp = crate::utc_stamp(host.now());
    for line in lines {
        bytes.extend_from_slice(format!("{stamp} {line}\r\n").as_bytes());
    }
    let _written = host.write(&path, &bytes);
}
