//! Finding the Steam copy (SPEC B01-B06) on Steam files shaped like the PC's.

mod common;

use common::{APP_MANIFEST, Fake, GAME, LIBRARY, LIBRARY_FOLDERS, STEAM};
use disgaea1_pc_installer::{Value, find_game, parse_keyvalues};

#[test]
fn finds_the_game_in_a_second_library() {
    assert_eq!(find_game(&mut Fake::pc()).as_deref(), Some(GAME));
}

#[test]
fn reads_the_pc_shaped_files() {
    let folders = parse_keyvalues(LIBRARY_FOLDERS.as_bytes()).expect("libraryfolders.vdf");
    let library = folders
        .get("libraryfolders")
        .and_then(|f| f.get("1"))
        .and_then(|f| f.get("path"))
        .and_then(Value::text);
    assert_eq!(library, Some(LIBRARY));
    let manifest = parse_keyvalues(APP_MANIFEST.as_bytes()).expect("appmanifest");
    let state = manifest.get("appstate").expect("AppState, case ignored");
    assert_eq!(
        state.get("installdir").and_then(Value::text),
        Some("Disgaea PC")
    );
    assert_eq!(state.get("appid").and_then(Value::text), Some("405900"));
}

#[test]
fn falls_back_to_the_machine_value() {
    let mut fake = Fake::pc();
    fake.registry
        .retain(|(key, _), _| !key.starts_with("current-user"));
    assert_eq!(find_game(&mut fake).as_deref(), Some(GAME));
}

#[test]
fn steams_own_folder_is_a_library() {
    let mut fake = Fake::pc();
    let manifest = fake
        .bytes(&format!("{LIBRARY}\\steamapps\\appmanifest_405900.acf"))
        .expect("manifest")
        .to_vec();
    fake.delete(&format!("{LIBRARY}\\steamapps\\appmanifest_405900.acf"));
    fake.delete(&format!("{STEAM}\\steamapps\\libraryfolders.vdf"));
    fake.file(
        &format!("{STEAM}\\steamapps\\appmanifest_405900.acf"),
        &manifest,
    );
    let game = format!("{STEAM}\\steamapps\\common\\Disgaea PC");
    fake.folder(&format!("{STEAM}\\steamapps\\common"));
    fake.folder(&game);
    fake.stock(&game);
    assert_eq!(find_game(&mut fake), Some(game));
}

#[test]
fn not_found_without_steam_the_manifest_or_the_game() {
    let mut fake = Fake::pc();
    fake.registry.clear();
    assert_eq!(find_game(&mut fake), None);

    let mut fake = Fake::pc();
    fake.delete(&format!("{LIBRARY}\\steamapps\\appmanifest_405900.acf"));
    assert_eq!(find_game(&mut fake), None);

    let mut fake = Fake::pc();
    fake.delete(&format!("{GAME}\\dis1_st.exe"));
    assert_eq!(find_game(&mut fake), None);
}

#[test]
fn refuses_a_manifest_for_another_app_or_a_path_as_installdir() {
    for manifest in [
        APP_MANIFEST.replace("\"405900\"", "\"405901\""),
        APP_MANIFEST.replace(
            "\"installdir\"\t\t\"Disgaea PC\"",
            "\"installdir\"\t\t\"..\"",
        ),
        APP_MANIFEST.replace(
            "\"installdir\"\t\t\"Disgaea PC\"",
            "\"installdir\"\t\t\"C:\\\\Windows\"",
        ),
        "not keyvalues".to_owned(),
    ] {
        let mut fake = Fake::pc();
        fake.file(
            &format!("{LIBRARY}\\steamapps\\appmanifest_405900.acf"),
            manifest.as_bytes(),
        );
        assert_eq!(find_game(&mut fake), None, "{manifest}");
    }
}

#[test]
fn keyvalues_rules() {
    assert_eq!(
        parse_keyvalues(b"\"a\" { \"b\" \"c \\\"d\\\" \\\\\" }"),
        Some(Value::Object(vec![(
            "a".into(),
            Value::Object(vec![("b".into(), Value::Text("c \"d\" \\".into()))])
        )]))
    );
    for broken in [
        &b""[..],
        b"\"a\"",
        b"\"a\" {",
        b"\"a\" \"b\" }",
        b"\"a\" \"\\n\"",
        b"\"a\" \"tab\there\"",
        b"a b",
    ] {
        assert_eq!(
            parse_keyvalues(broken),
            None,
            "{}",
            String::from_utf8_lossy(broken)
        );
    }
    let deep = format!("{}{}", "\"a\" {".repeat(40), "}".repeat(40));
    assert_eq!(parse_keyvalues(deep.as_bytes()), None);
    assert!(parse_keyvalues(&vec![b' '; (1 << 20) + 1]).is_none());
}
