//! A recording host over an in-memory file system, and synthetic tables: no game bytes.
#![allow(dead_code, reason = "each test file uses a part")]

use disgaea1_pc_launcher::{
    DLL, GAME_SHA256, Host, LogState, SUBDATA_SHA256, Setup, join, startup,
};
use disgaea1_script_core::{File, Instruction, ScriptEntry, TalkCommand, TalkEntry};
use std::collections::{BTreeMap, BTreeSet};
use std::io;

pub(crate) const GAME: &str = "C:\\Games\\Disgaea PC";
pub(crate) const HOME: &str = "C:\\Users\\Player\\AppData\\Local\\Disgaea PC Mods";
pub(crate) const PID: u32 = 4242;

/// The released Walk Speed manifest.
pub(crate) const WALK_MANIFEST: &[u8] = br#"{
  "format": 1,
  "id": "walk-speed",
  "name": "Walk speed",
  "version": "0.10.0",
  "exe_sha256": "61328136fe2b947df7e69711d3eb337ea3a03ca888cf4875a96f5231a64297d1",
  "achievements": "keep",
  "options": [{"id":"walk-speed","label":"Walk speed","flag":3599}]
}"#;

/// The released Geo Speed manifest.
pub(crate) const GEO_MANIFEST: &str = r#"{
  "format": 1,
  "id": "geo-speed",
  "name": "Geo speed",
  "version": "0.10.0",
  "exe_sha256": "61328136fe2b947df7e69711d3eb337ea3a03ca888cf4875a96f5231a64297d1",
  "achievements": "keep",
  "options": [
    {"id": "geo-speed", "label": "Geo speed", "flag": 3598}
  ]
}"#;

/// One recorded host operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Op {
    CreateFolder(String),
    Write(String, Vec<u8>),
    Rename(String, String),
    Running,
    LogState(String),
    Start {
        exe: String,
        line: String,
        folder: String,
    },
    Stop,
    Sleep(u64),
}

#[derive(Debug, Default)]
pub(crate) struct Fake {
    /// The game folder the DLL's log is in.
    pub(crate) game: String,
    pub(crate) files: BTreeMap<String, Vec<u8>>,
    pub(crate) dirs: BTreeSet<String>,
    /// Hashes reported for these paths instead of their bytes' own.
    pub(crate) hashes: BTreeMap<String, String>,
    pub(crate) running: bool,
    pub(crate) ops: Vec<Op>,
    pub(crate) clock: u64,
    /// When the child started, by the clock.
    pub(crate) started_at: Option<u64>,
    /// The DLL log's text from this many ms after the start.
    pub(crate) answers: Vec<(u64, String)>,
    /// The child exits this many ms after the start.
    pub(crate) exit_after: Option<u64>,
    /// Paths whose write fails.
    pub(crate) refuse_write: BTreeSet<String>,
    /// Paths whose read fails.
    pub(crate) refuse_read: BTreeSet<String>,
    pub(crate) refuse_start: bool,
    /// Milliseconds each read of the DLL's log takes, by the clock.
    pub(crate) read_cost: u64,
    /// Reads of the DLL's log so far; a test fails past `MAX_LOG_READS` instead of
    /// looping without end on a wait that never advances the clock.
    pub(crate) log_reads: u64,
    /// The DLL log's state changes on every query, as a log being rewritten would.
    pub(crate) state_drift: bool,
    pub(crate) drift: u128,
    /// Paths whose write fails once the child has started.
    pub(crate) refuse_after_start: BTreeSet<String>,
    /// Milliseconds each write takes, by the clock.
    pub(crate) write_cost: u64,
}

/// More reads of the DLL's log than any wait makes (about 61 at the 500 ms poll).
const MAX_LOG_READS: u64 = 1000;

pub(crate) fn dll_log() -> String {
    join(GAME, "disgaea1-pc-input.log")
}

impl Fake {
    /// The game folder with the Steam executable, stock-hashed tables archive and the proxy DLL.
    pub(crate) fn game() -> Self {
        let mut fake = Self {
            game: GAME.to_owned(),
            ..Self::default()
        };
        let exe = join(GAME, "dis1_st.exe");
        fake.files
            .insert(exe.clone(), b"synthetic executable".to_vec());
        fake.hashes.insert(exe, GAME_SHA256.to_owned());
        let archive = join(GAME, "SUBDATA.DAT");
        fake.files
            .insert(archive.clone(), subdata(&talk_table(), &script_table()));
        fake.hashes.insert(archive, SUBDATA_SHA256.to_owned());
        fake.files
            .insert(join(GAME, DLL), b"synthetic proxy DLL".to_vec());
        fake
    }

    /// Plus both shipped packs.
    pub(crate) fn with_packs(mut self) -> Self {
        self.put("mods\\geo-speed\\mod.json", GEO_MANIFEST.as_bytes());
        self.put("mods\\walk-speed\\mod.json", WALK_MANIFEST);
        self
    }

    pub(crate) fn put(&mut self, relative: &str, bytes: &[u8]) {
        let path = join(GAME, relative);
        let mut folder = path.as_str();
        while let Some((parent, _)) = folder.rsplit_once('\\') {
            self.dirs.insert(parent.to_owned());
            folder = parent;
        }
        self.files.insert(path, bytes.to_vec());
    }

    pub(crate) fn setup(&mut self) -> Setup {
        let setup = startup(self, GAME, HOME).expect("startup");
        self.ops.clear();
        setup
    }

    fn since_start(&self) -> Option<u64> {
        self.started_at.map(|at| self.clock - at)
    }

    fn dll_text(&self) -> Option<(String, LogState)> {
        let since = self.since_start()?;
        self.answers
            .iter()
            .enumerate()
            .rev()
            .find(|(_, (at, _))| *at <= since)
            .map(|(index, (at, text))| {
                (
                    text.clone(),
                    Some((text.len() as u64, 1_000 + u128::from(*at) + index as u128)),
                )
            })
    }

    pub(crate) fn mutations(&self) -> Vec<&Op> {
        self.ops
            .iter()
            .filter(|op| {
                matches!(
                    op,
                    Op::CreateFolder(_) | Op::Write(..) | Op::Rename(..) | Op::Start { .. }
                )
            })
            .collect()
    }

    pub(crate) fn written(&self, path: &str) -> Option<&Vec<u8>> {
        self.files.get(path)
    }
}

impl Host for Fake {
    fn read(&mut self, path: &str) -> io::Result<Option<Vec<u8>>> {
        if path == join(&self.game, "disgaea1-pc-input.log") {
            self.log_reads += 1;
            assert!(self.log_reads <= MAX_LOG_READS, "the wait never ends");
            self.clock += self.read_cost;
        }
        if path == join(&self.game, "disgaea1-pc-input.log")
            && let Some((text, _)) = self.dll_text()
        {
            return Ok(Some(text.into_bytes()));
        }
        if self.refuse_read.contains(path) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "access denied",
            ));
        }
        Ok(self.files.get(path).cloned())
    }

    fn read_hashed(&mut self, path: &str) -> io::Result<Option<(Vec<u8>, String)>> {
        let Some(bytes) = self.read(path)? else {
            return Ok(None);
        };
        let digest = self
            .hashes
            .get(path)
            .cloned()
            .unwrap_or_else(|| hex(&bytes));
        Ok(Some((bytes, digest)))
    }

    fn folders(&mut self, path: &str) -> io::Result<Vec<String>> {
        let prefix = format!("{path}\\");
        Ok(self
            .dirs
            .iter()
            .filter_map(|dir| dir.strip_prefix(&prefix))
            .filter(|rest| !rest.contains('\\'))
            .rev()
            .map(str::to_owned)
            .collect())
    }

    fn create_folder(&mut self, path: &str) -> io::Result<()> {
        self.ops.push(Op::CreateFolder(path.to_owned()));
        self.dirs.insert(path.to_owned());
        Ok(())
    }

    fn write(&mut self, path: &str, bytes: &[u8]) -> io::Result<()> {
        self.ops.push(Op::Write(path.to_owned(), bytes.to_vec()));
        self.clock += self.write_cost;
        if self.started_at.is_some() && self.refuse_after_start.contains(path) {
            return Err(io::Error::other("refused"));
        }
        if self.refuse_write.contains(path) {
            return Err(io::Error::other("refused"));
        }
        self.files.insert(path.to_owned(), bytes.to_vec());
        Ok(())
    }

    fn rename(&mut self, from: &str, to: &str) -> io::Result<()> {
        self.ops.push(Op::Rename(from.to_owned(), to.to_owned()));
        let bytes = self
            .files
            .remove(from)
            .ok_or_else(|| io::Error::other("no such file"))?;
        self.files.insert(to.to_owned(), bytes);
        Ok(())
    }

    fn running(&mut self) -> io::Result<bool> {
        self.ops.push(Op::Running);
        Ok(self.running)
    }

    fn log_state(&mut self, path: &str) -> io::Result<LogState> {
        self.ops.push(Op::LogState(path.to_owned()));
        if path == join(&self.game, "disgaea1-pc-input.log") && self.state_drift {
            self.drift += 1;
            return Ok(Some((1, self.drift)));
        }
        if path == join(&self.game, "disgaea1-pc-input.log")
            && let Some((_, state)) = self.dll_text()
        {
            return Ok(state);
        }
        Ok(self.files.get(path).map(|bytes| (bytes.len() as u64, 7)))
    }

    fn start(&mut self, exe: &str, line: &str, folder: &str) -> io::Result<u32> {
        self.ops.push(Op::Start {
            exe: exe.to_owned(),
            line: line.to_owned(),
            folder: folder.to_owned(),
        });
        if self.refuse_start {
            return Err(io::Error::other("refused"));
        }
        self.started_at = Some(self.clock);
        Ok(PID)
    }

    fn exited(&mut self) -> bool {
        matches!((self.since_start(), self.exit_after), (Some(since), Some(after)) if since >= after)
    }

    fn stop(&mut self) {
        self.ops.push(Op::Stop);
    }

    fn sleep(&mut self, ms: u64) {
        self.ops.push(Op::Sleep(ms));
        self.clock += ms;
    }

    fn elapsed_ms(&mut self) -> u64 {
        self.clock
    }
}

/// SHA-256 in lowercase hex.
pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    sha256::sha256(bytes)
        .iter()
        .fold(String::new(), |mut text, byte| {
            let _infallible = write!(text, "{byte:02x}");
            text
        })
}

/// The release DLL's whole answer for the child, as `disgaea1-pc-input` writes it (its
/// README, "Two builds": line 2 is the release build's admission line).
pub(crate) fn ready_log() -> String {
    format!(
        "launch pid: {PID}\ngame build admitted; stock input\nmod menu ready: 2 options\nlab tables bound\n"
    )
}

fn talk(id: u32, text: u8) -> TalkEntry {
    TalkEntry {
        id,
        dungeon: 0,
        raw_search: 0,
        positive: vec![],
        negative: vec![101, 199],
        positive_unused: vec![0; 4],
        negative_unused: vec![0; 2],
        code: vec![
            TalkCommand::Text {
                opcode: 1,
                text: vec![0x82, 0x60 + text],
            },
            TalkCommand::Fixed {
                opcode: 0xff,
                args: vec![],
            },
        ],
    }
}

/// A synthetic TALK table: entries 100, 101 and 102.
pub(crate) fn talk_entries() -> Vec<TalkEntry> {
    vec![talk(100, 0), talk(101, 1), talk(102, 2)]
}

pub(crate) fn talk_table() -> Vec<u8> {
    File::Talk(talk_entries()).to_bytes().expect("talk")
}

/// A synthetic SCRIPT table: entries 1 and 2.
pub(crate) fn script_entries() -> Vec<ScriptEntry> {
    let wait = Instruction::Op {
        opcode: 0x01,
        args: vec![1, 0],
    };
    vec![
        ScriptEntry {
            id: 1,
            code: vec![wait.clone()],
            trailer: vec![],
        },
        ScriptEntry {
            id: 2,
            code: vec![wait],
            trailer: vec![],
        },
    ]
}

pub(crate) fn script_table() -> Vec<u8> {
    File::Script(script_entries()).to_bytes().expect("script")
}

fn padded(bytes: &[u8]) -> Vec<u8> {
    let mut bytes = bytes.to_vec();
    bytes.resize(bytes.len().div_ceil(16) * 16, 0);
    bytes
}

/// A synthetic SUBDATA.DAT holding one START.DAT whose members 0 and 1 are these tables.
pub(crate) fn subdata(talk: &[u8], script: &[u8]) -> Vec<u8> {
    let (script, talk) = (padded(script), padded(talk));
    let members = [
        disgaea1_ola_core::Member {
            id: None,
            data: &script,
        },
        disgaea1_ola_core::Member {
            id: None,
            data: &talk,
        },
    ];
    let plain = disgaea1_ola_core::encode(disgaea1_ola_core::Kind::Ola, &members).expect("ola");
    let packed = disgaea1_ola_core::Cola::compress(&plain).expect("cola");
    let rows = [
        pspfsv1_core::Member {
            name: "OTHER.DAT",
            decompressed_size: 0,
        },
        pspfsv1_core::Member {
            name: "START.DAT",
            decompressed_size: u32::try_from(plain.len()).expect("size"),
        },
    ];
    let layout = pspfsv1_core::Layout {
        sectors: false,
        groups: vec![],
        tail_zeros: 0,
    };
    let payloads: [&[u8]; 2] = [b"other", &packed];
    let mut out = Vec::new();
    pspfsv1_core::write_archive(&mut out, &rows, &layout, |i| {
        Ok(io::Cursor::new(payloads[i]))
    })
    .expect("pspfs");
    out
}
