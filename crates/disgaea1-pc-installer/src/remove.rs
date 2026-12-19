//! Remove (SPEC B40-B44): exactly the README's Remove list, after [`crate::check_remove`]
//! passed. The mod's DLL goes first, since a running game holds it; a file that cannot be
//! removed or read is named and the rest still goes, but the launcher, last, stays then, so
//! Setup offers Remove again. Nothing else in the game folder is touched.

use crate::install::{NEW, OLD};
use crate::text;
use crate::{
    DLL, DLL_LOG, Entry, HOME, Host, Known, LAUNCHER, LICENCE, PACKS, Payload, SETTINGS, SHORTCUT,
    expected_paths, folder_text, join, reason, same_path,
};

/// A finished Remove.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removed {
    /// What could not be removed or read: its path (or the Windows folder that could not be
    /// named) and what Windows said.
    pub left: Vec<(String, String)>,
}

impl Removed {
    /// The last page's heading.
    #[must_use]
    pub fn heading(&self) -> &'static str {
        if self.left.is_empty() {
            text::REMOVED
        } else {
            text::NOT_REMOVED
        }
    }

    /// The last page's lines, in order: what Windows said of the first file left (the
    /// page names no paths), then how to finish.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        match self.left.first() {
            None => vec![text::AS_BEFORE.to_owned()],
            Some((_, why)) => vec![text::windows_said(why), text::REMOVE_AGAIN.to_owned()],
        }
    }
}

/// Remove the install from `folder`, which [`crate::check_remove`] passed.
pub fn remove(host: &mut impl Host, folder: &str, payload: &Payload) -> Removed {
    let folder = folder_text(folder);
    let mut left = Vec::new();
    let launcher = join(folder, LAUNCHER);
    let dll = join(folder, DLL);
    // Another mod's DLL is not ours to remove; one that cannot be read is not known to be.
    match host.hash(&dll) {
        Ok(Some(digest)) if payload.ours(&digest) => file(host, &dll, &mut left),
        Ok(_) => {}
        Err(error) => left.push((dll, reason(&error))),
    }
    for name in [DLL_LOG, LICENCE] {
        file(host, &join(folder, name), &mut left);
    }
    let mods = join(folder, "mods");
    for pack in PACKS {
        let path = join(&mods, pack);
        match host.entry(&path) {
            Ok(Entry::Missing) => {}
            Ok(_) => {
                if let Err(error) = host.remove_tree(&path) {
                    left.push((path, reason(&error)));
                }
            }
            Err(error) => left.push((path, reason(&error))),
        }
    }
    for name in SETTINGS {
        file(host, &join(folder, name), &mut left);
    }
    // Setup's own names beside the release's files, which an interrupted Setup can leave.
    for path in expected_paths() {
        for suffix in [NEW, OLD] {
            file(host, &join(folder, &format!("{path}{suffix}")), &mut left);
        }
    }
    match host.entry(&mods) {
        Ok(Entry::Folder) => match host.entries(&mods) {
            Ok(names) if names.is_empty() => {
                if let Err(error) = host.remove_folder(&mods) {
                    left.push((mods, reason(&error)));
                }
            }
            Ok(_) => {}
            Err(error) => left.push((mods, reason(&error))),
        },
        Ok(_) => {}
        Err(error) => left.push((mods, reason(&error))),
    }
    match host.known_folder(Known::LocalAppData) {
        Ok(local) => {
            let home = join(&local, HOME);
            match host.entry(&home) {
                Ok(Entry::Folder) => {
                    if let Err(error) = host.remove_tree(&home) {
                        left.push((home, reason(&error)));
                    }
                }
                Ok(_) => {}
                Err(error) => left.push((home, reason(&error))),
            }
        }
        Err(error) => left.push((format!("{:?}", Known::LocalAppData), reason(&error))),
    }
    for place in [Known::Desktop, Known::Programs] {
        let link = match host.known_folder(place) {
            Ok(place) => join(&place, SHORTCUT),
            Err(error) => {
                left.push((format!("{place:?}"), reason(&error)));
                continue;
            }
        };
        match host.shortcut_target(&link) {
            Ok(Some(target)) if same_path(&target, &launcher) => file(host, &link, &mut left),
            Ok(_) => {}
            Err(error) => left.push((link, reason(&error))),
        }
    }
    // The launcher goes last, and only when all else went: while it stays, Setup still finds
    // the install and offers Remove again.
    if left.is_empty() {
        file(host, &launcher, &mut left);
    }
    Removed { left }
}

/// Remove one file if it is there.
fn file(host: &mut impl Host, path: &str, left: &mut Vec<(String, String)>) {
    match host.entry(path) {
        Ok(Entry::Missing) => {}
        Ok(_) => {
            if let Err(error) = host.remove_file(path) {
                left.push((path.to_owned(), reason(&error)));
            }
        }
        Err(error) => left.push((path.to_owned(), reason(&error))),
    }
}
