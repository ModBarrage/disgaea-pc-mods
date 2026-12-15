//! A1: byte identity with the Python launcher over the stock SUBDATA.DAT, run by hand:
//! `DISGAEA1_SUBDATA=<path> DISGAEA1_A1_REFERENCE=<reference.json> cargo test --test a1 -- --ignored`.
//! The archive stays outside the repository; this file holds no game bytes, only the reference
//! hashes and command line from the current Python launcher using the Geo Speed pack alone.
mod common;

use common::{Fake, GEO_MANIFEST, Op, WALK_MANIFEST, hex, ready_log};
use disgaea1_pc_launcher::{Choice, DLL, Host, join, play, startup};
use std::collections::BTreeMap;

#[test]
#[ignore = "needs the stock SUBDATA.DAT outside the repository"]
fn a1_tables_menu_and_command_line_match_the_python_launcher() {
    let subdata = std::fs::read(std::env::var("DISGAEA1_SUBDATA").expect("DISGAEA1_SUBDATA"))
        .expect("archive");
    let reference =
        std::fs::read(std::env::var("DISGAEA1_A1_REFERENCE").expect("DISGAEA1_A1_REFERENCE"))
            .expect("reference");
    let reference = json::parse(&reference).expect("reference json");
    let text = |value: Option<&json::Value>| match value {
        Some(json::Value::String(text)) => text.clone(),
        other => panic!("not a string: {other:?}"),
    };
    let command = reference.get("command").expect("command");
    let (game, home) = (text(command.get("game")), text(command.get("home")));
    for case in ["on", "off"] {
        let expected = reference
            .get("cases")
            .and_then(|cases| cases.get(case))
            .expect("case");
        let mut fake = Fake {
            game: game.clone(),
            ..Fake::default()
        };
        let exe = join(&game, "dis1_st.exe");
        fake.files.insert(exe.clone(), b"synthetic".to_vec());
        fake.hashes
            .insert(exe, disgaea1_pc_launcher::GAME_SHA256.to_owned());
        fake.files
            .insert(join(&game, DLL), b"synthetic proxy DLL".to_vec());
        fake.files
            .insert(join(&game, "SUBDATA.DAT"), subdata.clone());
        let mods = join(&game, "mods");
        fake.dirs.insert(mods.clone());
        fake.dirs.insert(join(&mods, "geo-speed"));
        fake.files.insert(
            join(&mods, "geo-speed\\mod.json"),
            GEO_MANIFEST.as_bytes().to_vec(),
        );
        fake.dirs.insert(join(&mods, "walk-speed"));
        fake.files
            .insert(join(&mods, "walk-speed\\mod.json"), WALK_MANIFEST.to_vec());
        let options = format!("disgaea1-mod-options 1\ngeo-speed/geo-speed {case}\n");
        fake.files
            .insert(join(&mods, "loader-options.txt"), options.into_bytes());
        fake.answers = vec![(0, ready_log())];
        let setup = startup(&mut fake, &game, &home).expect("startup");
        let choice = Choice {
            mod_menu: true,
            options: BTreeMap::from([("geo-speed/geo-speed".to_owned(), case == "on")]),
        };
        let started = play(&mut fake, &setup, &choice).expect("play");
        let tables = join(&home, "tables");
        for name in ["TALK.DAT", "SCRIPT.DAT", "MENU.TXT"] {
            let bytes = fake.read(&join(&tables, name)).unwrap().expect(name);
            let reference_bytes = if name == "MENU.TXT" {
                // The Geo-only reference omits Walk Speed. Its overlapping
                // rows must stay byte-identical.
                let menu = String::from_utf8(bytes).unwrap();
                let walk = "option 3599 walk-speed/walk-speed off Walk speed\n";
                assert_eq!(menu.matches(walk).count(), 1);
                menu.replacen(walk, "", 1).into_bytes()
            } else {
                bytes
            };
            assert_eq!(
                hex(&reference_bytes),
                text(expected.get(name)),
                "{case} {name}"
            );
        }
        assert_eq!(
            started.line,
            text(command.get("line")),
            "{case} command line"
        );
        let starts: Vec<_> = fake
            .ops
            .iter()
            .filter(|op| matches!(op, Op::Start { .. }))
            .collect();
        assert_eq!(
            starts,
            [&Op::Start {
                exe: join(&game, "dis1_st.exe"),
                line: started.line.clone(),
                folder: game.clone()
            }],
        );
    }
}
