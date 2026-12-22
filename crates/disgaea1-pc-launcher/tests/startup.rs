//! B01-B06: the game check and the saved state.
mod common;

use common::{Fake, GAME, GEO_MANIFEST, HOME, WALK_MANIFEST};
use disgaea1_pc_launcher::{Fatal, join, startup};

#[test]
fn battle_options_follow_walk_and_retain_independent_values() {
    use disgaea1_pc_launcher::{Control, Event, Outcome, Window, play};
    let mut fake = Fake::game().with_packs();
    for (pack, label, flag) in [
        ("skip-skill", "Skip this skill", "3605"),
        ("enemy-speed", "Enemy turn speed", "3606"),
    ] {
        let manifest = std::str::from_utf8(WALK_MANIFEST)
            .unwrap()
            .replace("walk-speed", pack)
            .replace("Walk speed", label)
            .replace("3599", flag);
        fake.put(&format!("mods\\{pack}\\mod.json"), manifest.as_bytes());
    }
    fake.put(
        "mods\\loader-options.txt",
        b"disgaea1-mod-options 1\nskip-skill/skip-skill on\nenemy-speed/enemy-speed off\n",
    );
    let setup = starting(&mut fake).unwrap();
    assert_eq!(setup.unsupported, Vec::<String>::new());
    let mut window = Window::new(&setup);
    window.event(Event::Press(Control::Advanced));
    assert_eq!(
        window.labels(),
        [
            "Geo speed",
            "Walk speed",
            "Skip this skill",
            "Enemy turn speed"
        ]
    );
    assert_eq!(window.pending(), [false, false, true, false]);
    for skip in [true, false] {
        let mut host = Fake::game().with_packs();
        for pack in ["skip-skill", "enemy-speed"] {
            let path = format!("mods\\{pack}\\mod.json");
            host.put(&path, &fake.files[&join(GAME, &path)]);
        }
        host.answers = vec![(1_000, common::ready_log())];
        let setup = host.setup();
        let mut window = Window::new(&setup);
        window.event(Event::Press(Control::Advanced));
        if skip {
            window.event(Event::Toggle(Control::Option(2)));
        }
        window.event(Event::Toggle(Control::Option(3)));
        window.event(Event::Press(Control::Back));
        let Some(Outcome::Play(choice)) = window.event(Event::Press(Control::Play)) else {
            panic!("Advanced must reach Play");
        };
        play(&mut host, &setup, &choice).unwrap();
        assert_eq!(
            Window::new(&host.setup()).pending(),
            [false, false, skip, true]
        );
    }
}

#[test]
fn cutscene_skip_is_fifth_off_by_default_and_independent_on_upgrade() {
    use disgaea1_pc_launcher::{Control, Event, Outcome, Window, play};
    let mut fake = Fake::game().with_packs();
    for (pack, label, flag) in [
        ("skip-skill", "Skip this skill", "3605"),
        ("enemy-speed", "Enemy turn speed", "3606"),
        ("skip-cutscene", "Skip cutscenes", "3607"),
    ] {
        let manifest = std::str::from_utf8(WALK_MANIFEST)
            .unwrap()
            .replace("walk-speed", pack)
            .replace("Walk speed", label)
            .replace("3599", flag);
        fake.put(&format!("mods\\{pack}\\mod.json"), manifest.as_bytes());
    }
    let fresh = starting(&mut fake).unwrap();
    assert_eq!(fresh.unsupported, Vec::<String>::new());
    assert_eq!(Window::new(&fresh).pending(), [false; 5]);
    fake.put("mods\\other\\mod.json", b"untouched");
    fake.put("mods\\loader.json", br#"{"mod_menu":true,"extra":7}"#);
    fake.put("mods\\loader-options.txt", b"disgaea1-mod-options 1\ngeo-speed/geo-speed on\nwalk-speed/walk-speed off\nskip-skill/skip-skill off\nenemy-speed/enemy-speed on\nother/x on\n");
    let setup = starting(&mut fake).unwrap();
    let mut window = Window::new(&setup);
    window.event(Event::Press(Control::Advanced));
    assert_eq!(
        window.labels(),
        [
            "Geo speed",
            "Walk speed",
            "Skip this skill",
            "Enemy turn speed",
            "Skip cutscenes"
        ]
    );
    assert_eq!(window.pending(), [true, false, false, true, false]);
    window.event(Event::Toggle(Control::Option(4)));
    window.event(Event::Press(Control::Back));
    let Some(Outcome::Play(choice)) = window.event(Event::Press(Control::Play)) else {
        panic!("Advanced must reach Play");
    };
    fake.answers = vec![(1_000, common::ready_log())];
    play(&mut fake, &setup, &choice).unwrap();
    assert_eq!(
        fake.files[&join(HOME, "tables\\MENU.TXT")],
        b"disgaea1-mod-menu 2\nopen 3600\ndone 3601\n\
        option 3598 geo-speed/geo-speed on Geo speed\n\
        option 3599 walk-speed/walk-speed off Walk speed\n\
        option 3605 skip-skill/skip-skill off Skip this skill\n\
        option 3606 enemy-speed/enemy-speed on Enemy turn speed\n\
        option 3607 skip-cutscene/skip-cutscene on Skip cutscenes\nkeep other/x on\n"
    );
    assert_eq!(
        fake.files[&join(GAME, "mods\\loader.json")],
        br#"{"mod_menu":true,"extra":7}"#
    );
    let reopened = fake.setup();
    assert!(reopened.saved["other/x"]);
    assert_eq!(
        Window::new(&reopened).pending(),
        [true, false, false, true, true]
    );
}

#[test]
fn an_optional_folder_requires_its_manifest() {
    for pack in ["skip-skill", "enemy-speed", "skip-cutscene"] {
        let mut fake = Fake::game().with_packs();
        fake.put(&format!("mods\\{pack}\\readme.txt"), b"");
        assert_eq!(starting(&mut fake).unwrap_err(), Fatal::NoPack(pack));
    }
}

#[test]
fn advanced_shows_both_shipped_packs_in_release_order() {
    use disgaea1_pc_launcher::{Control, Event, Window};

    let mut fake = Fake::game().with_packs();
    fake.put("mods\\other-pack\\mod.json", b"{}");
    fake.put(
        "mods\\loader-options.txt",
        b"disgaea1-mod-options 1\ngeo-speed/geo-speed on\nother-pack/other on\n",
    );
    let setup = starting(&mut fake).unwrap();
    let mut window = Window::new(&setup);
    window.event(Event::Press(Control::Advanced));
    assert_eq!(window.labels(), ["Geo speed", "Walk speed"]);
    assert_eq!(window.pending(), [true, false]);
    assert_eq!(setup.unsupported, ["other-pack"]);
}

#[test]
fn startup_names_the_missing_walk_pack_and_refuses_shared_flags() {
    let mut fake = Fake::game().with_packs();
    fake.files.remove(&join(GAME, "mods\\walk-speed\\mod.json"));
    let error = starting(&mut fake).unwrap_err();
    assert_eq!(error, Fatal::NoPack("walk-speed"));
    assert!(
        error
            .to_string()
            .starts_with("mods\\walk-speed\\mod.json is missing")
    );

    let duplicate = std::str::from_utf8(WALK_MANIFEST)
        .unwrap()
        .replace("3599", "3598");
    fake.put("mods\\walk-speed\\mod.json", duplicate.as_bytes());
    assert_eq!(starting(&mut fake).unwrap_err(), Fatal::PackOptions);
}

#[test]
fn startup_identifies_an_invalid_walk_pack_and_enforces_the_total_option_limit() {
    let mut fake = Fake::game().with_packs();
    let walk = std::str::from_utf8(WALK_MANIFEST).unwrap();
    let wrong_id = walk.replace(r#""id": "walk-speed""#, r#""id": "geo-speed""#);
    fake.put("mods\\walk-speed\\mod.json", wrong_id.as_bytes());
    let error = starting(&mut fake).unwrap_err();
    assert!(matches!(error, Fatal::Manifest("walk-speed", _)));
    assert!(
        error
            .to_string()
            .starts_with("mods\\walk-speed\\mod.json: ")
    );

    let geo = GEO_MANIFEST.replace(
        r#""flag": 3598}"#,
        r#""flag": 3598}, {"id":"extra","label":"Extra","flag":3597}"#,
    );
    let walk = walk.replace(
        r#""flag":3599}"#,
        r#""flag":3599},{"id":"extra","label":"Extra","flag":3596},{"id":"fifth","label":"Fifth","flag":3595},{"id":"sixth","label":"Sixth","flag":3594}"#,
    );
    fake.put("mods\\geo-speed\\mod.json", geo.as_bytes());
    fake.put("mods\\walk-speed\\mod.json", walk.as_bytes());
    assert_eq!(starting(&mut fake).unwrap_err(), Fatal::PackOptions);
}

fn starting(fake: &mut Fake) -> Result<disgaea1_pc_launcher::Setup, Fatal> {
    let result = startup(fake, GAME, HOME);
    assert!(
        fake.mutations().is_empty(),
        "startup changed something: {:?}",
        fake.ops
    );
    result
}

#[test]
fn b01_no_game_executable() {
    let mut fake = Fake::game();
    fake.files.remove(&join(GAME, "dis1_st.exe"));
    let error = starting(&mut fake).unwrap_err();
    assert_eq!(error, Fatal::NoGame(GAME.to_owned()));
    assert_eq!(
        error.to_string(),
        "No dis1_st.exe in C:\\Games\\Disgaea PC. Put disgaea-pc-mods.exe in the Disgaea PC game folder, beside dis1_st.exe."
    );
}

#[test]
fn b02_another_game_executable() {
    let mut fake = Fake::game();
    fake.hashes.remove(&join(GAME, "dis1_st.exe"));
    let error = starting(&mut fake).unwrap_err();
    let own = common::hex(b"synthetic executable");
    assert_eq!(error, Fatal::OtherGame(own.clone()));
    assert!(
        error.to_string().contains(&own)
            && error
                .to_string()
                .contains("Verify the game's files in Steam")
    );
}

#[test]
fn b03_loader_json_absent_kept_whole_or_refused() {
    let mut fake = Fake::game().with_packs();
    let setup = starting(&mut fake).unwrap();
    assert!(setup.mod_menu && setup.loader.is_none());
    fake.put(
        "mods\\loader.json",
        br#"{"mod_menu": false, "other": [1, 2]}"#,
    );
    let setup = starting(&mut fake).unwrap();
    assert!(!setup.mod_menu);
    assert_eq!(
        setup.loader,
        Some(json::parse(br#"{"other":[1,2],"mod_menu":false}"#).unwrap())
    );
    fake.put("mods\\loader.json", br#"{"other": 1}"#);
    assert!(starting(&mut fake).unwrap().mod_menu);
    for bad in [&b"{"[..], b"[true]", br#"{"mod_menu": "yes"}"#] {
        fake.put("mods\\loader.json", bad);
        match starting(&mut fake) {
            Err(error @ Fatal::LoaderJson(_)) => {
                assert!(error.to_string().starts_with("mods\\loader.json: "));
            }
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn b04_options_file_read_or_refused() {
    let mut fake = Fake::game().with_packs();
    fake.put(
        "mods\\loader-options.txt",
        b"disgaea1-mod-options 1\r\ngeo-speed/geo-speed on\nother/x off\n",
    );
    let setup = starting(&mut fake).unwrap();
    assert_eq!(setup.saved.get("geo-speed/geo-speed"), Some(&true));
    assert_eq!(setup.saved.get("other/x"), Some(&false));
    for bad in [
        &b"disgaea1-mod-options 2\n"[..],
        b"disgaea1-mod-options 1\ngeo-speed/geo-speed maybe\n",
        b"disgaea1-mod-options 1\ngeo-speed on\n",
        b"disgaea1-mod-options 1\na/b on\na/b off\n",
        b"disgaea1-mod-options 1\n-a/b on\n",
    ] {
        fake.put("mods\\loader-options.txt", bad);
        match starting(&mut fake) {
            Err(error @ Fatal::Options(_)) => {
                assert!(error.to_string().starts_with("mods\\loader-options.txt: "));
            }
            other => panic!("{:?}: {other:?}", String::from_utf8_lossy(bad)),
        }
    }
}

/// The release playtest's R7 (2026-12-04, Windows 11): the zip's files with
/// `mods\geo-speed\mod.json` left out. The window greyed Advanced out with no word of why.
const NO_PACK: &str = "mods\\geo-speed\\mod.json is missing from the game folder, and the mods cannot load without it. Copy the mods folder from the release into the game folder, beside dis1_st.exe, then start disgaea-pc-mods again.";

#[test]
fn b05_a_missing_pack_is_an_error_before_the_window() {
    // No mods folder at all, and a mods folder with a saved state (Mod Menu box on and off)
    // but no pack: the same error either way.
    for case in [
        "no mods folder",
        "saved state, box off",
        "saved state, box on",
    ] {
        let mut fake = Fake::game();
        if case != "no mods folder" {
            let on = case.ends_with("on");
            fake.put(
                "mods\\loader.json",
                format!("{{\"mod_menu\": {on}}}").as_bytes(),
            );
            fake.put(
                "mods\\loader-options.txt",
                b"disgaea1-mod-options 1\ngeo-speed/geo-speed on\n",
            );
        }
        let error = starting(&mut fake).unwrap_err();
        assert_eq!(error, Fatal::NoPack("geo-speed"), "{case}");
        assert_eq!(error.to_string(), NO_PACK, "{case}");
    }
    // The pack comes after the saved state in startup's order: a bad loader.json or options
    // file without a pack reports that file first.
    let mut fake = Fake::game();
    fake.put("mods\\loader.json", b"[true]");
    assert!(matches!(starting(&mut fake), Err(Fatal::LoaderJson(_))));
    let mut fake = Fake::game();
    fake.put("mods\\loader-options.txt", b"disgaea1-mod-options 2\n");
    assert!(matches!(starting(&mut fake), Err(Fatal::Options(_))));
}

#[test]
fn b05_manifest_options_with_saved_states() {
    let mut fake = Fake::game().with_packs();
    let setup = starting(&mut fake).unwrap();
    assert_eq!(setup.options.len(), 2);
    let geo = &setup.options[0];
    assert_eq!(
        (
            geo.key(),
            geo.label.as_str(),
            geo.flag,
            geo.mode.clone(),
            geo.on
        ),
        (
            "geo-speed/geo-speed".to_owned(),
            "Geo speed",
            3598,
            None,
            false
        )
    );
    fake.put(
        "mods\\loader-options.txt",
        b"disgaea1-mod-options 1\ngeo-speed/geo-speed on\n",
    );
    assert!(starting(&mut fake).unwrap().options[0].on);
}

/// What every unusable manifest's message ends with (B05).
const REMEDY: &str = ". The mods cannot load without this file: copy the mods folder from the release into the game folder again, beside dis1_st.exe.";

#[test]
fn b05_an_unusable_pack_says_what_it_is_and_what_to_do() {
    let cases = [
        ("{\"format\": 1,".to_owned(), "not valid JSON"),
        (
            GEO_MANIFEST.replace(
                "\"id\": \"geo-speed\",\n  \"name\"",
                "\"id\": \"other\",\n  \"name\"",
            ),
            "mods\\geo-speed\\mod.json: id must be geo-speed. The mods cannot load without this file: copy the mods folder from the release into the game folder again, beside dis1_st.exe.",
        ),
        (
            GEO_MANIFEST.replace(
                "{\"id\": \"geo-speed\", \"label\": \"Geo speed\", \"flag\": 3598}",
                "",
            ),
            "mods\\geo-speed\\mod.json: it lists no option. The mods cannot load without this file: copy the mods folder from the release into the game folder again, beside dis1_st.exe.",
        ),
    ];
    let mut fake = Fake::game();
    fake.put("mods\\geo-speed\\mod.json", GEO_MANIFEST.as_bytes());
    fake.refuse_read
        .insert(join(GAME, "mods\\geo-speed\\mod.json"));
    let error = starting(&mut fake).unwrap_err();
    assert!(matches!(error, Fatal::Manifest(_, _)), "{error:?}");
    let shown = error.to_string();
    assert!(
        shown.starts_with("mods\\geo-speed\\mod.json: could not be read: ")
            && shown.ends_with(REMEDY),
        "{shown}"
    );
    for (manifest, expected) in cases {
        let mut fake = Fake::game();
        fake.put("mods\\geo-speed\\mod.json", manifest.as_bytes());
        let shown = starting(&mut fake).unwrap_err().to_string();
        if expected == "not valid JSON" {
            assert!(
                shown.starts_with("mods\\geo-speed\\mod.json: not valid JSON: ")
                    && shown.ends_with(REMEDY),
                "{shown}"
            );
        } else {
            assert_eq!(shown, expected);
        }
    }
}

#[test]
fn b05_manifest_rules() {
    let bad = [
        GEO_MANIFEST.replace("\"format\": 1", "\"format\": 2"),
        GEO_MANIFEST.replace(
            "\"id\": \"geo-speed\",\n  \"name\"",
            "\"id\": \"other\",\n  \"name\"",
        ),
        GEO_MANIFEST.replace("61328136", "71328136"),
        GEO_MANIFEST.replace("\"keep\"", "\"off\""),
        GEO_MANIFEST.replace("\"achievements\": \"keep\",", "\"title\": \"X\","),
        GEO_MANIFEST.replace("3598", "3600"),
        GEO_MANIFEST.replace("3598", "99"),
        GEO_MANIFEST.replace("\"Geo speed\", \"flag\"", "\"Geo_speed\", \"flag\""),
        GEO_MANIFEST.replace(
            "\"flag\": 3598}",
            "\"flag\": 3598}, {\"id\": \"geo-speed\", \"label\": \"Again\", \"flag\": 3599}",
        ),
        GEO_MANIFEST.replace(
            "\"flag\": 3598}",
            "\"flag\": 3598}, {\"id\": \"b\", \"label\": \"Again\", \"flag\": 3598}",
        ),
        GEO_MANIFEST.replace(
            "\"flag\": 3598}",
            "\"flag\": 3598, \"mode\": {\"label\": \"Mode\"}}",
        ),
        "[]".to_owned(),
        // A manifest with no option: nothing for the window or the Mods menu to show.
        GEO_MANIFEST.replace(
            "{\"id\": \"geo-speed\", \"label\": \"Geo speed\", \"flag\": 3598}",
            "",
        ),
        GEO_MANIFEST.replace(
            ",\n  \"options\": [\n    {\"id\": \"geo-speed\", \"label\": \"Geo speed\", \"flag\": 3598}\n  ]",
            "",
        ),
    ];
    for manifest in bad {
        let mut fake = Fake::game();
        fake.put("mods\\geo-speed\\mod.json", manifest.as_bytes());
        match starting(&mut fake) {
            Err(error @ Fatal::Manifest(_, _)) => {
                let shown = error.to_string();
                assert!(shown.starts_with("mods\\geo-speed\\mod.json: "), "{shown}");
                assert!(shown.ends_with(REMEDY), "{shown}");
            }
            other => panic!("{manifest}: {other:?}"),
        }
    }
    let mut fake = Fake::game().with_packs();
    let moded = GEO_MANIFEST.replace(
        "\"flag\": 3598}",
        "\"flag\": 3598, \"mode\": {\"label\": \"Speedy\", \"script\": 12}}",
    );
    fake.put("mods\\geo-speed\\mod.json", moded.as_bytes());
    assert_eq!(
        starting(&mut fake).unwrap().options[0].mode,
        Some(("Speedy".to_owned(), 12))
    );
}

#[test]
fn b06_installed_and_unsupported_folders() {
    let mut fake = Fake::game().with_packs();
    let setup = starting(&mut fake).unwrap();
    assert!(setup.installed == ["geo-speed", "walk-speed"] && setup.unsupported.is_empty());
    let mut fake = Fake::game().with_packs();
    fake.put("mods\\zeta\\mod.json", b"{}");
    fake.put("mods\\alpha\\readme.txt", b"x");
    fake.put("mods\\loose-file.txt", b"x");
    let setup = starting(&mut fake).unwrap();
    assert_eq!(
        setup.installed,
        ["alpha", "geo-speed", "walk-speed", "zeta"]
    );
    assert_eq!(setup.unsupported, ["alpha", "zeta"]);
}

/// A host with only `read`, so `read_hashed` is the trait's own (the one the real host uses).
struct Plain;

impl disgaea1_pc_launcher::Host for Plain {
    fn read(&mut self, path: &str) -> std::io::Result<Option<Vec<u8>>> {
        Ok((path == "abc").then(|| b"abc".to_vec()))
    }
    fn folders(&mut self, _: &str) -> std::io::Result<Vec<String>> {
        unreachable!()
    }
    fn create_folder(&mut self, _: &str) -> std::io::Result<()> {
        unreachable!()
    }
    fn write(&mut self, _: &str, _: &[u8]) -> std::io::Result<()> {
        unreachable!()
    }
    fn rename(&mut self, _: &str, _: &str) -> std::io::Result<()> {
        unreachable!()
    }
    fn running(&mut self) -> std::io::Result<bool> {
        unreachable!()
    }
    fn log_state(&mut self, _: &str) -> std::io::Result<disgaea1_pc_launcher::LogState> {
        unreachable!()
    }
    fn start(&mut self, _: &str, _: &str, _: &str) -> std::io::Result<u32> {
        unreachable!()
    }
    fn exited(&mut self) -> bool {
        unreachable!()
    }
    fn stop(&mut self) {
        unreachable!()
    }
    fn sleep(&mut self, _: u64) {
        unreachable!()
    }
    fn elapsed_ms(&mut self) -> u64 {
        unreachable!()
    }
}

#[test]
fn b02_the_hash_is_lowercase_sha256_of_the_bytes() {
    use disgaea1_pc_launcher::Host as _;
    // FIPS 180-2's one-block example, "abc".
    assert_eq!(
        Plain.read_hashed("abc").unwrap(),
        Some((
            b"abc".to_vec(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".to_owned()
        ))
    );
    assert_eq!(Plain.read_hashed("absent").unwrap(), None);
}
