//! Finding the Steam copy of Disgaea PC (SPEC B01-B06): Steam's folder from the registry, its
//! `steamapps\libraryfolders.vdf`, the library whose `steamapps\appmanifest_405900.acf`
//! exists, that manifest's `installdir`, and `dis1_st.exe` in the folder it names.
//!
//! The two files are Steam's quoted-text `KeyValues`, read here under the rules of
//! `rust/crates/valve-keyvalues` (which the public build cannot link: it is not in the pinned
//! arsenal): quoted keys paired with quoted strings or braced objects, only `\\` and `\"`
//! escaped, no control characters inside strings, at most 1 MiB and 32 levels.

use crate::{APP_ID, Entry, GAME_EXE, Hive, Host, join, same_path};

/// A `KeyValues` value: a string, or an object's pairs in document order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// A quoted string.
    Text(String),
    /// A braced object.
    Object(Vec<(String, Value)>),
}

impl Value {
    /// The first value under `key`, ASCII case ignored, when this is an object.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Self::Object(pairs) => pairs
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(key))
                .map(|(_, value)| value),
            Self::Text(_) => None,
        }
    }

    /// The string, when this is one.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Object(_) => None,
        }
    }
}

/// The registry values that name Steam's folder, in the order they are tried.
const STEAM_KEYS: [(Hive, &str, &str); 2] = [
    (Hive::CurrentUser, "Software\\Valve\\Steam", "SteamPath"),
    (
        Hive::LocalMachine,
        "SOFTWARE\\WOW6432Node\\Valve\\Steam",
        "InstallPath",
    ),
];

/// The game folder of the Steam copy, when Steam's files name one that holds `dis1_st.exe`.
pub fn find_game(host: &mut impl Host) -> Option<String> {
    let mut roots: Vec<String> = Vec::new();
    for (hive, key, value) in STEAM_KEYS {
        if let Some(path) = host.registry(hive, key, value) {
            push_unique(&mut roots, &windows_path(&path));
        }
    }
    let mut libraries: Vec<String> = Vec::new();
    for root in &roots {
        let listed = host
            .read(&join(root, "steamapps\\libraryfolders.vdf"))
            .ok()
            .flatten()
            .and_then(|bytes| parse_keyvalues(&bytes));
        if let Some(Value::Object(folders)) = listed.as_ref().and_then(|d| d.get("libraryfolders"))
        {
            for (_, folder) in folders {
                if let Some(path) = folder.get("path").and_then(Value::text) {
                    push_unique(&mut libraries, &windows_path(path));
                }
            }
        }
        // Steam's own folder is a library (entry "0" of the file on the PC).
        push_unique(&mut libraries, root);
    }
    for library in &libraries {
        let manifest = join(library, &format!("steamapps\\appmanifest_{APP_ID}.acf"));
        let Some(document) = host
            .read(&manifest)
            .ok()
            .flatten()
            .and_then(|bytes| parse_keyvalues(&bytes))
        else {
            continue;
        };
        let state = document.get("AppState");
        let app = state.and_then(|s| s.get("appid")).and_then(Value::text);
        if app.and_then(|id| id.parse::<u32>().ok()) != Some(APP_ID) {
            continue;
        }
        let Some(folder) = state
            .and_then(|s| s.get("installdir"))
            .and_then(Value::text)
            .filter(|name| plain_name(name))
        else {
            continue;
        };
        let game = join(&join(library, "steamapps\\common"), folder);
        if matches!(host.entry(&join(&game, GAME_EXE)), Ok(Entry::File)) {
            return Some(game);
        }
    }
    None
}

/// A folder name with no separator, not `.` or `..`.
fn plain_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['\\', '/', ':'])
}

/// Steam's registry path with backslashes (`SteamPath` is written with forward slashes).
fn windows_path(path: &str) -> String {
    path.replace('/', "\\").trim_end_matches('\\').to_owned()
}

/// Add a path once. Steam writes `SteamPath` in lower case; when the same folder is named
/// again in another case (`InstallPath`, `libraryfolders.vdf`), that spelling is kept, so the
/// field shows the folder as Windows spells it.
fn push_unique(paths: &mut Vec<String>, path: &str) {
    if path.is_empty() {
        return;
    }
    match paths.iter_mut().find(|known| same_path(known, path)) {
        Some(known) if *known == known.to_ascii_lowercase() => path.clone_into(known),
        Some(_) => {}
        None => paths.push(path.to_owned()),
    }
}

/// One quoted-text `KeyValues` document, `None` when it breaks the rules above.
#[must_use]
pub fn parse_keyvalues(bytes: &[u8]) -> Option<Value> {
    if bytes.len() > 1 << 20 {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let mut reader = Reader {
        chars: text
            .strip_prefix('\u{feff}')
            .unwrap_or(text)
            .chars()
            .peekable(),
        pairs: 0,
    };
    reader.object(0).map(Value::Object)
}

struct Reader<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
    pairs: usize,
}

impl Reader<'_> {
    fn token(&mut self) -> Option<char> {
        while self
            .chars
            .next_if(|c| matches!(c, ' ' | '\t' | '\r' | '\n'))
            .is_some()
        {}
        self.chars.next()
    }

    fn quoted(&mut self) -> Option<String> {
        let mut text = String::new();
        loop {
            match self.chars.next()? {
                '"' => return Some(text),
                '\\' => text.push(self.chars.next().filter(|c| matches!(c, '"' | '\\'))?),
                c if c.is_ascii_control() => return None,
                c => text.push(c),
            }
        }
    }

    fn object(&mut self, depth: usize) -> Option<Vec<(String, Value)>> {
        if depth > 32 {
            return None;
        }
        let mut pairs = Vec::new();
        loop {
            match self.token() {
                None if depth == 0 && !pairs.is_empty() => return Some(pairs),
                Some('}') if depth > 0 => return Some(pairs),
                Some('"') => {}
                _ => return None,
            }
            self.pairs += 1;
            if self.pairs > 65_536 {
                return None;
            }
            let key = self.quoted()?;
            let value = match self.token()? {
                '"' => Value::Text(self.quoted()?),
                '{' => Value::Object(self.object(depth + 1)?),
                _ => return None,
            };
            pairs.push((key, value));
        }
    }
}
