//! A fake Windows for the tests: a case-insensitive file system, processes, registry values,
//! known folders and shortcuts, with failures, bad writes and vanishing files injected by
//! operation and path. The Steam files
//! are shaped like the PC's real ones (measured 2026-12-19; ids and sizes changed).
#![allow(dead_code, reason = "each test file uses part of this module")]

use disgaea1_pc_installer::{
    EARLIER_DLLS, Entry, GAME_EXE, GAME_SHA256, Hive, Host, Known, Payload, PayloadFile, SUBDATA,
    SUBDATA_SHA256, Shortcut, expected_paths, sha256_hex,
};
use std::collections::{BTreeMap, BTreeSet};
use std::io;

pub(crate) const STEAM: &str = "C:\\Program Files (x86)\\Steam";
pub(crate) const LIBRARY: &str = "E:\\SteamLibrary";
pub(crate) const GAME: &str = "E:\\SteamLibrary\\steamapps\\common\\Disgaea PC";
pub(crate) const DESKTOP: &str = "C:\\Users\\player\\Desktop";
pub(crate) const PROGRAMS: &str =
    "C:\\Users\\player\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs";
pub(crate) const LOCAL: &str = "C:\\Users\\player\\AppData\\Local";
pub(crate) const SYSTEM_X86: &str = "C:\\Windows\\SysWOW64";

/// `steamapps\libraryfolders.vdf` as Steam writes it: tabs, three libraries, the game in "1".
pub(crate) const LIBRARY_FOLDERS: &str = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n\t\t\"contentid\"\t\t\"1000000000000000001\"\n\t\t\"totalsize\"\t\t\"0\"\n\t\t\"update_clean_bytes_tally\"\t\t\"689512202\"\n\t\t\"time_last_update_verified\"\t\t\"1796891988\"\n\t\t\"apps\"\n\t\t{\n\t\t\t\"228980\"\t\t\"663837929\"\n\t\t}\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"E:\\\\SteamLibrary\"\n\t\t\"label\"\t\t\"Games\"\n\t\t\"contentid\"\t\t\"1000000000000000002\"\n\t\t\"totalsize\"\t\t\"3600691490816\"\n\t\t\"update_clean_bytes_tally\"\t\t\"2148631066\"\n\t\t\"time_last_update_verified\"\t\t\"1796307984\"\n\t\t\"apps\"\n\t\t{\n\t\t\t\"12200\"\t\t\"5329415078\"\n\t\t\t\"405900\"\t\t\"1745447743\"\n\t\t\t\"427520\"\t\t\"5363643066\"\n\t\t}\n\t}\n\t\"2\"\n\t{\n\t\t\"path\"\t\t\"S:\\\\Program Files (x86)\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n\t\t\"contentid\"\t\t\"1000000000000000003\"\n\t\t\"totalsize\"\t\t\"999105228800\"\n\t\t\"update_clean_bytes_tally\"\t\t\"0\"\n\t\t\"time_last_update_verified\"\t\t\"0\"\n\t\t\"apps\"\n\t\t{\n\t\t}\n\t}\n}\n";

/// `steamapps\appmanifest_405900.acf` as Steam writes it.
pub(crate) const APP_MANIFEST: &str = "\"AppState\"\n{\n\t\"appid\"\t\t\"405900\"\n\t\"Universe\"\t\t\"1\"\n\t\"LauncherPath\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\\\\steam.exe\"\n\t\"name\"\t\t\"Disgaea PC\"\n\t\"StateFlags\"\t\t\"4\"\n\t\"installdir\"\t\t\"Disgaea PC\"\n\t\"LastUpdated\"\t\t\"1794755363\"\n\t\"SizeOnDisk\"\t\t\"1745447743\"\n\t\"buildid\"\t\t\"1375097\"\n\t\"LastOwner\"\t\t\"76561190000000000\"\n\t\"InstalledDepots\"\n\t{\n\t\t\"405901\"\n\t\t{\n\t\t\t\"manifest\"\t\t\"1000000000000000004\"\n\t\t\t\"size\"\t\t\"1631859990\"\n\t\t}\n\t\t\"405903\"\n\t\t{\n\t\t\t\"manifest\"\t\t\"1000000000000000005\"\n\t\t\t\"size\"\t\t\"51085312\"\n\t\t}\n\t}\n\t\"SharedDepots\"\n\t{\n\t\t\"228985\"\t\t\"228980\"\n\t}\n\t\"UserConfig\"\n\t{\n\t\t\"language\"\t\t\"english\"\n\t}\n}\n";

/// An operation a test can make fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    Write,
    Rename,
    RemoveFile,
    RemoveFolder,
    CreateFolder,
    Shortcut,
    /// Reading or hashing a file.
    Read,
    /// Listing a folder.
    List,
    /// Naming a known folder; the path is the folder's name, such as `Desktop`.
    Known,
    /// Reading a shortcut's target.
    ShortcutRead,
    /// A write, or a rename onto this path, that succeeds but stores other bytes.
    Corrupt,
}

/// A fake Windows.
#[derive(Debug, Default)]
pub(crate) struct Fake {
    /// Files by lowercase path: the path as written, and the bytes.
    files: BTreeMap<String, (String, Vec<u8>)>,
    /// Folders by lowercase path: the path as written.
    folders: BTreeMap<String, String>,
    pub(crate) running: BTreeSet<String>,
    pub(crate) registry: BTreeMap<(String, String), String>,
    /// Shortcuts by lowercase path: their target.
    shortcuts: BTreeMap<String, Shortcut>,
    /// Failures: an operation on a path containing this text (ASCII case ignored), failing on
    /// on its nth such call (from 1) only.
    fails: Vec<(Op, String, usize)>,
    calls: BTreeMap<(String, String), usize>,
    /// After a successful operation on a path containing this text, this file disappears.
    vanish: Vec<(Op, String, String)>,
    /// Every read, hash, write, rename and removal made, in order.
    pub(crate) log: Vec<String>,
}

fn key(path: &str) -> String {
    path.replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

fn parent(path: &str) -> Option<String> {
    let path = path.trim_end_matches('\\');
    path.rfind('\\').map(|at| path[..at].to_owned())
}

fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "Access is denied. (os error 5)",
    )
}

impl Fake {
    /// A PC with Steam on C:, the game in the E: library with its stock files, OpenAL and the
    /// Visual C++ runtime in the 32-bit system folder, and nothing of ours.
    pub(crate) fn pc() -> Self {
        let mut fake = Self::default();
        for folder in [
            "C:\\",
            STEAM,
            "C:\\Program Files (x86)\\Steam\\steamapps",
            "E:\\",
            LIBRARY,
            "E:\\SteamLibrary\\steamapps",
            "E:\\SteamLibrary\\steamapps\\common",
            GAME,
            DESKTOP,
            PROGRAMS,
            LOCAL,
            SYSTEM_X86,
        ] {
            fake.folder(folder);
        }
        fake.registry.insert(
            (
                "current-user\\software\\valve\\steam".into(),
                "steampath".into(),
            ),
            "c:/program files (x86)/steam".into(),
        );
        fake.registry.insert(
            (
                "local-machine\\software\\wow6432node\\valve\\steam".into(),
                "installpath".into(),
            ),
            STEAM.into(),
        );
        fake.file(
            &format!("{STEAM}\\steamapps\\libraryfolders.vdf"),
            LIBRARY_FOLDERS.as_bytes(),
        );
        fake.file(
            &format!("{LIBRARY}\\steamapps\\appmanifest_405900.acf"),
            APP_MANIFEST.as_bytes(),
        );
        for name in ["OpenAL32.dll", "msvcr120.dll", "msvcp120.dll"] {
            fake.file(&format!("{SYSTEM_X86}\\{name}"), b"system library");
        }
        fake.stock(GAME);
        fake
    }

    /// The nine stock files in `folder`, with the stock `dis1_st.exe` and `SUBDATA.DAT`.
    pub(crate) fn stock(&mut self, folder: &str) {
        self.file(&format!("{folder}\\{GAME_EXE}"), &stock_bytes(GAME_EXE));
        self.file(&format!("{folder}\\{SUBDATA}"), &stock_bytes(SUBDATA));
        for name in [
            "DATA.DAT",
            "alut.dll",
            "game.cfg",
            "sdkencryptedappticket.dll",
            "steam_api.dll",
            "steam_appid.txt",
            "version.txt",
        ] {
            self.file(&format!("{folder}\\{name}"), name.as_bytes());
        }
    }

    pub(crate) fn folder(&mut self, path: &str) {
        self.folders.insert(key(path), path.to_owned());
    }

    pub(crate) fn file(&mut self, path: &str, bytes: &[u8]) {
        self.files
            .insert(key(path), (path.to_owned(), bytes.to_vec()));
    }

    pub(crate) fn bytes(&self, path: &str) -> Option<&[u8]> {
        self.files
            .get(&key(path))
            .map(|(_, bytes)| bytes.as_slice())
    }

    pub(crate) fn has_folder(&self, path: &str) -> bool {
        self.folders.contains_key(&key(path))
    }

    pub(crate) fn delete(&mut self, path: &str) {
        self.files.remove(&key(path));
        self.folders.remove(&key(path));
    }

    /// Every file and folder at or below `folder`, as written, folders ending in `\`, sorted
    /// by lowercase path.
    pub(crate) fn tree(&self, folder: &str) -> Vec<String> {
        let prefix = format!("{}\\", key(folder));
        let mut paths: Vec<(String, String)> = self
            .files
            .iter()
            .filter(|(k, _)| k.starts_with(&prefix))
            .map(|(k, (path, _))| (k.clone(), path[prefix.len()..].to_owned()))
            .chain(
                self.folders
                    .iter()
                    .filter(|(k, _)| k.starts_with(&prefix))
                    .map(|(k, path)| (k.clone(), format!("{}\\", &path[prefix.len()..]))),
            )
            .collect();
        paths.sort();
        paths.into_iter().map(|(_, path)| path).collect()
    }

    /// Every file below `folder` with its SHA-256, by lowercase path.
    pub(crate) fn hashes(&self, folder: &str) -> BTreeMap<String, String> {
        let prefix = format!("{}\\", key(folder));
        self.files
            .iter()
            .filter(|(k, _)| k.starts_with(&prefix))
            .map(|(k, (_, bytes))| (k.clone(), fake_sha256(bytes)))
            .collect()
    }

    pub(crate) fn fail(&mut self, op: Op, path: &str, nth_call: usize) {
        self.fails.push((op, path.to_ascii_lowercase(), nth_call));
    }

    /// After a successful `op` on a path containing `text`, delete the file `victim`.
    pub(crate) fn vanish_after(&mut self, op: Op, text: &str, victim: &str) {
        self.vanish
            .push((op, text.to_ascii_lowercase(), victim.to_owned()));
    }

    fn vanished(&mut self, op: Op, path: &str) {
        let lower = path.to_ascii_lowercase();
        for (vanish_op, text, victim) in self.vanish.clone() {
            if vanish_op == op && lower.contains(&text) {
                self.files.remove(&key(&victim));
            }
        }
    }

    pub(crate) fn shortcut(&self, link: &str) -> Option<&Shortcut> {
        self.shortcuts.get(&key(link))
    }

    pub(crate) fn put_shortcut(&mut self, link: &str, target: &str) {
        self.file(link, b"shortcut");
        self.shortcuts.insert(
            key(link),
            Shortcut {
                link: link.to_owned(),
                target: target.to_owned(),
                folder: String::new(),
                icon: String::new(),
                description: String::new(),
            },
        );
    }

    /// Whether an injected `op` fires on this call on `path`.
    fn hit(&mut self, op: Op, path: &str) -> bool {
        let lower = path.to_ascii_lowercase();
        let mut hit = false;
        for (fail_op, text, from_call) in self.fails.clone() {
            if fail_op == op && lower.contains(&text) {
                let count = self
                    .calls
                    .entry((format!("{op:?}"), text.clone()))
                    .or_insert(0);
                *count += 1;
                hit |= *count == from_call;
            }
        }
        hit
    }

    fn check(&mut self, op: Op, path: &str) -> io::Result<()> {
        if self.hit(op, path) {
            Err(denied())
        } else {
            Ok(())
        }
    }

    fn parent_exists(&self, path: &str) -> io::Result<()> {
        match parent(path) {
            Some(parent) if self.folders.contains_key(&key(&parent)) => Ok(()),
            _ => Err(io::Error::new(
                io::ErrorKind::NotFound,
                "The system cannot find the path specified. (os error 3)",
            )),
        }
    }
}

impl Host for Fake {
    fn read(&mut self, path: &str) -> io::Result<Option<Vec<u8>>> {
        self.check(Op::Read, path)?;
        self.log.push(format!("read {path}"));
        Ok(self.files.get(&key(path)).map(|(_, bytes)| bytes.clone()))
    }

    fn hash(&mut self, path: &str) -> io::Result<Option<String>> {
        self.check(Op::Read, path)?;
        self.log.push(format!("hash {path}"));
        Ok(self
            .files
            .get(&key(path))
            .map(|(_, bytes)| fake_sha256(bytes)))
    }

    fn entry(&mut self, path: &str) -> io::Result<Entry> {
        let k = key(path);
        Ok(if self.files.contains_key(&k) {
            Entry::File
        } else if self.folders.contains_key(&k) {
            Entry::Folder
        } else {
            Entry::Missing
        })
    }

    fn entries(&mut self, path: &str) -> io::Result<Vec<String>> {
        self.check(Op::List, path)?;
        let prefix = format!("{}\\", key(path));
        let direct = |k: &String| k.starts_with(&prefix) && !k[prefix.len()..].contains('\\');
        Ok(self
            .files
            .iter()
            .filter(|(k, _)| direct(k))
            .map(|(_, (p, _))| p.rsplit('\\').next().unwrap_or_default().to_owned())
            .chain(
                self.folders
                    .iter()
                    .filter(|(k, _)| direct(k))
                    .map(|(_, p)| p.rsplit('\\').next().unwrap_or_default().to_owned()),
            )
            .collect())
    }

    fn create_folder(&mut self, path: &str) -> io::Result<()> {
        self.check(Op::CreateFolder, path)?;
        self.parent_exists(path)?;
        self.log.push(format!("mkdir {path}"));
        self.folder(path);
        Ok(())
    }

    fn write(&mut self, path: &str, bytes: &[u8]) -> io::Result<()> {
        self.check(Op::Write, path)?;
        self.parent_exists(path)?;
        if self.folders.contains_key(&key(path)) {
            return Err(denied());
        }
        self.log.push(format!("write {path}"));
        let written = self
            .files
            .get(&key(path))
            .map_or_else(|| path.to_owned(), |(p, _)| p.clone());
        let mut bytes = bytes.to_vec();
        if self.hit(Op::Corrupt, path) {
            bytes.push(b'!');
        }
        self.files.insert(key(path), (written, bytes));
        self.vanished(Op::Write, path);
        Ok(())
    }

    fn rename(&mut self, from: &str, to: &str) -> io::Result<()> {
        self.check(Op::Rename, to)?;
        self.parent_exists(to)?;
        let Some((_, mut bytes)) = self.files.remove(&key(from)) else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "The system cannot find the file specified. (os error 2)",
            ));
        };
        self.log.push(format!("rename {from} -> {to}"));
        if self.hit(Op::Corrupt, to) {
            bytes.push(b'!');
        }
        self.files.insert(key(to), (to.to_owned(), bytes));
        self.vanished(Op::Rename, to);
        Ok(())
    }

    fn remove_file(&mut self, path: &str) -> io::Result<()> {
        self.check(Op::RemoveFile, path)?;
        if self.files.remove(&key(path)).is_none() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "not found"));
        }
        self.shortcuts.remove(&key(path));
        self.log.push(format!("delete {path}"));
        Ok(())
    }

    fn remove_folder(&mut self, path: &str) -> io::Result<()> {
        self.check(Op::RemoveFolder, path)?;
        if !self.entries(path)?.is_empty() {
            return Err(io::Error::other(
                "The directory is not empty. (os error 145)",
            ));
        }
        self.folders.remove(&key(path));
        self.log.push(format!("rmdir {path}"));
        Ok(())
    }

    fn remove_tree(&mut self, path: &str) -> io::Result<()> {
        self.check(Op::RemoveFolder, path)?;
        let k = key(path);
        let prefix = format!("{k}\\");
        self.files.retain(|f, _| !f.starts_with(&prefix));
        self.folders
            .retain(|f, _| f != &k && !f.starts_with(&prefix));
        self.log.push(format!("rmtree {path}"));
        Ok(())
    }

    fn running(&mut self, exe: &str) -> io::Result<bool> {
        Ok(self.running.contains(&exe.to_ascii_lowercase()))
    }

    fn registry(&mut self, hive: Hive, key_path: &str, value: &str) -> Option<String> {
        let hive = match hive {
            Hive::CurrentUser => "current-user",
            Hive::LocalMachine => "local-machine",
        };
        self.registry
            .get(&(
                format!("{hive}\\{}", key_path.to_ascii_lowercase()),
                value.to_ascii_lowercase(),
            ))
            .cloned()
    }

    fn known_folder(&mut self, folder: Known) -> io::Result<String> {
        self.check(Op::Known, &format!("{folder:?}"))?;
        Ok(match folder {
            Known::Desktop => DESKTOP,
            Known::Programs => PROGRAMS,
            Known::LocalAppData => LOCAL,
            Known::SystemX86 => SYSTEM_X86,
        }
        .to_owned())
    }

    fn shortcut_target(&mut self, link: &str) -> io::Result<Option<String>> {
        self.check(Op::ShortcutRead, link)?;
        Ok(self.shortcuts.get(&key(link)).map(|s| s.target.clone()))
    }

    fn write_shortcut(&mut self, shortcut: &Shortcut) -> io::Result<()> {
        self.check(Op::Shortcut, &shortcut.link)?;
        self.parent_exists(&shortcut.link)?;
        self.log.push(format!("shortcut {}", shortcut.link));
        self.file(&shortcut.link, b"shortcut");
        self.shortcuts.insert(key(&shortcut.link), shortcut.clone());
        Ok(())
    }

    fn now(&mut self) -> u64 {
        1_797_000_000
    }
}

/// Stand-in bytes for a stock file: the real ones are not in the repo, so [`Fake`] hashes
/// these to the real stock SHA-256.
pub(crate) fn stock_bytes(name: &str) -> Vec<u8> {
    format!("stock {name}").into_bytes()
}

/// Stand-in bytes for the DLL of an earlier release (indices 0–3: v0.10 through v0.13),
/// which [`Fake`] hashes to that release's real SHA-256.
pub(crate) fn earlier_dll(release: usize) -> Vec<u8> {
    format!("earlier dll {release}").into_bytes()
}

/// The SHA-256 [`Fake`] reports for these bytes.
fn fake_sha256(bytes: &[u8]) -> String {
    if bytes == stock_bytes(GAME_EXE).as_slice() {
        return GAME_SHA256.to_owned();
    }
    if bytes == stock_bytes(SUBDATA).as_slice() {
        return SUBDATA_SHA256.to_owned();
    }
    for (release, digest) in EARLIER_DLLS.iter().enumerate() {
        if bytes == earlier_dll(release).as_slice() {
            return (*digest).to_owned();
        }
    }
    sha256_hex(bytes)
}

/// The release's files as stand-in bytes, each with its SHA-256.
pub(crate) fn payload() -> Payload {
    let files: Vec<PayloadFile> = expected_paths()
        .into_iter()
        .map(|path| {
            let bytes: &'static [u8] = Box::leak(format!("candidate {path}").into_bytes().into());
            PayloadFile {
                path: Box::leak(path.into_boxed_str()),
                sha256: Box::leak(sha256_hex(bytes).into_boxed_str()),
                bytes,
            }
        })
        .collect();
    Payload::new(Box::leak(files.into_boxed_slice()))
}

/// The payload's bytes for one path.
pub(crate) fn payload_bytes(path: &str) -> Vec<u8> {
    format!("candidate {path}").into_bytes()
}
