//! Install, update and rollback (SPEC B20-B29).

mod common;

use common::{DESKTOP, Fake, GAME, LOCAL, Op, PROGRAMS, earlier_dll, payload, payload_bytes};
use disgaea1_pc_installer::{
    DLL, Failed, Installed, LAUNCHER, Options, SETTINGS, SHORTCUT, ShortcutResult, expected_paths,
    install, text,
};

const BOTH: Options = Options {
    desktop: true,
    start_menu: true,
};

fn installed_tree() -> Vec<String> {
    let mut tree: Vec<String> = [
        "alut.dll",
        "DATA.DAT",
        "dis1_st.exe",
        "disgaea-pc-mods-LICENSE.txt",
        "disgaea-pc-mods.exe",
        "game.cfg",
        "mods\\",
        "mods\\enemy-speed\\",
        "mods\\enemy-speed\\mod.json",
        "mods\\geo-speed\\",
        "mods\\geo-speed\\mod.json",
        "mods\\skip-cutscene\\",
        "mods\\skip-cutscene\\mod.json",
        "mods\\skip-skill\\",
        "mods\\skip-skill\\mod.json",
        "mods\\walk-speed\\",
        "mods\\walk-speed\\mod.json",
        "sdkencryptedappticket.dll",
        "steam_api.dll",
        "steam_appid.txt",
        "SUBDATA.DAT",
        "version.txt",
        "XINPUT9_1_0.dll",
    ]
    .map(str::to_owned)
    .to_vec();
    tree.sort_by_key(|path| path.trim_end_matches('\\').to_ascii_lowercase());
    tree
}

#[test]
fn installs_every_file_byte_for_byte_with_both_shortcuts() {
    let mut fake = Fake::pc();
    let stock = fake.hashes(GAME);
    let done = install(&mut fake, GAME, &payload(), BOTH, false).expect("installed");
    assert_eq!(
        done,
        Installed {
            updated: false,
            settings: false,
            first_start: false,
            desktop: ShortcutResult::Made,
            start_menu: ShortcutResult::Made,
        }
    );
    assert_eq!(fake.tree(GAME), installed_tree());
    for path in expected_paths() {
        assert_eq!(
            fake.bytes(&format!("{GAME}\\{path}")),
            Some(payload_bytes(&path).as_slice()),
            "{path}"
        );
    }
    let after = fake.hashes(GAME);
    for (path, digest) in &stock {
        assert_eq!(after.get(path), Some(digest), "stock {path} untouched");
    }
    for place in [DESKTOP, PROGRAMS] {
        let shortcut = fake
            .shortcut(&format!("{place}\\{SHORTCUT}"))
            .expect("shortcut");
        assert_eq!(shortcut.target, format!("{GAME}\\{LAUNCHER}"));
        assert_eq!(shortcut.folder, GAME);
        assert_eq!(shortcut.icon, format!("{GAME}\\dis1_st.exe"));
        assert_eq!(shortcut.description, text::SHORTCUT_DESCRIPTION);
    }
    let log = String::from_utf8(
        fake.bytes(&format!("{LOCAL}\\Disgaea PC Mods\\setup.log"))
            .expect("setup.log")
            .to_vec(),
    )
    .expect("utf-8");
    assert!(
        log.starts_with("2026-12-11T14:40:00Z install into "),
        "{log}"
    );
    assert!(log.ends_with("installed\r\n"), "{log}");
    for file in payload().in_order() {
        assert!(
            log.contains(&format!(" wrote {} {}\r\n", file.path, file.sha256)),
            "{log}"
        );
    }
    assert_eq!(
        done.lines(),
        [text::USE_SHORTCUT, text::MODS_OFF].map(str::to_owned)
    );
}

#[test]
fn every_write_is_staged_then_renamed_and_nothing_outside_is_touched() {
    let mut fake = Fake::pc();
    install(&mut fake, GAME, &payload(), BOTH, false).expect("installed");
    let home = format!("{LOCAL}\\Disgaea PC Mods\\");
    for line in &fake.log {
        let path = line.split_once(' ').map_or("", |(_, path)| path);
        assert!(
            path.starts_with(GAME)
                || path.starts_with(&home)
                || path == format!("{LOCAL}\\Disgaea PC Mods")
                || path == format!("{DESKTOP}\\{SHORTCUT}")
                || path == format!("{PROGRAMS}\\{SHORTCUT}"),
            "{line}"
        );
        if line.starts_with("write ") && path.starts_with(GAME) {
            assert!(path.ends_with(".setup-new"), "{line}");
        }
    }
    // Every staged file is read back before the first rename.
    let first_rename = fake
        .log
        .iter()
        .position(|line| line.starts_with("rename "))
        .expect("a rename");
    for path in expected_paths() {
        assert!(
            fake.log[..first_rename].contains(&format!("hash {GAME}\\{path}.setup-new")),
            "{path}"
        );
    }
    let launcher = fake
        .log
        .iter()
        .position(|line| line.ends_with(&format!("-> {GAME}\\{LAUNCHER}")))
        .expect("launcher placed");
    assert!(
        fake.log[..launcher]
            .iter()
            .any(|line| line.ends_with(&format!("-> {GAME}\\{DLL}"))),
        "the launcher is placed last"
    );
}

#[test]
fn unticked_boxes_make_no_shortcut_and_say_how_to_start() {
    let mut fake = Fake::pc();
    let options = Options {
        desktop: false,
        start_menu: false,
    };
    let done = install(&mut fake, GAME, &payload(), options, true).expect("installed");
    assert_eq!(fake.shortcut(&format!("{DESKTOP}\\{SHORTCUT}")), None);
    assert_eq!(
        done.lines(),
        [text::FIRST_START, text::USE_PROGRAM, text::MODS_OFF].map(str::to_owned)
    );
}

#[test]
fn update_from_013_adds_cutscene_skip_without_replacing_prior_selections() {
    let mut fake = Fake::pc();
    fake.folder(&format!("{GAME}\\mods"));
    for pack in ["geo-speed", "walk-speed", "skip-skill", "enemy-speed"] {
        fake.folder(&format!("{GAME}\\mods\\{pack}"));
        fake.file(&format!("{GAME}\\mods\\{pack}\\mod.json"), pack.as_bytes());
    }
    fake.file(&format!("{GAME}\\{DLL}"), &earlier_dll(3));
    fake.file(&format!("{GAME}\\{LAUNCHER}"), b"v0.13.0 launcher");
    let path = format!("{GAME}\\mods\\loader-options.txt");
    let saved = b"disgaea1-mod-options 1\nenemy-speed/enemy-speed off\ngeo-speed/geo-speed on\nskip-skill/skip-skill on\nwalk-speed/walk-speed off\n";
    fake.file(&path, saved);
    let ready =
        disgaea1_pc_installer::check(&mut fake, GAME, &payload(), false).expect("supported DLL");
    assert!(ready.installed);
    let done = install(&mut fake, GAME, &payload(), BOTH, false).expect("updated");
    assert!(done.updated && done.settings);
    assert_eq!(fake.bytes(&path), Some(saved.as_slice()));
    let fifth = "mods\\skip-cutscene\\mod.json";
    assert_eq!(
        fake.bytes(&format!("{GAME}\\{fifth}")),
        Some(payload_bytes(fifth).as_slice())
    );
}

#[test]
fn update_keeps_settings_and_other_packs() {
    let mut fake = Fake::pc();
    fake.folder(&format!("{GAME}\\mods"));
    for pack in ["geo-speed", "walk-speed", "other-pack"] {
        fake.folder(&format!("{GAME}\\mods\\{pack}"));
        fake.file(
            &format!("{GAME}\\mods\\{pack}\\mod.json"),
            b"v0.11.0 manifest",
        );
    }
    fake.file(&format!("{GAME}\\{DLL}"), &earlier_dll(1));
    fake.file(&format!("{GAME}\\{LAUNCHER}"), b"v0.11.0 launcher");
    fake.file(&format!("{GAME}\\disgaea1-pc-input.log"), b"log");
    for setting in SETTINGS {
        fake.file(&format!("{GAME}\\{setting}"), setting.as_bytes());
    }
    fake.put_shortcut(
        &format!("{DESKTOP}\\{SHORTCUT}"),
        &format!("{GAME}\\{LAUNCHER}"),
    );
    fake.put_shortcut(&format!("{PROGRAMS}\\{SHORTCUT}"), "D:\\Other\\program.exe");
    let done = install(&mut fake, GAME, &payload(), BOTH, false).expect("updated");
    assert!(done.updated);
    assert_eq!(done.desktop, ShortcutResult::Made);
    assert_eq!(done.start_menu, ShortcutResult::Kept);
    assert_eq!(
        fake.shortcut(&format!("{PROGRAMS}\\{SHORTCUT}"))
            .map(|s| s.target.as_str()),
        Some("D:\\Other\\program.exe")
    );
    for setting in SETTINGS {
        assert_eq!(
            fake.bytes(&format!("{GAME}\\{setting}")),
            Some(setting.as_bytes()),
            "{setting}"
        );
    }
    assert_eq!(
        fake.bytes(&format!("{GAME}\\mods\\other-pack\\mod.json")),
        Some(&b"v0.11.0 manifest"[..])
    );
    for path in expected_paths() {
        assert_eq!(
            fake.bytes(&format!("{GAME}\\{path}")),
            Some(payload_bytes(&path).as_slice())
        );
    }
    assert!(
        !fake.tree(GAME).iter().any(|path| path.contains(".setup-")),
        "{:?}",
        fake.tree(GAME)
    );
    assert_eq!(
        done.lines(),
        [
            text::USE_SHORTCUT,
            text::SETTINGS_KEPT,
            text::START_MENU_KEPT
        ]
        .map(str::to_owned)
    );
}

/// An install over an earlier one whose last rename fails, with the folder as it was.
fn earlier_install() -> Fake {
    let mut fake = Fake::pc();
    fake.folder(&format!("{GAME}\\mods"));
    fake.folder(&format!("{GAME}\\mods\\geo-speed"));
    fake.file(
        &format!("{GAME}\\mods\\geo-speed\\mod.json"),
        b"old manifest",
    );
    fake.file(&format!("{GAME}\\mods\\geo-speed.txt"), b"setting");
    fake.file(&format!("{GAME}\\{DLL}"), &earlier_dll(0));
    fake.file(&format!("{GAME}\\{LAUNCHER}"), b"old launcher");
    fake
}

#[test]
fn a_failure_while_placing_puts_every_file_back() {
    let mut fake = earlier_install();
    let before = fake.tree(GAME);
    let hashes = fake.hashes(GAME);
    // The launcher's second rename (temporary name to its own) fails.
    fake.fail(Op::Rename, &format!("{GAME}\\{LAUNCHER}"), 2);
    let failed = install(&mut fake, GAME, &payload(), BOTH, false).expect_err("failed");
    assert_eq!(
        failed,
        Failed {
            updated: true,
            reason: "Windows said: Access is denied.".into(),
            restored: true,
        }
    );
    assert_eq!(failed.heading(), text::NOT_UPDATED);
    assert_eq!(fake.tree(GAME), before);
    assert_eq!(fake.hashes(GAME), hashes);
    assert_eq!(fake.shortcut(&format!("{DESKTOP}\\{SHORTCUT}")), None);
    assert_eq!(
        failed.lines(),
        ["Windows said: Access is denied.", text::UNDONE].map(str::to_owned)
    );
    let log = String::from_utf8(
        fake.bytes(&format!("{LOCAL}\\Disgaea PC Mods\\setup.log"))
            .expect("setup.log")
            .to_vec(),
    )
    .expect("utf-8");
    assert!(
        log.ends_with(" failed, every file put back: Windows said: Access is denied.\r\n"),
        "{log}"
    );
}

#[test]
fn a_failure_while_staging_removes_what_it_added() {
    let mut fake = Fake::pc();
    let before = fake.tree(GAME);
    fake.fail(Op::Write, "XINPUT9_1_0.dll.setup-new", 1);
    let failed = install(&mut fake, GAME, &payload(), BOTH, false).expect_err("failed");
    assert!(failed.restored);
    assert_eq!(fake.tree(GAME), before);
}

#[test]
fn a_failed_undo_says_so() {
    let mut fake = earlier_install();
    fake.fail(Op::Rename, &format!("{GAME}\\{LAUNCHER}"), 2);
    // Putting the old DLL back fails too.
    fake.fail(Op::Rename, &format!("{GAME}\\{DLL}"), 3);
    let failed = install(&mut fake, GAME, &payload(), BOTH, false).expect_err("failed");
    assert!(!failed.restored);
    assert_eq!(failed.lines()[1], text::NOT_UNDONE);
}

#[test]
fn a_shortcut_that_cannot_be_written_does_not_undo_the_install() {
    let mut fake = Fake::pc();
    fake.fail(Op::Shortcut, DESKTOP, 1);
    let done = install(&mut fake, GAME, &payload(), BOTH, false).expect("installed");
    assert_eq!(
        done.desktop,
        ShortcutResult::Failed("Access is denied".into())
    );
    assert_eq!(done.start_menu, ShortcutResult::Made);
    assert_eq!(
        done.lines().last().map(String::as_str),
        Some("Setup could not create the desktop shortcut. Windows said: Access is denied.")
    );
    assert_eq!(fake.tree(GAME), installed_tree());
}

#[test]
fn utc_stamps() {
    assert_eq!(disgaea1_pc_installer::utc_stamp(0), "1970-01-01T00:00:00Z");
    assert_eq!(
        disgaea1_pc_installer::utc_stamp(951_782_400),
        "2000-02-29T00:00:00Z"
    );
    assert_eq!(
        disgaea1_pc_installer::utc_stamp(1_797_000_000),
        "2026-12-11T14:40:00Z"
    );
}

#[test]
fn a_staged_file_that_reads_back_wrong_is_never_put_in_place() {
    let mut fake = Fake::pc();
    let before = fake.tree(GAME);
    fake.fail(Op::Corrupt, "XINPUT9_1_0.dll.setup-new", 1);
    let failed = install(&mut fake, GAME, &payload(), BOTH, false).expect_err("failed");
    assert_eq!(
        failed,
        Failed {
            updated: false,
            reason: text::MISMATCH.into(),
            restored: true,
        }
    );
    assert_eq!(failed.heading(), text::NOT_DONE);
    assert_eq!(fake.tree(GAME), before);
    assert!(
        !fake.log.iter().any(|line| line.starts_with("rename ")),
        "{:?}",
        fake.log
    );
}

#[test]
fn a_placed_file_that_reads_back_wrong_puts_every_file_back() {
    let mut fake = earlier_install();
    let hashes = fake.hashes(GAME);
    // Calls on the DLL's path: the staged write, the rename to `.setup-old`, then the rename
    // into place, which stores other bytes.
    fake.fail(Op::Corrupt, &format!("{GAME}\\{DLL}"), 3);
    let failed = install(&mut fake, GAME, &payload(), BOTH, false).expect_err("failed");
    assert_eq!(
        failed,
        Failed {
            updated: true,
            reason: text::MISMATCH.into(),
            restored: true,
        }
    );
    assert_eq!(fake.hashes(GAME), hashes);
}

#[test]
fn a_backup_that_is_gone_is_no_undo() {
    let mut fake = earlier_install();
    fake.fail(Op::Rename, &format!("{GAME}\\{LAUNCHER}"), 2);
    // The old DLL's backup disappears once the DLL is in place, before the launcher fails.
    fake.vanish_after(
        Op::Rename,
        "disgaea-pc-mods.exe.setup-old",
        &format!("{GAME}\\{DLL}.setup-old"),
    );
    let failed = install(&mut fake, GAME, &payload(), BOTH, false).expect_err("failed");
    assert!(!failed.restored);
    assert_eq!(failed.lines()[1], text::NOT_UNDONE);
}

#[test]
fn a_backup_that_cannot_be_deleted_is_logged_and_goes_next_time() {
    let mut fake = earlier_install();
    fake.fail(Op::RemoveFile, "XINPUT9_1_0.dll.setup-old", 1);
    install(&mut fake, GAME, &payload(), BOTH, false).expect("installed");
    let old = format!("{GAME}\\{DLL}.setup-old");
    assert!(fake.bytes(&old).is_some());
    let log = String::from_utf8(
        fake.bytes(&format!("{LOCAL}\\Disgaea PC Mods\\setup.log"))
            .expect("setup.log")
            .to_vec(),
    )
    .expect("utf-8");
    assert!(
        log.contains(" left XINPUT9_1_0.dll.setup-old: Access is denied\r\n"),
        "{log}"
    );
    install(&mut fake, GAME, &payload(), BOTH, false).expect("installed again");
    assert_eq!(fake.bytes(&old), None);
}

#[test]
fn files_an_interrupted_setup_left_are_replaced_and_go() {
    let mut fake = Fake::pc();
    fake.file(
        &format!("{GAME}\\{DLL}.setup-old"),
        b"left by a stopped Setup",
    );
    fake.file(&format!("{GAME}\\{LAUNCHER}.setup-new"), b"half written");
    install(&mut fake, GAME, &payload(), BOTH, false).expect("installed");
    assert_eq!(fake.tree(GAME), installed_tree());
}

#[test]
fn a_log_that_cannot_be_read_is_not_written_over() {
    let mut fake = Fake::pc();
    install(&mut fake, GAME, &payload(), BOTH, false).expect("installed");
    let path = format!("{LOCAL}\\Disgaea PC Mods\\setup.log");
    let mut log = fake.bytes(&path).expect("setup.log").to_vec();
    log.extend_from_slice(b"an earlier run's lines\r\n");
    fake.file(&path, &log);
    fake.fail(Op::Read, "setup.log", 1);
    install(&mut fake, GAME, &payload(), BOTH, false).expect("installed again");
    assert_eq!(fake.bytes(&path), Some(log.as_slice()));
}

#[test]
fn saved_settings_without_the_programs_are_said_to_be_kept() {
    let mut fake = Fake::pc();
    fake.folder(&format!("{GAME}\\mods"));
    fake.file(
        &format!("{GAME}\\mods\\loader-options.txt"),
        b"geo-speed=true",
    );
    let done = install(&mut fake, GAME, &payload(), BOTH, false).expect("installed");
    assert!(!done.updated);
    assert!(done.settings);
    assert_eq!(
        done.lines(),
        [text::USE_SHORTCUT, text::SETTINGS_KEPT].map(str::to_owned)
    );
}

#[test]
fn a_file_with_a_pack_folders_name_is_named_without_its_path() {
    let mut fake = Fake::pc();
    let before = fake.tree(GAME);
    fake.folder(&format!("{GAME}\\mods"));
    fake.file(&format!("{GAME}\\mods\\geo-speed"), b"a file");
    let failed = install(&mut fake, GAME, &payload(), BOTH, false).expect_err("failed");
    assert_eq!(failed.reason, text::not_a_folder("geo-speed"));
    assert!(!failed.reason.contains('\\'), "{}", failed.reason);
    assert!(failed.restored);
    let mut expected = before;
    expected.extend(["mods\\".to_owned(), "mods\\geo-speed".to_owned()]);
    expected.sort_by_key(|path| path.trim_end_matches('\\').to_ascii_lowercase());
    assert_eq!(fake.tree(GAME), expected);
}
