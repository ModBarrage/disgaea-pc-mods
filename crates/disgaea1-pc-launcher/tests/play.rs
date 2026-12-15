//! B20-B28 over the recording host, B40 and B45.
mod common;

use common::{Fake, GAME, HOME, Op, PID, dll_log, ready_log};
use disgaea1_pc_launcher::{
    Answer, Choice, Control, DLL, Decision, Event, Failure, Fatal, LogRead, MENU_ANSWER, MENU_FLAG,
    Outcome, Started, TABLES_ANSWER, TABLES_FLAG, Window, command_line, decide, join, play,
};
use std::collections::BTreeMap;

fn choice(mod_menu: bool, on: bool) -> Choice {
    Choice {
        mod_menu,
        options: BTreeMap::from([("geo-speed/geo-speed".to_owned(), on)]),
    }
}

fn ready() -> Fake {
    let mut fake = Fake::game().with_packs();
    fake.answers = vec![(1_000, ready_log())];
    fake
}

fn run(fake: &mut Fake, choice: &Choice) -> Result<Started, Failure> {
    let setup = fake.setup();
    let result = play(fake, &setup, choice);
    check_boundary(fake);
    result
}

/// B27: every `create_folder` target equals or is under home or `game\mods`; every write and rename
/// path is under one of them.
fn check_boundary(fake: &Fake) {
    let roots = [HOME.to_owned(), join(GAME, "mods")];
    let parts = |path: &str| {
        path.split('\\')
            .map(str::to_ascii_lowercase)
            .collect::<Vec<_>>()
    };
    let within = |path: &str, equal: bool| {
        roots.iter().any(|root| {
            let (root, path) = (parts(root), parts(path));
            path.starts_with(&root)
                && (path.len() > root.len() || equal)
                && !path
                    .iter()
                    .any(|part| part.is_empty() || part == "." || part == "..")
        })
    };
    for op in &fake.ops {
        match op {
            Op::CreateFolder(path) => assert!(within(path, true), "folder {path}"),
            Op::Write(path, _) => assert!(within(path, false), "write {path}"),
            Op::Rename(from, to) => assert!(
                within(from, false) && within(to, false),
                "rename {from} {to}"
            ),
            _ => {}
        }
    }
}

fn text(fake: &Fake, path: &str) -> String {
    String::from_utf8(fake.files.get(path).cloned().unwrap_or_default()).unwrap()
}

fn tables(name: &str) -> String {
    join(&join(HOME, "tables"), name)
}

#[test]
fn advanced_choices_reach_the_game_and_survive_restart_independently() {
    for (geo, walk) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut fake = ready();
        fake.put("mods\\other\\mod.json", b"unrecognized pack");
        fake.put(
            "mods\\loader-options.txt",
            b"disgaea1-mod-options 1\nother/speed on\n",
        );
        let setup = fake.setup();
        let mut window = Window::new(&setup);
        window.event(Event::Press(Control::Advanced));
        for (index, on) in [geo, walk].into_iter().enumerate() {
            if on {
                window.event(Event::Toggle(Control::Option(index)));
            }
        }
        window.event(Event::Press(Control::Back));
        let Some(Outcome::Play(choice)) = window.event(Event::Press(Control::Play)) else {
            panic!("Play must use the options from Advanced");
        };
        play(&mut fake, &setup, &choice).unwrap();
        check_boundary(&fake);
        let option = |on| if on { "on" } else { "off" };
        assert_eq!(
            text(&fake, &tables("MENU.TXT")),
            format!(
                "disgaea1-mod-menu 2\nopen 3600\ndone 3601\n\
                 option 3598 geo-speed/geo-speed {} Geo speed\n\
                 option 3599 walk-speed/walk-speed {} Walk speed\n\
                 keep other/speed on\n",
                option(geo),
                option(walk)
            )
        );
        assert_eq!(
            text(&fake, &join(GAME, "mods\\other\\mod.json")),
            "unrecognized pack"
        );
        assert_eq!(Window::new(&fake.setup()).pending(), [geo, walk]);
    }
}

#[test]
fn b20_a_running_game_stops_before_anything() {
    let mut fake = ready();
    fake.running = true;
    let failure = run(&mut fake, &choice(true, true)).unwrap_err();
    assert_eq!(
        failure,
        Failure {
            fatal: Fatal::Running,
            log: None
        }
    );
    assert_eq!(
        failure.fatal.to_string(),
        "A Disgaea game is already running. Close it, then start disgaea-pc-mods again."
    );
    assert_eq!(fake.mutations(), Vec::<&Op>::new());
}

#[test]
fn b21_a_changed_or_missing_archive_stops_before_anything() {
    for missing in [false, true] {
        let mut fake = ready();
        let archive = join(GAME, "SUBDATA.DAT");
        if missing {
            fake.files.remove(&archive);
        } else {
            fake.hashes.remove(&archive);
        }
        let failure = run(&mut fake, &choice(true, true)).unwrap_err();
        assert_eq!(
            failure,
            Failure {
                fatal: Fatal::Archive,
                log: None
            }
        );
        assert!(
            failure
                .fatal
                .to_string()
                .contains("verify the game's files in Steam")
        );
        assert!(fake.mutations().is_empty(), "{:?}", fake.ops);
    }
}

#[test]
fn b21a_a_missing_dll_stops_a_mod_menu_launch_before_anything() {
    // The shipped option on, the shipped option off, and a folder in the DLL's place: with
    // the Mod Menu box on each stops before any save or start. (A missing pack never reaches
    // Play: startup refuses it, B05.)
    for case in ["on", "off", "folder"] {
        let mut fake = ready();
        fake.files.remove(&join(GAME, DLL));
        if case == "folder" {
            fake.dirs.insert(join(GAME, DLL));
        }
        // A Mod Menu switch and an option change would both be saved after the check.
        fake.put("mods\\loader.json", br#"{"mod_menu": false}"#);
        let failure = run(&mut fake, &choice(true, case != "off")).unwrap_err();
        assert_eq!(
            failure,
            Failure {
                fatal: Fatal::NoDll,
                log: None
            },
            "{case}"
        );
        assert_eq!(
            failure.fatal.to_string(),
            "XINPUT9_1_0.dll is missing from the game folder, and the mods cannot load without it. Security software may have removed it. Copy it again from the release into the game folder, beside dis1_st.exe."
        );
        assert!(fake.mutations().is_empty(), "{case}: {:?}", fake.ops);
        assert!(!fake.ops.contains(&Op::LogState(dll_log())), "{case}");
    }
}

#[test]
fn b21a_the_dll_present_goes_on_and_mod_menu_off_needs_none() {
    let mut fake = ready();
    let started = run(&mut fake, &choice(true, true)).unwrap();
    assert!(started.line.contains(MENU_FLAG) && started.line.contains(TABLES_FLAG));

    let exe = join(GAME, "dis1_st.exe");
    let mut fake = ready();
    fake.files.remove(&join(GAME, DLL));
    fake.put("mods\\loader.json", br#"{"mod_menu": false}"#);
    let started = run(&mut fake, &choice(false, true)).unwrap();
    assert_eq!(started.line, format!("\"{exe}\""));
}

#[test]
fn b22_saves_only_what_changed_through_a_rename() {
    let mut fake = ready();
    fake.put("mods\\loader.json", br#"{"mod_menu": true, "keep": "me"}"#);
    fake.put(
        "mods\\loader-options.txt",
        b"disgaea1-mod-options 1\nother/x on\ngeo-speed/geo-speed off\n",
    );
    fake.dirs.insert(join(GAME, "mods\\other"));
    run(&mut fake, &choice(true, false)).unwrap();
    assert!(
        !fake.ops.iter().any(|op| matches!(op, Op::Rename(..))),
        "nothing changed: {:?}",
        fake.mutations()
    );

    let mut fake = ready();
    fake.put("mods\\loader.json", br#"{"mod_menu": true, "keep": "me"}"#);
    fake.put(
        "mods\\loader-options.txt",
        b"disgaea1-mod-options 1\nother/x on\ngeo-speed/geo-speed off\n",
    );
    run(&mut fake, &choice(false, true)).unwrap();
    let loader = join(GAME, "mods\\loader.json");
    let options = join(GAME, "mods\\loader-options.txt");
    let renames: Vec<_> = fake
        .ops
        .iter()
        .filter(|op| matches!(op, Op::Rename(..)))
        .collect();
    assert_eq!(
        renames,
        [
            &Op::Rename(format!("{loader}.loader-new"), loader.clone()),
            &Op::Rename(format!("{options}.loader-new"), options.clone())
        ]
    );
    let saved = text(&fake, &loader);
    assert!(
        saved.ends_with('\n') && !saved.trim_end().contains([' ', '\n']),
        "{saved:?}"
    );
    assert_eq!(
        json::parse(saved.as_bytes()).unwrap(),
        json::parse(br#"{"keep":"me","mod_menu":false}"#).unwrap()
    );
    assert_eq!(
        text(&fake, &options),
        "disgaea1-mod-options 1\ngeo-speed/geo-speed on\nother/x on\n"
    );
}

#[test]
fn b22_mods_folder_is_created_only_for_a_save() {
    // Nothing to save: a launch with the box and the option as saved asks for no folder.
    let mut fake = ready();
    run(&mut fake, &choice(true, false)).unwrap();
    let mods = join(GAME, "mods");
    assert!(!fake.ops.contains(&Op::CreateFolder(mods.clone())));
    let mut fake = Fake::game().with_packs();
    run(
        &mut fake,
        &Choice {
            mod_menu: false,
            options: BTreeMap::new(),
        },
    )
    .unwrap();
    let position = |op: &Op| fake.ops.iter().position(|o| o == op).unwrap();
    let loader = join(&mods, "loader.json");
    assert!(
        position(&Op::CreateFolder(mods.clone()))
            < position(&Op::Write(
                format!("{loader}.loader-new"),
                b"{\"mod_menu\":false}\n".to_vec()
            ))
    );
    assert_eq!(text(&fake, &loader), "{\"mod_menu\":false}\n");
}

#[test]
fn b23_mod_menu_off_starts_the_executable_alone() {
    let mut fake = ready();
    fake.put("mods\\loader.json", br#"{"mod_menu": false}"#);
    let started = run(&mut fake, &choice(false, true)).unwrap();
    let exe = join(GAME, "dis1_st.exe");
    assert_eq!(
        started,
        Started {
            pid: PID,
            line: format!("\"{exe}\"")
        }
    );
    assert!(
        !fake
            .ops
            .iter()
            .any(|op| matches!(op, Op::LogState(_) | Op::Sleep(_)))
    );
    assert!(
        !fake
            .ops
            .iter()
            .any(|op| matches!(op, Op::CreateFolder(p) if p.ends_with("tables")))
    );
    assert!(fake.ops.contains(&Op::Start {
        exe: exe.clone(),
        line: started.line.clone(),
        folder: GAME.to_owned()
    }));
}

#[test]
fn b24_tables_and_flags_with_the_mod_menu_on() {
    let mut fake = ready();
    let started = run(&mut fake, &choice(true, true)).unwrap();
    let exe = join(GAME, "dis1_st.exe");
    let argv = [
        exe.clone(),
        MENU_FLAG.into(),
        tables("MENU.TXT"),
        TABLES_FLAG.into(),
        tables("TALK.DAT"),
        tables("SCRIPT.DAT"),
    ];
    assert_eq!(started.line, command_line(&argv));
    assert_eq!(
        text(&fake, &tables("MENU.TXT")),
        "disgaea1-mod-menu 2\nopen 3600\ndone 3601\noption 3598 geo-speed/geo-speed on Geo speed\noption 3599 walk-speed/walk-speed off Walk speed\n"
    );
    let start = fake
        .ops
        .iter()
        .position(|op| matches!(op, Op::Start { .. }))
        .unwrap();
    let last_table = fake
        .ops
        .iter()
        .rposition(|op| matches!(op, Op::Write(p, _) if p.contains("\\tables\\")))
        .unwrap();
    assert!(last_table < start);
    let subdata = common::subdata(&common::talk_table(), &common::script_table());
    let setup = fake.setup();
    let mut loaded = setup.options.clone();
    loaded[0].on = true;
    let built = disgaea1_pc_launcher::build_tables(
        &subdata,
        &loaded,
        &BTreeMap::from([("geo-speed/geo-speed".to_owned(), true)]),
        &setup.installed,
    )
    .unwrap();
    assert_eq!(fake.files.get(&tables("TALK.DAT")), Some(&built.talk));
    assert_eq!(fake.files.get(&tables("SCRIPT.DAT")), Some(&built.script));
}

#[test]
fn b25_decide() {
    let expected = [MENU_ANSWER, TABLES_ANSWER];
    let read = |text: &str, state: Option<(u64, u128)>| LogRead {
        text: text.to_owned(),
        state,
    };
    let fresh = Some((10, 2));
    let before = Some((5, 1));
    assert_eq!(
        decide(&read(&ready_log(), fresh), &before, PID, &expected),
        Decision::Ready
    );
    assert_eq!(
        decide(&read(&ready_log(), before), &before, PID, &expected),
        Decision::Wait
    );
    assert_eq!(
        decide(&read(&ready_log(), None), &None, PID, &expected),
        Decision::Wait
    );
    assert_eq!(
        decide(&read(&ready_log(), fresh), &before, PID + 1, &expected),
        Decision::Wait
    );
    let refused = format!("launch pid: {PID}\nmod menu ready\nlab refused: bad\n");
    assert_eq!(
        decide(&read(&refused, fresh), &before, PID, &expected),
        Decision::Refused(refused.trim().to_owned())
    );
    let both = format!("{}lab refused\n", ready_log());
    assert_eq!(
        decide(&read(&both, fresh), &before, PID, &expected),
        Decision::Ready
    );
    let partial = format!("launch pid: {PID}\nmod menu ready\n");
    assert_eq!(
        decide(&read(&partial, fresh), &before, PID, &expected),
        Decision::Wait
    );
    let extra = format!(
        "launch pid: {PID}\nan earlier status line\nmod menu ready: 1 options\nlab tables bound\n"
    );
    assert_eq!(
        decide(&read(&extra, fresh), &before, PID, &expected),
        Decision::Ready
    );
    let none: [Answer; 0] = [];
    assert_eq!(
        decide(&read(&partial, fresh), &before, PID, &none),
        Decision::Ready
    );
}

#[test]
fn b25_ready_refused_exited_and_timeouts() {
    let mut fake = ready();
    fake.put("disgaea1-pc-input.log", b"launch pid: 1\nold\n");
    assert!(run(&mut fake, &choice(true, true)).is_ok());

    let mut fake = ready();
    let refused = format!("launch pid: {PID}\nmod menu refused: no\n");
    fake.answers = vec![(0, refused.clone())];
    let failure = run(&mut fake, &choice(true, true)).unwrap_err();
    assert_eq!(failure.fatal, Fatal::Refused(refused.trim().to_owned()));
    assert_eq!(failure.log, Some(join(HOME, "launcher.log")));

    let mut fake = ready();
    fake.answers = vec![(500, format!("launch pid: {PID}\nmod menu ready\n"))];
    fake.exit_after = Some(1_500);
    let failure = run(&mut fake, &choice(true, true)).unwrap_err();
    assert_eq!(
        failure.fatal,
        Fatal::Exited(Some(format!("launch pid: {PID}\nmod menu ready")))
    );

    let mut fake = ready();
    fake.answers = vec![];
    fake.exit_after = Some(0);
    let failure = run(&mut fake, &choice(true, true)).unwrap_err();
    assert_eq!(failure.fatal, Fatal::Exited(None));
    assert!(failure.fatal.to_string().ends_with("answered: no log"));

    let mut fake = ready();
    fake.answers = vec![];
    let failure = run(&mut fake, &choice(true, true)).unwrap_err();
    assert_eq!(failure.fatal, Fatal::NoLog);

    let mut fake = ready();
    fake.answers = vec![(2_000, format!("launch pid: {PID}\nmod menu ready\n"))];
    let failure = run(&mut fake, &choice(true, true)).unwrap_err();
    assert_eq!(
        failure.fatal,
        Fatal::NoAnswer(
            "lab tables bound",
            format!("launch pid: {PID}\nmod menu ready")
        )
    );
}

#[test]
fn b25_patience_reads_at_once_and_at_the_deadline() {
    let mut fake = ready();
    fake.answers = vec![(0, ready_log())];
    run(&mut fake, &choice(true, true)).unwrap();
    assert!(!fake.ops.iter().any(|op| matches!(op, Op::Sleep(_))));

    let mut fake = ready();
    fake.answers = vec![(30_000, ready_log())];
    run(&mut fake, &choice(true, true)).unwrap();
    let slept: u64 = fake
        .ops
        .iter()
        .filter_map(|op| {
            if let Op::Sleep(ms) = op {
                Some(*ms)
            } else {
                None
            }
        })
        .sum();
    assert_eq!(slept, 30_000);
    assert!(
        fake.ops
            .iter()
            .all(|op| !matches!(op, Op::Sleep(ms) if *ms > 500))
    );

    let mut fake = ready();
    fake.answers = vec![(30_001, ready_log())];
    assert_eq!(
        run(&mut fake, &choice(true, true)).unwrap_err().fatal,
        Fatal::NoLog
    );
    // Reads that take time: the last sleep is cut to the deadline, so the timeout read
    // comes at 30000 ms plus one read, not up to a poll later.
    let mut fake = ready();
    fake.read_cost = 7;
    fake.answers = vec![(40_000, ready_log())];
    assert_eq!(
        run(&mut fake, &choice(true, true)).unwrap_err().fatal,
        Fatal::NoLog
    );
    assert_eq!(fake.clock - fake.started_at.unwrap(), 30_007);
}

#[test]
fn b45_a_reason_of_exactly_twelve_lines_is_shown_whole() {
    let twelve = (1..=12)
        .map(|n| format!("line {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    let shown = Fatal::Refused(twelve.clone()).shown(None);
    assert!(shown.ends_with("line 12") && !shown.contains("the rest is in the log"));
    let shown = Fatal::Refused(format!("{twelve}\nline 13")).shown(None);
    assert!(shown.ends_with("\n... (cut)") && !shown.contains("line 13"));
}

#[test]
fn b26_stop_once_on_failure_never_on_success() {
    let stops = |fake: &Fake| fake.ops.iter().filter(|op| **op == Op::Stop).count();
    let mut fake = ready();
    run(&mut fake, &choice(true, true)).unwrap();
    assert_eq!(stops(&fake), 0);
    let mut fake = ready();
    fake.answers = vec![];
    run(&mut fake, &choice(true, true)).unwrap_err();
    assert_eq!(stops(&fake), 1);
    let mut fake = ready();
    fake.refuse_start = true;
    let failure = run(&mut fake, &choice(true, true)).unwrap_err();
    assert!(matches!(failure.fatal, Fatal::Io(ref why) if why.starts_with("Could not start")));
    assert_eq!(stops(&fake), 0);
}

#[test]
fn b28_launcher_log_snapshots() {
    let log = join(HOME, "launcher.log");
    let mut fake = ready();
    let started = run(&mut fake, &choice(true, true)).unwrap();
    let head = format!(
        "game {GAME}\nmod menu on\noption geo-speed/geo-speed on\noption walk-speed/walk-speed off\n"
    );
    let writes: Vec<String> = fake
        .ops
        .iter()
        .filter_map(|op| match op {
            Op::Write(path, bytes) if *path == log => {
                Some(String::from_utf8(bytes.clone()).unwrap())
            }
            _ => None,
        })
        .collect();
    let command = format!("{head}command {}\n", started.line);
    assert_eq!(
        writes,
        [
            head.clone(),
            command.clone(),
            format!("{command}started pid {PID}\n"),
            format!("{command}started pid {PID}\nready\n")
        ]
    );
    let first = fake
        .ops
        .iter()
        .position(|op| matches!(op, Op::Write(p, _) if *p == log))
        .unwrap();
    let home = fake
        .ops
        .iter()
        .position(|op| *op == Op::CreateFolder(HOME.to_owned()))
        .unwrap();
    assert!(home < first);

    let mut fake = ready();
    fake.answers = vec![];
    run(&mut fake, &choice(true, true)).unwrap_err();
    assert!(text(&fake, &log).ends_with(&format!("started pid {PID}\nfailed: {}\n", Fatal::NoLog)));

    let mut fake = ready();
    fake.refuse_write.insert(log.clone());
    let failure = run(&mut fake, &choice(true, true)).unwrap_err();
    assert!(matches!(
        failure,
        Failure {
            fatal: Fatal::Io(_),
            log: None
        }
    ));
    assert!(!fake.ops.iter().any(|op| matches!(op, Op::Start { .. })));
}

#[test]
fn b40_command_line_is_list2cmdline() {
    let line =
        |args: &[&str]| command_line(&args.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>());
    assert_eq!(line(&["a", "b c", ""]), "a \"b c\" \"\"");
    assert_eq!(line(&["tab\there"]), "\"tab\there\"");
    assert_eq!(line(&["a\\\\\"b"]), "a\\\\\\\\\\\"b");
    assert_eq!(line(&["a\\b"]), "a\\b");
    assert_eq!(line(&["x y\\"]), "\"x y\\\\\"");
    assert_eq!(line(&["x\\"]), "x\\");
    assert_eq!(line(&["\""]), "\\\"");
}

#[test]
fn b45_shown_text_is_cut_and_names_the_log() {
    let long = Fatal::Refused(
        (0..20)
            .map(|n| format!("line {n}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let shown = long.shown(Some("C:\\log.txt"));
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines.len(), 12 + 1 + 2);
    assert_eq!(lines[12], "... (the rest is in the log)");
    assert_eq!(
        (lines[13], lines[14]),
        ("", "The launcher's log: C:\\log.txt")
    );
    let wide = Fatal::Io("é".repeat(1300));
    assert_eq!(wide.shown(None), format!("{}\n... (cut)", "é".repeat(1200)));
    assert!(wide.shown(Some("L")).starts_with(&format!(
        "{}\n... (the rest is in the log)\n\n",
        "é".repeat(1200)
    )));
    assert_eq!(Fatal::Running.shown(None), Fatal::Running.to_string());
}

#[test]
fn b27_dll_log_path_is_only_read() {
    let mut fake = ready();
    run(&mut fake, &choice(true, true)).unwrap();
    assert!(
        fake.ops
            .iter()
            .all(|op| !matches!(op, Op::Write(p, _) | Op::Rename(p, _) if *p == dll_log()))
    );
}

#[test]
fn b24_option_off_with_the_mod_menu_on_still_passes_the_menu() {
    let mut fake = ready();
    let started = run(&mut fake, &choice(true, false)).unwrap();
    assert!(started.line.contains(MENU_FLAG) && started.line.contains(TABLES_FLAG));
    assert_eq!(
        text(&fake, &tables("MENU.TXT")),
        "disgaea1-mod-menu 2\nopen 3600\ndone 3601\noption 3598 geo-speed/geo-speed off Geo speed\noption 3599 walk-speed/walk-speed off Walk speed\n"
    );
}

#[test]
fn b45_every_fatal_error_has_a_message_for_the_window() {
    let all = [
        Fatal::NoGame(GAME.into()),
        Fatal::OtherGame("00".into()),
        Fatal::LoaderJson("x".into()),
        Fatal::Options("x".into()),
        Fatal::Manifest("geo-speed", "x".into()),
        Fatal::PackOptions,
        Fatal::Running,
        Fatal::Archive,
        Fatal::NoDll,
        Fatal::NoPack("geo-speed"),
        Fatal::Tables("x".into()),
        Fatal::MenuTooLong,
        Fatal::Refused("x".into()),
        Fatal::Exited(None),
        Fatal::NoLog,
        Fatal::NoAnswer("lab tables bound", "x".into()),
        Fatal::Io("x".into()),
    ];
    for fatal in all {
        let shown = fatal.shown(Some("C:\\log"));
        assert!(
            shown.len() > 10 && shown.ends_with("The launcher's log: C:\\log"),
            "{fatal:?}"
        );
    }
}

fn log_lines(fake: &Fake) -> Vec<String> {
    text(fake, &join(HOME, "launcher.log"))
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn b20a_the_executable_is_checked_again_at_play() {
    for removed in [false, true] {
        let mut fake = ready();
        let setup = fake.setup();
        let exe = join(GAME, "dis1_st.exe");
        if removed {
            fake.files.remove(&exe);
        } else {
            fake.hashes.remove(&exe);
        }
        let failure = play(&mut fake, &setup, &choice(true, true)).unwrap_err();
        match (removed, &failure.fatal) {
            (true, Fatal::NoGame(_)) | (false, Fatal::OtherGame(_)) => {}
            other => panic!("{other:?}"),
        }
        assert_eq!(failure.log, None);
        assert!(fake.mutations().is_empty(), "{:?}", fake.ops);
    }
}

#[test]
fn b25_a_read_between_two_different_states_is_not_decided() {
    // A ready log with this child's pid was there before; its state moves on every query,
    // so no read is stable and nothing may admit the launch.
    let mut fake = ready();
    fake.state_drift = true;
    fake.answers = vec![(0, ready_log())];
    let failure = run(&mut fake, &choice(true, true)).unwrap_err();
    assert_eq!(failure.fatal, Fatal::NoLog);
}

#[test]
fn b25_the_patience_starts_when_start_returns() {
    let mut fake = ready();
    fake.write_cost = 1_000;
    fake.answers = vec![];
    assert_eq!(
        run(&mut fake, &choice(true, true)).unwrap_err().fatal,
        Fatal::NoLog
    );
    // 30000 ms of patience from the start, then the `failed:` write.
    assert_eq!(fake.clock - fake.started_at.unwrap(), 31_000);
}

#[test]
fn b22_play_reads_the_options_again_and_keeps_other_packs() {
    let mut fake = ready();
    fake.dirs.insert(join(GAME, "mods\\other"));
    let setup = fake.setup();
    // Changed by hand while the window was open.
    fake.put(
        "mods\\loader-options.txt",
        b"disgaea1-mod-options 1\nother/x on\n",
    );
    play(&mut fake, &setup, &choice(true, true)).unwrap();
    check_boundary(&fake);
    assert_eq!(
        text(&fake, &join(GAME, "mods\\loader-options.txt")),
        "disgaea1-mod-options 1\ngeo-speed/geo-speed on\nother/x on\n"
    );
    assert_eq!(
        text(&fake, &tables("MENU.TXT")),
        "disgaea1-mod-menu 2\nopen 3600\ndone 3601\noption 3598 geo-speed/geo-speed on Geo speed\noption 3599 walk-speed/walk-speed off Walk speed\nkeep other/x on\n"
    );
    assert!(
        !fake
            .mutations()
            .iter()
            .any(|op| format!("{op:?}").contains("mods\\\\other"))
    );
}

#[test]
fn b22_a_menu_too_long_at_play_changes_nothing() {
    let mut fake = ready();
    fake.dirs.insert(join(GAME, "mods\\other"));
    let mut lines = String::new();
    for n in 0..200 {
        lines.push_str("other/option-");
        lines.push_str(&n.to_string());
        lines.push_str(" on\n");
    }
    fake.put(
        "mods\\loader-options.txt",
        format!("disgaea1-mod-options 1\n{lines}").as_bytes(),
    );
    let failure = run(&mut fake, &choice(true, true)).unwrap_err();
    assert_eq!((failure.fatal, failure.log), (Fatal::MenuTooLong, None));
    assert!(fake.mutations().is_empty(), "{:?}", fake.ops);
}

#[test]
fn b28_failures_once_the_log_exists_are_logged() {
    let mut fake = ready();
    fake.refuse_write.insert(tables("TALK.DAT"));
    let failure = run(&mut fake, &choice(true, true)).unwrap_err();
    assert!(matches!(failure.fatal, Fatal::Io(_)));
    assert!(!fake.ops.iter().any(|op| matches!(op, Op::Start { .. })));
    assert!(log_lines(&fake).last().unwrap().starts_with("failed: "));

    let mut fake = ready();
    fake.refuse_start = true;
    run(&mut fake, &choice(true, true)).unwrap_err();
    assert!(
        log_lines(&fake)
            .last()
            .unwrap()
            .starts_with("failed: Could not start")
    );
}

#[test]
fn b28_a_log_write_after_the_start_is_ignored() {
    let mut fake = ready();
    fake.refuse_after_start.insert(join(HOME, "launcher.log"));
    run(&mut fake, &choice(true, true)).unwrap();
}
