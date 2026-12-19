//! Remove (SPEC B40-B44): exactly the README's list, back to the nine stock files.

mod common;

use common::{DESKTOP, Fake, GAME, LOCAL, Op, PROGRAMS, payload};
use disgaea1_pc_installer::{
    DLL, LAUNCHER, Options, SETTINGS, SHORTCUT, check_remove, holds_install, install, remove, text,
};

const BOTH: Options = Options {
    desktop: true,
    start_menu: true,
};

#[test]
fn remove_returns_the_folder_to_the_stock_files() {
    let mut fake = Fake::pc();
    let stock = fake.tree(GAME);
    let hashes = fake.hashes(GAME);
    install(&mut fake, GAME, &payload(), BOTH, false).expect("installed");
    fake.file(&format!("{GAME}\\disgaea1-pc-input.log"), b"log");
    for setting in SETTINGS {
        fake.file(&format!("{GAME}\\{setting}"), b"setting");
    }
    fake.file(
        &format!("{LOCAL}\\Disgaea PC Mods\\choices.txt"),
        b"choices",
    );
    let removed = remove(&mut fake, GAME, &payload());
    assert!(removed.left.is_empty(), "{:?}", removed.left);
    assert_eq!(fake.tree(GAME), stock);
    assert_eq!(fake.hashes(GAME), hashes);
    assert!(!fake.has_folder(&format!("{LOCAL}\\Disgaea PC Mods")));
    assert_eq!(fake.shortcut(&format!("{DESKTOP}\\{SHORTCUT}")), None);
    assert_eq!(fake.shortcut(&format!("{PROGRAMS}\\{SHORTCUT}")), None);
    assert_eq!(removed.heading(), text::REMOVED);
    assert_eq!(removed.lines(), [text::AS_BEFORE.to_owned()]);
}

#[test]
fn remove_leaves_what_is_not_ours() {
    let mut fake = Fake::pc();
    install(&mut fake, GAME, &payload(), BOTH, false).expect("installed");
    fake.folder(&format!("{GAME}\\mods\\other-pack"));
    fake.file(&format!("{GAME}\\mods\\other-pack\\mod.json"), b"other");
    fake.file(&format!("{GAME}\\notes.txt"), b"player's notes");
    fake.put_shortcut(&format!("{PROGRAMS}\\{SHORTCUT}"), "D:\\Other\\program.exe");
    let removed = remove(&mut fake, GAME, &payload());
    assert_eq!(removed.left, []);
    assert!(
        fake.has_folder(&format!("{GAME}\\mods")),
        "mods is not empty"
    );
    assert!(
        fake.bytes(&format!("{GAME}\\mods\\other-pack\\mod.json"))
            .is_some()
    );
    assert!(fake.bytes(&format!("{GAME}\\notes.txt")).is_some());
    assert!(fake.shortcut(&format!("{PROGRAMS}\\{SHORTCUT}")).is_some());
    assert_eq!(fake.shortcut(&format!("{DESKTOP}\\{SHORTCUT}")), None);
}

#[test]
fn another_mods_dll_stays() {
    let mut fake = Fake::pc();
    fake.file(&format!("{GAME}\\{LAUNCHER}"), b"launcher");
    fake.file(&format!("{GAME}\\{DLL}"), b"another mod");
    let removed = remove(&mut fake, GAME, &payload());
    assert_eq!(removed.left, []);
    assert_eq!(
        fake.bytes(&format!("{GAME}\\{DLL}")),
        Some(&b"another mod"[..])
    );
    assert_eq!(fake.bytes(&format!("{GAME}\\{LAUNCHER}")), None);
}

#[test]
fn a_locked_file_is_named_and_the_rest_still_goes() {
    let mut fake = Fake::pc();
    install(&mut fake, GAME, &payload(), BOTH, false).expect("installed");
    fake.fail(Op::RemoveFile, DLL, 1);
    let removed = remove(&mut fake, GAME, &payload());
    assert_eq!(
        removed.left,
        [(format!("{GAME}\\{DLL}"), "Access is denied".to_owned())]
    );
    assert!(fake.bytes(&format!("{GAME}\\{DLL}")).is_some());
    // The launcher stays while anything else does, so Remove is offered again.
    assert!(fake.bytes(&format!("{GAME}\\{LAUNCHER}")).is_some());
    assert_eq!(
        fake.bytes(&format!("{GAME}\\mods\\geo-speed\\mod.json")),
        None
    );
    assert_eq!(removed.heading(), text::NOT_REMOVED);
    assert_eq!(
        removed.lines(),
        [
            "Windows said: Access is denied.".to_owned(),
            text::REMOVE_AGAIN.to_owned()
        ]
    );
}

#[test]
fn a_partial_remove_can_be_finished_by_running_remove_again() {
    let payload = payload();
    for (op, path) in [
        (Op::RemoveFolder, "mods\\geo-speed"),
        (Op::RemoveFile, "mods\\loader.json"),
        (Op::RemoveFolder, "AppData\\Local\\Disgaea PC Mods"),
        (Op::RemoveFile, "Desktop\\Disgaea PC Mods.lnk"),
    ] {
        let mut fake = Fake::pc();
        let stock = fake.tree(GAME);
        install(&mut fake, GAME, &payload, BOTH, false).expect("installed");
        fake.file(&format!("{GAME}\\mods\\loader.json"), b"settings");
        fake.fail(op, path, 1);
        let removed = remove(&mut fake, GAME, &payload);
        assert_eq!(removed.left.len(), 1, "{path}: {:?}", removed.left);
        assert!(holds_install(&mut fake, GAME, &payload), "{path}");
        assert_eq!(check_remove(&mut fake, GAME, &payload), Ok(()), "{path}");
        let again = remove(&mut fake, GAME, &payload);
        assert_eq!(again.left, [], "{path}");
        assert_eq!(fake.tree(GAME), stock, "{path}");
        assert_eq!(fake.shortcut(&format!("{DESKTOP}\\{SHORTCUT}")), None);
    }
}

#[test]
fn what_cannot_be_read_is_not_said_to_be_removed() {
    let payload = payload();
    for (op, path) in [
        (Op::Read, "XINPUT9_1_0.dll"),
        (Op::List, "Disgaea PC\\mods"),
        (Op::Known, "LocalAppData"),
        (Op::Known, "Desktop"),
        (Op::ShortcutRead, "Programs\\Disgaea PC Mods.lnk"),
    ] {
        let mut fake = Fake::pc();
        install(&mut fake, GAME, &payload, BOTH, false).expect("installed");
        fake.fail(op, path, 1);
        let removed = remove(&mut fake, GAME, &payload);
        assert_eq!(removed.left.len(), 1, "{path}: {:?}", removed.left);
        assert_eq!(removed.heading(), text::NOT_REMOVED, "{path}");
        assert!(
            fake.bytes(&format!("{GAME}\\{LAUNCHER}")).is_some(),
            "{path}: the launcher stays"
        );
    }
}

#[test]
fn files_an_interrupted_setup_left_go_too() {
    let payload = payload();
    let mut fake = Fake::pc();
    let stock = fake.tree(GAME);
    install(&mut fake, GAME, &payload, BOTH, false).expect("installed");
    fake.file(&format!("{GAME}\\{DLL}.setup-old"), b"old dll");
    fake.file(&format!("{GAME}\\{LAUNCHER}.setup-new"), b"half written");
    let removed = remove(&mut fake, GAME, &payload);
    assert_eq!(removed.left, []);
    assert_eq!(fake.tree(GAME), stock);
}
