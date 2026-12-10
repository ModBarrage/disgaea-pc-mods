//! Play (SPEC B20-B28), the command line (B40) and the log decision (B25).

use crate::setup::{options_text, read, read_options};
use crate::{
    Answer, Built, Choice, DLL, Decision, Failure, Fatal, GAME_SHA256, Host, LogRead, LogState,
    MENU_ANSWER, MENU_FLAG, MenuOption, SUBDATA_SHA256, Setup, Started, TABLES_ANSWER, TABLES_FLAG,
    build_tables, io_error, join,
};
use json::Value;

const PATIENCE_MS: u64 = 30_000;
const POLL_MS: u64 = 500;

/// One Windows command line from an argument list (`CPython` `subprocess.list2cmdline`).
#[must_use]
pub fn command_line(argv: &[String]) -> String {
    let mut line = String::new();
    for arg in argv {
        if !line.is_empty() {
            line.push(' ');
        }
        let quote = arg.is_empty() || arg.contains([' ', '\t']);
        if quote {
            line.push('"');
        }
        let mut backslashes = 0;
        for c in arg.chars() {
            match c {
                '\\' => backslashes += 1,
                '"' => {
                    line.push_str(&"\\".repeat(backslashes * 2));
                    backslashes = 0;
                    line.push_str("\\\"");
                }
                _ => {
                    line.push_str(&"\\".repeat(backslashes));
                    backslashes = 0;
                    line.push(c);
                }
            }
        }
        line.push_str(&"\\".repeat(backslashes));
        if quote {
            line.push_str(&"\\".repeat(backslashes));
            line.push('"');
        }
    }
    line
}

/// Whether the DLL's log answers for the child `pid` this launch started (B25).
#[must_use]
pub fn decide(log: &LogRead, before: &LogState, pid: u32, expected: &[Answer]) -> Decision {
    let ours = is_ours(log, before, pid);
    if ours
        && expected
            .iter()
            .all(|answer| log.text.contains(answer.ready))
    {
        Decision::Ready
    } else if ours
        && expected
            .iter()
            .any(|answer| log.text.contains(answer.refused))
    {
        Decision::Refused(log.text.trim().to_owned())
    } else {
        Decision::Wait
    }
}

/// SPEC `ours`: present, changed since the start, and written by this child.
fn is_ours(log: &LogRead, before: &LogState, pid: u32) -> bool {
    let first = log.text.split('\n').next().unwrap_or("").trim();
    log.state.is_some() && log.state != *before && first == format!("launch pid: {pid}")
}

/// The launcher's own log, written whole at each step.
struct Journal {
    path: String,
    lines: Vec<String>,
}

impl Journal {
    fn flush(&self, host: &mut impl Host) -> Result<(), Fatal> {
        let mut text = self.lines.join("\n");
        text.push('\n');
        host.write(&self.path, text.as_bytes())
            .map_err(|e| io_error("write", &self.path, &e))
    }

    fn add(&mut self, host: &mut impl Host, line: String) -> Result<(), Fatal> {
        self.lines.push(line);
        self.flush(host)
    }
}

/// A failure once the launcher's log exists: `failed: <message>` is added to it at best
/// effort, and the box names the log (B28).
fn logged(host: &mut impl Host, journal: &mut Journal, fatal: Fatal) -> Failure {
    let _logged = journal.add(host, format!("failed: {fatal}"));
    let log = journal.path.clone();
    fail(fatal, Some(&log))
}

fn fail(fatal: Fatal, log: Option<&str>) -> Failure {
    Failure {
        fatal,
        log: log.map(str::to_owned),
    }
}

/// Write `bytes` beside `path`, then rename it over `path`.
fn replace(host: &mut impl Host, path: &str, bytes: &[u8]) -> Result<(), Fatal> {
    let fresh = format!("{path}.loader-new");
    host.write(&fresh, bytes)
        .map_err(|e| io_error("write", &fresh, &e))?;
    host.rename(&fresh, path)
        .map_err(|e| io_error("replace", path, &e))
}

/// The saves of B22: loader.json when the box changed, the options file when `options` is given.
fn save(
    host: &mut impl Host,
    setup: &Setup,
    mod_menu: bool,
    options: Option<&std::collections::BTreeMap<String, bool>>,
) -> Result<(), Fatal> {
    let mods = join(&setup.game, "mods");
    if mod_menu == setup.mod_menu && options.is_none() {
        return Ok(());
    }
    host.create_folder(&mods)
        .map_err(|e| io_error("create", &mods, &e))?;
    if mod_menu != setup.mod_menu {
        let mut fields = match &setup.loader {
            Some(Value::Object(fields)) => fields.clone(),
            _ => std::collections::BTreeMap::default(),
        };
        fields.insert("mod_menu".to_owned(), Value::Bool(mod_menu));
        let text = format!("{}\n", Value::Object(fields).encode());
        replace(host, &join(&mods, "loader.json"), text.as_bytes())?;
    }
    if let Some(options) = options {
        replace(
            host,
            &join(&mods, "loader-options.txt"),
            options_text(options).as_bytes(),
        )?;
    }
    Ok(())
}

/// Save the choice, build and write the tables, start the game and wait for the DLL (B20-B28).
///
/// # Errors
/// The first [`Fatal`] in SPEC `precedence`, with the launcher's log when it was written.
pub fn play(host: &mut impl Host, setup: &Setup, choice: &Choice) -> Result<Started, Failure> {
    let (loaded, built) = prepare(host, setup, choice).map_err(|f| fail(f, None))?;
    host.create_folder(&setup.home)
        .map_err(|e| fail(io_error("create", &setup.home, &e), None))?;
    let mut journal = Journal {
        path: join(&setup.home, "launcher.log"),
        lines: vec![
            format!("game {}", setup.game),
            format!("mod menu {}", if choice.mod_menu { "on" } else { "off" }),
        ],
    };
    journal.lines.extend(
        loaded
            .iter()
            .map(|o| format!("option {} {}", o.key(), if o.on { "on" } else { "off" })),
    );
    journal.flush(host).map_err(|f| fail(f, None))?;
    let exe = join(&setup.game, "dis1_st.exe");
    let mut argv = vec![exe.clone()];
    let mut expected = Vec::new();
    if let Some(built) = &built {
        match write_tables(host, &setup.home, built) {
            Ok(flags) => argv.extend(flags),
            Err(fatal) => return Err(logged(host, &mut journal, fatal)),
        }
        expected = vec![MENU_ANSWER, TABLES_ANSWER];
    }
    let line = command_line(&argv);
    if let Err(fatal) = journal.add(host, format!("command {line}")) {
        return Err(logged(host, &mut journal, fatal));
    }
    let dll_log = join(&setup.game, "disgaea1-pc-input.log");
    let before = if expected.is_empty() {
        None
    } else {
        match host.log_state(&dll_log) {
            Ok(state) => state,
            Err(e) => return Err(logged(host, &mut journal, io_error("read", &dll_log, &e))),
        }
    };
    let pid = match host.start(&exe, &line, &setup.game) {
        Ok(pid) => pid,
        Err(e) => {
            let fatal = Fatal::Io(format!("Could not start {exe}: {e}"));
            return Err(logged(host, &mut journal, fatal));
        }
    };
    // The patience starts when start returns (SPEC `patience`).
    let origin = host.elapsed_ms();
    // From here a log line that cannot be written does not stop a started game.
    let _logged = journal.add(host, format!("started pid {pid}"));
    match wait(host, &dll_log, &before, pid, &expected, origin) {
        Ok(()) => {
            let _logged = journal.add(host, "ready".to_owned());
            Ok(Started { pid, line })
        }
        Err(fatal) => {
            host.stop();
            Err(logged(host, &mut journal, fatal))
        }
    }
}

/// The tables folder and its three files; the flags and paths of the command line (B24).
fn write_tables(host: &mut impl Host, home: &str, built: &Built) -> Result<[String; 5], Fatal> {
    let tables = join(home, "tables");
    host.create_folder(&tables)
        .map_err(|e| io_error("create", &tables, &e))?;
    let files = [
        ("MENU.TXT", built.menu.as_bytes()),
        ("TALK.DAT", &built.talk),
        ("SCRIPT.DAT", &built.script),
    ];
    for (name, bytes) in files {
        let path = join(&tables, name);
        host.write(&path, bytes)
            .map_err(|e| io_error("write", &path, &e))?;
    }
    Ok([
        MENU_FLAG.to_owned(),
        join(&tables, "MENU.TXT"),
        TABLES_FLAG.to_owned(),
        join(&tables, "TALK.DAT"),
        join(&tables, "SCRIPT.DAT"),
    ])
}

/// The guards, the options file read again, the tables and the saves (B20-B22): the loaded
/// options and, when they are any, the tables.
fn prepare(
    host: &mut impl Host,
    setup: &Setup,
    choice: &Choice,
) -> Result<(Vec<MenuOption>, Option<Built>), Fatal> {
    let mods = join(&setup.game, "mods");
    if host
        .running()
        .map_err(|e| Fatal::Io(format!("Could not list the running programs: {e}")))?
    {
        return Err(Fatal::Running);
    }
    // The executable is checked again: it may have changed while the window was open.
    let exe = join(&setup.game, "dis1_st.exe");
    match host
        .read_hashed(&exe)
        .map_err(|e| io_error("read", &exe, &e))?
    {
        None => return Err(Fatal::NoGame(setup.game.clone())),
        Some((_, digest)) if digest != GAME_SHA256 => return Err(Fatal::OtherGame(digest)),
        Some(_) => {}
    }
    let archive = join(&setup.game, "SUBDATA.DAT");
    let subdata = match host
        .read_hashed(&archive)
        .map_err(|e| io_error("read", &archive, &e))?
    {
        Some((bytes, digest)) if digest == SUBDATA_SHA256 => bytes,
        _ => return Err(Fatal::Archive),
    };
    // With the Mod Menu box on the DLL must be there; it is read, so a folder of its name
    // fails too, and its bytes are not checked (B21a).
    if choice.mod_menu {
        let dll = join(&setup.game, DLL);
        if host
            .read(&dll)
            .map_err(|e| io_error("read", &dll, &e))?
            .is_none()
        {
            return Err(Fatal::NoDll);
        }
    }
    let options_path = join(&mods, "loader-options.txt");
    let mut saved = match read(host, &options_path)? {
        None => std::collections::BTreeMap::default(),
        Some(bytes) => read_options(&bytes).map_err(Fatal::Options)?,
    };
    let changed: Vec<(String, bool)> = setup
        .options
        .iter()
        .filter_map(|o| {
            choice
                .options
                .get(&o.key())
                .filter(|on| **on != o.on)
                .map(|on| (o.key(), *on))
        })
        .collect();
    saved.extend(changed.iter().cloned());
    let loaded: Vec<MenuOption> = if choice.mod_menu {
        setup
            .options
            .iter()
            .map(|o| MenuOption {
                on: saved.get(&o.key()).copied().unwrap_or(false),
                ..o.clone()
            })
            .collect()
    } else {
        Vec::new()
    };
    let built = if loaded.is_empty() {
        None
    } else {
        Some(build_tables(&subdata, &loaded, &saved, &setup.installed)?)
    };
    save(
        host,
        setup,
        choice.mod_menu,
        (!changed.is_empty()).then_some(&saved),
    )?;
    Ok((loaded, built))
}

/// Read the DLL's log until it answers, refuses, the child exits or the patience runs out
/// (SPEC B25 and `patience`).
fn wait(
    host: &mut impl Host,
    path: &str,
    before: &LogState,
    pid: u32,
    expected: &[Answer],
    origin: u64,
) -> Result<(), Fatal> {
    if expected.is_empty() {
        return Ok(());
    }
    let mut kept: Option<String> = None;
    loop {
        // The state is taken before and after the read; a read whose two states differ may
        // mix an old text with a new state and is not judged.
        let first = host.log_state(path).unwrap_or(None);
        let text = match host.read(path) {
            Ok(Some(bytes)) => String::from_utf8_lossy(&bytes).into_owned(),
            _ => String::new(),
        };
        let state = host.log_state(path).unwrap_or(None);
        if first == state {
            let log = LogRead { text, state };
            match decide(&log, before, pid, expected) {
                Decision::Ready => return Ok(()),
                Decision::Refused(text) => return Err(Fatal::Refused(text)),
                Decision::Wait => {}
            }
            if is_ours(&log, before, pid) {
                kept = Some(log.text.trim().to_owned());
            }
        }
        if host.exited() {
            return Err(Fatal::Exited(kept));
        }
        let spent = host.elapsed_ms().saturating_sub(origin);
        if spent >= PATIENCE_MS {
            let Some(text) = kept else {
                return Err(Fatal::NoLog);
            };
            let missing = expected
                .iter()
                .find(|a| !text.contains(a.ready))
                .map_or("", |a| a.ready);
            return Err(Fatal::NoAnswer(missing, text));
        }
        host.sleep(POLL_MS.min(PATIENCE_MS - spent));
    }
}
