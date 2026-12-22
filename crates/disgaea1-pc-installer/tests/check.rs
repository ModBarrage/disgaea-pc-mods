//! The checks before anything is written (SPEC B10-B17).

mod common;

use common::{Fake, GAME, Op, SYSTEM_X86, earlier_dll, payload};
use disgaea1_pc_installer::{
    DLL, EARLIER_DLLS, LAUNCHER, Payload, Ready, Refusal, SUBDATA, check, check_remove,
    holds_install, text,
};

#[test]
fn a_stock_folder_is_ready() {
    let mut fake = Fake::pc();
    assert_eq!(
        check(&mut fake, GAME, &payload(), true),
        Ok(Ready {
            installed: false,
            first_start: false
        })
    );
    assert_eq!(fake.tree(GAME).len(), 9, "the write check leaves nothing");
}

#[test]
fn refusals_in_order() {
    type Case = (&'static str, fn(&mut Fake), Refusal);
    let payload = payload();
    let cases: [Case; 7] = [
        ("  ", |_| {}, Refusal::NoFolder),
        ("", |_| {}, Refusal::NoFolder),
        (
            GAME,
            |f| f.delete(&format!("{GAME}\\dis1_st.exe")),
            Refusal::NoGame,
        ),
        (
            GAME,
            |f| f.file(&format!("{GAME}\\{SUBDATA}"), b"changed tables"),
            Refusal::NotStock,
        ),
        (
            GAME,
            |f| f.file(&format!("{GAME}\\dis1_st.exe"), b"patched"),
            Refusal::NotStock,
        ),
        (
            GAME,
            |f| {
                f.running.insert("disgaea-pc-mods.exe".into());
            },
            Refusal::Running,
        ),
        (
            GAME,
            |f| f.file(&format!("{GAME}\\{DLL}"), b"another mod"),
            Refusal::OtherDll,
        ),
    ];
    for (folder, change, refusal) in cases {
        let mut fake = Fake::pc();
        change(&mut fake);
        assert_eq!(check(&mut fake, folder, &payload, false), Err(refusal));
    }
    let mut fake = Fake::pc();
    fake.running.insert("dis1_st.exe".into());
    assert_eq!(
        check(&mut fake, GAME, &payload, false),
        Err(Refusal::Running)
    );
    // Two faults at once: the first check in the order is the one said.
    let mut fake = Fake::pc();
    fake.file(&format!("{GAME}\\{SUBDATA}"), b"changed tables");
    fake.running.insert("disgaea-pc-mods.exe".into());
    assert_eq!(
        check(&mut fake, GAME, &payload, false),
        Err(Refusal::NotStock)
    );
    let mut fake = Fake::pc();
    fake.file(&format!("{GAME}\\{DLL}"), b"another mod");
    fake.running.insert("dis1_st.exe".into());
    assert_eq!(
        check(&mut fake, GAME, &payload, false),
        Err(Refusal::Running)
    );
}

#[test]
fn a_quoted_folder_is_the_folder() {
    let mut fake = Fake::pc();
    assert!(check(&mut fake, &format!(" \"{GAME}\" "), &payload(), true).is_ok());
}

#[test]
fn an_unwritable_folder_is_refused_only_by_the_write_check() {
    let mut fake = Fake::pc();
    fake.fail(Op::Write, "disgaea-pc-mods-setup.check", 1);
    assert!(check(&mut fake, GAME, &payload(), false).is_ok());
    assert_eq!(
        check(&mut fake, GAME, &payload(), true),
        Err(Refusal::Unwritable("Access is denied".into()))
    );
    assert_eq!(
        Refusal::Unwritable(String::new()).sentence(),
        text::UNWRITABLE
    );
}

#[test]
fn a_damaged_payload_is_refused() {
    let mut fake = Fake::pc();
    let whole = payload();
    assert!(whole.whole());
    assert_eq!(
        check(&mut fake, GAME, &Payload::new(&[]), false),
        Err(Refusal::Damaged)
    );
    // The program the gate builds embeds no payload, so it refuses every folder.
    assert_eq!(
        check(&mut fake, GAME, &Payload::embedded(), false),
        Err(Refusal::Damaged)
    );
}

#[test]
fn the_earlier_dlls_are_the_published_zips() {
    // SHA-256 of XINPUT9_1_0.dll in published zips, in order from 0.10 through 0.13.
    let published = [
        "77629ae54bbd5e709b37842c6e8fb6b80ca5441c403ced36ba87f54783eda361",
        "b60d10f98d1e4b40e761613be337a004016b642c7bcf28d2daed6052fa40c0cf",
        "99906e9f27b28762588fe44321e9594ea5b8ac346d3042d308dacf0888ce04fe",
        "d1ad6952abd2130f0a2eb40709ebc776cd27433e6b9efe03543caf0d4c1397d6",
    ];
    assert_eq!(EARLIER_DLLS.as_slice(), published);
    for digest in published {
        assert!(payload().ours(digest), "{digest}");
    }
}

#[test]
fn earlier_releases_count_as_ours() {
    for release in 0..EARLIER_DLLS.len() {
        let mut fake = Fake::pc();
        fake.file(&format!("{GAME}\\{LAUNCHER}"), b"launcher");
        fake.file(&format!("{GAME}\\{DLL}"), &earlier_dll(release));
        let ready = check(&mut fake, GAME, &payload(), false).expect("ours");
        assert!(ready.installed, "release {release}");
    }
    // The launcher without a DLL: a broken install that Update or repair mends.
    let mut fake = Fake::pc();
    fake.file(&format!("{GAME}\\{LAUNCHER}"), b"launcher");
    assert!(
        check(&mut fake, GAME, &payload(), false)
            .expect("ready")
            .installed
    );
}

#[test]
fn only_our_launcher_with_our_dll_or_none_is_an_install() {
    let payload = payload();
    // Our DLL without the launcher: no install, and Install is offered.
    let mut fake = Fake::pc();
    fake.file(&format!("{GAME}\\{DLL}"), &earlier_dll(2));
    assert!(!holds_install(&mut fake, GAME, &payload));
    assert_eq!(
        check(&mut fake, GAME, &payload, false),
        Ok(Ready {
            installed: false,
            first_start: false
        })
    );
    // Our launcher beside another mod's DLL: no install of ours, the DLL refusal, no Remove.
    let mut fake = Fake::pc();
    fake.file(&format!("{GAME}\\{LAUNCHER}"), b"launcher");
    fake.file(&format!("{GAME}\\{DLL}"), b"another mod");
    assert!(!holds_install(&mut fake, GAME, &payload));
    assert_eq!(
        check(&mut fake, GAME, &payload, false),
        Err(Refusal::OtherDll)
    );
    assert_eq!(
        check_remove(&mut fake, GAME, &payload),
        Err(Refusal::NotInstalled)
    );
    // A DLL that cannot be read is not counted as ours.
    let mut fake = Fake::pc();
    fake.file(&format!("{GAME}\\{LAUNCHER}"), b"launcher");
    fake.file(&format!("{GAME}\\{DLL}"), &earlier_dll(2));
    fake.fail(Op::Read, DLL, 1);
    assert!(!holds_install(&mut fake, GAME, &payload));
}

#[test]
fn first_start_is_needed_when_a_library_is_missing() {
    let mut fake = Fake::pc();
    fake.delete(&format!("{SYSTEM_X86}\\OpenAL32.dll"));
    assert!(
        check(&mut fake, GAME, &payload(), false)
            .expect("ready")
            .first_start
    );
    fake.file(&format!("{GAME}\\OpenAL32.dll"), b"beside the game");
    assert!(
        !check(&mut fake, GAME, &payload(), false)
            .expect("ready")
            .first_start
    );
}

#[test]
fn remove_needs_an_install_but_not_stock_files() {
    let payload = payload();
    let mut fake = Fake::pc();
    assert_eq!(
        check_remove(&mut fake, GAME, &payload),
        Err(Refusal::NotInstalled)
    );
    fake.file(&format!("{GAME}\\{LAUNCHER}"), b"launcher");
    fake.file(&format!("{GAME}\\{SUBDATA}"), b"changed tables");
    assert_eq!(check_remove(&mut fake, GAME, &payload), Ok(()));
    fake.running.insert("dis1_st.exe".into());
    assert_eq!(
        check_remove(&mut fake, GAME, &payload),
        Err(Refusal::Running)
    );
}

#[test]
fn a_folder_the_zip_was_unpacked_into_is_no_install() {
    let payload = payload();
    let mut fake = Fake::pc();
    let unpacked = "C:\\Users\\player\\Downloads\\disgaea-pc-mods-v0.12.0";
    fake.folder("C:\\Users\\player\\Downloads");
    fake.folder(unpacked);
    fake.file(&format!("{unpacked}\\{LAUNCHER}"), b"launcher");
    fake.file(&format!("{unpacked}\\{DLL}"), &earlier_dll(2));
    assert!(!holds_install(&mut fake, unpacked, &payload));
    assert_eq!(
        check_remove(&mut fake, unpacked, &payload),
        Err(Refusal::NoGame)
    );
    assert!(!fake.log.iter().any(|line| line.starts_with("write ")));
}

#[test]
fn sentences() {
    assert_eq!(Refusal::NoFolder.sentence(), text::NOT_FOUND);
    assert_eq!(
        Refusal::Read("The device is not ready".into()).sentence(),
        "Setup could not read the game folder. Windows said: The device is not ready."
    );
    assert_eq!(text::windows_said(""), text::NO_REASON);
    let long = text::longest_reason();
    assert_eq!(long.chars().count(), text::MAX_REASON);
    let said = text::windows_said(&format!("{long} and more words after it"));
    assert!(said.ends_with('…'), "{said}");
    assert!(said.chars().count() <= "Windows said: ".len() + text::MAX_REASON + 1);
    assert_eq!(
        text::windows_said("Access is denied"),
        "Windows said: Access is denied."
    );
}
