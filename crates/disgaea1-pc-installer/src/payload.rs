//! The files Setup installs, embedded when it is built (`build.rs`), and the check that they
//! are the release's whole set, each matching the SHA-256 recorded with it (SPEC B30-B31).

use crate::{DLL, EARLIER_DLLS, LAUNCHER, LICENCE, PACKS, sha256_hex};

/// One file Setup installs: its path in the game folder, its SHA-256 and its bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PayloadFile {
    /// Its path below the game folder, with backslashes.
    pub path: &'static str,
    /// Its SHA-256 in lowercase hex, recorded when Setup was built.
    pub sha256: &'static str,
    /// Its bytes.
    pub bytes: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/payload.rs"));

/// The files Setup carries.
#[derive(Debug, Clone, Copy)]
pub struct Payload {
    files: &'static [PayloadFile],
}

/// The release's files below the game folder, in the order Setup puts them in place: the pack
/// manifests, the licence, the mod, then the launcher, so a launcher in the folder means the
/// rest is there.
#[must_use]
pub fn expected_paths() -> Vec<String> {
    let mut paths: Vec<String> = PACKS
        .iter()
        .map(|pack| format!("mods\\{pack}\\mod.json"))
        .collect();
    paths.extend([LICENCE, DLL, LAUNCHER].map(str::to_owned));
    paths
}

impl Payload {
    /// The files built into this program.
    #[must_use]
    pub fn embedded() -> Self {
        Self { files: FILES }
    }

    /// These files (tests).
    #[must_use]
    pub fn new(files: &'static [PayloadFile]) -> Self {
        Self { files }
    }

    /// Whether the files are the release's whole set, one each, every one matching its SHA-256.
    #[must_use]
    pub fn whole(&self) -> bool {
        let expected = expected_paths();
        self.files.len() == expected.len()
            && expected.iter().all(|path| {
                let mut matching = self.files.iter().filter(|file| file.path == path);
                matches!(
                    (matching.next(), matching.next()),
                    (Some(file), None) if sha256_hex(file.bytes) == file.sha256
                )
            })
    }

    /// The files in install order ([`expected_paths`]); call after [`Payload::whole`].
    #[must_use]
    pub fn in_order(&self) -> Vec<PayloadFile> {
        expected_paths()
            .iter()
            .filter_map(|path| self.files.iter().find(|file| file.path == path).copied())
            .collect()
    }

    /// Whether a `XINPUT9_1_0.dll` with this SHA-256 is one of ours: an earlier release's or the
    /// one Setup carries.
    #[must_use]
    pub fn ours(&self, dll_sha256: &str) -> bool {
        EARLIER_DLLS.contains(&dll_sha256)
            || self
                .files
                .iter()
                .any(|file| file.path == DLL && file.sha256 == dll_sha256)
    }
}
