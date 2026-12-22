//! B30-B33: the merged tables and the menu file, over synthetic archives.
mod common;

use common::{script_entries, script_table, subdata, talk_entries, talk_table};
use disgaea1_pc_launcher::{Fatal, MenuOption, build_tables};
use disgaea1_script_core::{File, Instruction, ScriptEntry, TalkCommand, TalkEntry};
use std::collections::BTreeMap;

fn option(id: &str, flag: u16, mode: Option<(&str, u32)>, on: bool) -> MenuOption {
    MenuOption {
        pack: "geo-speed".into(),
        id: id.into(),
        label: format!("Option {flag}"),
        flag,
        mode: mode.map(|(label, script)| (label.to_owned(), script)),
        on,
    }
}

fn geo(on: bool) -> MenuOption {
    MenuOption {
        label: "Geo speed".into(),
        ..option("geo-speed", 3598, None, on)
    }
}

fn installed() -> Vec<String> {
    vec!["geo-speed".into()]
}

fn talk(bytes: &[u8]) -> Vec<TalkEntry> {
    let File::Talk(entries) = File::parse(bytes, "talk").unwrap() else {
        panic!("not talk")
    };
    entries
}

fn script(bytes: &[u8]) -> Vec<ScriptEntry> {
    let File::Script(entries) = File::parse(bytes, "script").unwrap() else {
        panic!("not script")
    };
    entries
}

fn fixed(opcode: u8, args: &[u8]) -> TalkCommand {
    TalkCommand::Fixed {
        opcode,
        args: args.to_vec(),
    }
}

fn u24(value: u32) -> Vec<u8> {
    value.to_le_bytes()[..3].to_vec()
}

#[test]
fn b30_talk_keeps_stock_order_replaces_101_in_place_then_appends_the_mode_entries_and_story() {
    let built = build_tables(
        &subdata(&talk_table(), &script_table()),
        &[geo(true)],
        &BTreeMap::new(),
        &installed(),
    )
    .unwrap();
    let entries = talk(&built.talk);
    assert_eq!(
        entries.iter().map(|e| e.id).collect::<Vec<_>>(),
        [100, 101, 102, 299_803, 299_801]
    );
    let stock = talk_entries();
    assert_eq!(entries[0], stock[0]);
    assert_eq!(entries[2], stock[2]);
    let start = &entries[1];
    assert_eq!((start.dungeon, start.raw_search), (0, 0));
    assert!(start.positive.is_empty() && start.negative.is_empty());
    assert_eq!(
        (start.positive_unused.clone(), start.negative_unused.clone()),
        (vec![0; 4], vec![0; 4])
    );
    assert_eq!(
        start.code,
        [
            fixed(0x0b, &u24(299_802)),
            fixed(0x0c, &u24(299_803)),
            fixed(0xff, &[]),
            fixed(0x0b, &u24(0))
        ]
    );
    assert_eq!(
        entries[4],
        TalkEntry {
            id: 299_801,
            ..stock[1].clone()
        }
    );
}

#[test]
fn b30_script_appends_the_three_menu_scripts_in_order() {
    let built = build_tables(
        &subdata(&talk_table(), &script_table()),
        &[geo(false)],
        &BTreeMap::new(),
        &installed(),
    )
    .unwrap();
    let entries = script(&built.script);
    assert_eq!(
        entries.iter().map(|e| e.id).collect::<Vec<_>>(),
        [1, 2, 299_802, 299_804, 299_805]
    );
    assert_eq!(entries[..2], script_entries()[..]);
    let op = |opcode: u8, args: &[u8]| Instruction::Op {
        opcode,
        args: args.to_vec(),
    };
    assert_eq!(
        entries[3].code,
        [
            op(0x08, &[1, 0x11, 0x0e, 1, 0, 0, 0]),
            op(0x08, &[1, 0x10, 0x0e, 1, 0, 1, 0]),
            op(0x54, &[0x11, 0x0e])
        ]
    );
    // The mode menu's Back only sets scene state 100: a C8/0x63 reset would clear the game's
    // current track, so the title would start its music again from the beginning.
    assert_eq!(entries[4].code, [op(0xc9, &[100, 0])]);
    assert_eq!(entries[2].code.len(), 9);
}

#[test]
fn b30_reserved_ids_already_present_are_replaced_in_place() {
    let mut scripts = script_entries();
    scripts.insert(
        1,
        ScriptEntry {
            id: 299_804,
            code: vec![],
            trailer: vec![],
        },
    );
    let mut talks = talk_entries();
    talks.push(TalkEntry {
        id: 299_801,
        ..talks[0].clone()
    });
    let table = |file: File| file.to_bytes().unwrap();
    let archive = subdata(&table(File::Talk(talks)), &table(File::Script(scripts)));
    let built = build_tables(&archive, &[geo(true)], &BTreeMap::new(), &installed()).unwrap();
    assert_eq!(
        script(&built.script)
            .iter()
            .map(|e| e.id)
            .collect::<Vec<_>>(),
        [1, 299_804, 2, 299_802, 299_805]
    );
    let entries = talk(&built.talk);
    assert_eq!(
        entries.iter().map(|e| e.id).collect::<Vec<_>>(),
        [100, 101, 102, 299_801, 299_803]
    );
    assert_eq!(
        entries[3],
        TalkEntry {
            id: 299_801,
            ..talk_entries()[1].clone()
        }
    );
}

fn menu_rows(entry: &TalkEntry) -> Vec<Vec<u8>> {
    entry
        .code
        .iter()
        .filter_map(|c| match c {
            TalkCommand::Menu { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn wide(text: &str) -> Vec<u8> {
    let mapped: String = text
        .chars()
        .map(|c| match c {
            ' ' => '\u{3000}',
            '!'..='~' => char::from_u32(u32::from(c) + 0xfee0).unwrap(),
            _ => c,
        })
        .collect();
    charset::shift_jis::encode(&mapped).unwrap()
}

#[test]
fn b32_one_mode_entry_per_split_in_combination_order() {
    let options = [
        option("a", 200, Some(("Alpha", 7)), true),
        option("b", 300, None, false),
        option("c", 400, Some(("Gamma", 9)), false),
    ];
    let built = build_tables(
        &subdata(&talk_table(), &script_table()),
        &options,
        &BTreeMap::new(),
        &installed(),
    )
    .unwrap();
    let modes: Vec<TalkEntry> = talk(&built.talk)
        .into_iter()
        .filter(|e| e.id == 299_803)
        .collect();
    let splits: Vec<(Vec<u16>, Vec<u16>)> = modes
        .iter()
        .map(|e| (e.positive.clone(), e.negative.clone()))
        .collect();
    assert_eq!(
        splits,
        [
            (vec![], vec![200, 400]),
            (vec![200], vec![400]),
            (vec![400], vec![200]),
            (vec![200, 400], vec![])
        ]
    );
    for entry in &modes {
        assert_eq!(entry.positive.len() + entry.positive_unused.len(), 4);
        assert_eq!(entry.negative.len() + entry.negative_unused.len(), 4);
        assert!(
            entry
                .positive_unused
                .iter()
                .chain(&entry.negative_unused)
                .all(|v| *v == 0)
        );
    }
    check_rows(&modes);
}

fn check_rows(modes: &[TalkEntry]) {
    let labels = |names: &[&str]| {
        names
            .iter()
            .map(|n| wide(&format!("・{n}")))
            .collect::<Vec<_>>()
    };
    assert_eq!(menu_rows(&modes[0]), labels(&["Story", "Mods", "Back"]));
    assert_eq!(
        menu_rows(&modes[3]),
        labels(&["Story", "Alpha", "Gamma", "Mods", "Back"])
    );
    let code = &modes[1].code;
    assert_eq!(
        code[..3],
        [
            fixed(0x07, &[1, 0]),
            fixed(0x05, &2210u16.to_le_bytes()),
            TalkCommand::Text {
                opcode: 1,
                text: wide("Choose a mode, dood!")
            }
        ]
    );
    assert_eq!(
        code[3],
        TalkCommand::Menu {
            count: 4,
            marker: true,
            text: wide("・Story")
        }
    );
    assert_eq!(
        code[4..8],
        [
            fixed(0x05, &[1, 0]),
            fixed(0x0c, &u24(299_801)),
            fixed(0xff, &[]),
            fixed(0x0b, &u24(0))
        ]
    );
    assert_eq!(
        code[8],
        TalkCommand::Menu {
            count: 1,
            marker: false,
            text: wide("・Alpha")
        }
    );
    assert_eq!(
        code[9..13],
        [
            fixed(0x05, &[1, 0]),
            fixed(0x0b, &u24(7)),
            fixed(0xff, &[]),
            fixed(0x0b, &u24(0))
        ]
    );
    assert_eq!(
        code[14..19],
        [
            fixed(0x05, &[1, 0]),
            fixed(0x0b, &u24(299_804)),
            fixed(0x0c, &u24(299_803)),
            fixed(0xff, &[]),
            fixed(0x0b, &u24(0))
        ]
    );
    assert_eq!(
        code[20..],
        [
            fixed(0x05, &[1, 0]),
            fixed(0x0b, &u24(299_805)),
            fixed(0xff, &[]),
            fixed(0x0b, &u24(0))
        ]
    );
}

#[test]
fn b31_menu_file_lists_options_then_installed_keeps() {
    let saved = BTreeMap::from([
        ("geo-speed/geo-speed".to_owned(), false),
        ("other-pack/x".to_owned(), true),
        ("gone/y".to_owned(), false),
    ]);
    let installed = vec!["geo-speed".to_owned(), "other-pack".to_owned()];
    let built = build_tables(
        &subdata(&talk_table(), &script_table()),
        &[geo(true)],
        &saved,
        &installed,
    )
    .unwrap();
    assert_eq!(
        built.menu,
        "disgaea1-mod-menu 2\nopen 3600\ndone 3601\noption 3598 geo-speed/geo-speed on Geo speed\nkeep other-pack/x on\n"
    );
}

#[test]
fn b31_menu_file_over_4096_bytes_is_refused() {
    let mut saved = BTreeMap::new();
    for n in 0..200 {
        saved.insert(format!("other-pack/option-number-{n:04}"), true);
    }
    let installed = vec!["geo-speed".to_owned(), "other-pack".to_owned()];
    let result = build_tables(
        &subdata(&talk_table(), &script_table()),
        &[geo(true)],
        &saved,
        &installed,
    );
    assert_eq!(result, Err(Fatal::MenuTooLong));
    assert!(Fatal::MenuTooLong.to_string().contains("4096 bytes"));
}

#[test]
fn b31_menu_file_of_exactly_4096_bytes_is_kept() {
    let head =
        "disgaea1-mod-menu 2\nopen 3600\ndone 3601\noption 3598 geo-speed/geo-speed on Geo speed\n"
            .len();
    // `keep other-pack/<id> on\n` is 20 bytes plus the id.
    let mut saved = BTreeMap::new();
    let mut length = head;
    let mut n = 0;
    while 4096 - length > 20 + 32 + 21 {
        saved.insert(format!("other-pack/{n:032}"), true);
        length += 20 + 32;
        n += 1;
    }
    let last = 4096 - length - 20;
    saved.insert(format!("other-pack/z{}", "z".repeat(last - 1)), true);
    let installed = vec!["geo-speed".to_owned(), "other-pack".to_owned()];
    let built = build_tables(
        &subdata(&talk_table(), &script_table()),
        &[geo(true)],
        &saved,
        &installed,
    )
    .unwrap();
    assert_eq!(built.menu.len(), 4096);
}

#[test]
fn b33_archives_without_the_tables_name_the_step() {
    let no_start = {
        let rows = [pspfsv1_core::Member {
            name: "OTHER.DAT",
            decompressed_size: 0,
        }];
        let layout = pspfsv1_core::Layout {
            sectors: false,
            groups: vec![],
            tail_zeros: 0,
        };
        let mut out = Vec::new();
        pspfsv1_core::write_archive(&mut out, &rows, &layout, |_| Ok(std::io::Cursor::new(b"x")))
            .unwrap();
        out
    };
    let cases: [(Vec<u8>, &str); 3] = [
        (no_start, "START.DAT members"),
        (b"not an archive".to_vec(), "SUBDATA.DAT"),
        (
            subdata(
                &File::Talk(vec![talk_entries()[0].clone()])
                    .to_bytes()
                    .unwrap(),
                &script_table(),
            ),
            "TALK 101",
        ),
    ];
    for (archive, step) in cases {
        match build_tables(&archive, &[geo(true)], &BTreeMap::new(), &installed()) {
            Err(Fatal::Tables(why)) => assert!(why.contains(step), "{why}"),
            other => panic!("{step}: {other:?}"),
        }
    }
}

#[test]
fn b30_five_options_but_only_four_mode_filters() {
    let mut five: Vec<MenuOption> = (0..5u16)
        .map(|n| option(&format!("o{n}"), 3594 + n, Some(("M", 12)), false))
        .collect();
    let stock = subdata(&talk_table(), &script_table());
    let build = |options: &[MenuOption]| build_tables(&stock, options, &BTreeMap::new(), &[]);
    assert!(matches!(build(&five), Err(Fatal::Tables(_))));
    five[4].mode = None;
    build(&five).expect("five rows fit when at most four add modes");
    five.push(option("sixth", 3599, None, false));
    assert!(matches!(build(&five), Err(Fatal::Tables(_))));
}
