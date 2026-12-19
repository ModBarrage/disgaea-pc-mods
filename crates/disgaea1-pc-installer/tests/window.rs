//! The window's pages and key rules (SPEC B50-B59), driven like the Win32 window drives them.

mod common;

use common::{DESKTOP, Fake, GAME, SYSTEM_X86, payload};
use disgaea1_pc_installer::{
    Control, Event, LAUNCHER, Page, Request, SHORTCUT, SUBDATA, Window, text,
};

fn press(control: Control) -> Event {
    Event::Press(control)
}

#[test]
fn opens_on_the_found_folder_ready_to_install() {
    let mut fake = Fake::pc();
    let window = Window::new(&mut fake, payload(), None);
    assert_eq!(window.page(), Page::Ready);
    assert_eq!(window.folder(), GAME);
    assert!(!window.installed());
    assert_eq!(window.ready_heading(), text::HEADING_NEW);
    assert_eq!(window.action(), text::INSTALL);
    assert_eq!(window.message(), None);
    assert!(window.desktop() && window.start_menu());
    assert_eq!(window.focus(), Control::Install);
}

#[test]
fn our_launcher_beside_another_mods_dll_is_offered_as_a_new_install() {
    let mut fake = Fake::pc();
    fake.file(&format!("{GAME}\\{LAUNCHER}"), b"launcher");
    fake.file(&format!("{GAME}\\XINPUT9_1_0.dll"), b"another mod");
    let mut window = Window::new(&mut fake, payload(), None);
    assert!(!window.installed(), "no Remove");
    assert_eq!(window.ready_heading(), text::HEADING_NEW);
    assert_eq!(window.intro(), text::INTRO_NEW);
    assert_eq!(window.action(), text::INSTALL);
    assert_eq!(window.message(), Some(text::OTHER_DLL));
    assert_eq!(
        window.event(&mut fake, press(Control::Install)),
        Request::Nothing
    );
    assert_eq!(window.page(), Page::Ready);
    assert_eq!(window.message(), Some(text::OTHER_DLL));
}

#[test]
fn a_folder_given_to_setup_is_used_instead_of_the_steam_copy() {
    let mut fake = Fake::pc();
    let other = "D:\\Games\\Disgaea PC";
    let window = Window::new(&mut fake, payload(), Some(other.to_owned()));
    assert_eq!(window.folder(), other);
    assert_eq!(window.message(), Some(text::NO_GAME));
    let window = Window::new(&mut fake, payload(), Some("  ".to_owned()));
    assert_eq!(window.folder(), GAME);
}

#[test]
fn opens_empty_with_the_not_found_line() {
    let mut fake = Fake::pc();
    fake.registry.clear();
    let window = Window::new(&mut fake, payload(), None);
    assert_eq!(window.folder(), "");
    assert_eq!(window.message(), Some(text::NOT_FOUND));
    assert_eq!(window.focus(), Control::Browse);
}

#[test]
fn install_then_finish_starts_the_launcher() {
    let mut fake = Fake::pc();
    let mut window = Window::new(&mut fake, payload(), None);
    assert_eq!(
        window.event(&mut fake, press(Control::Install)),
        Request::Work
    );
    assert_eq!(window.page(), Page::Working);
    assert_eq!(window.working(), text::INSTALLING);
    assert_eq!(window.event(&mut fake, Event::Escape), Request::Nothing);
    assert_eq!(window.event(&mut fake, Event::Close), Request::Nothing);
    window.work(&mut fake);
    assert_eq!(window.page(), Page::Done);
    assert_eq!(window.heading(), text::INSTALLED);
    assert!(window.offer_start() && window.start_now());
    assert_eq!(window.finish(), text::FINISH);
    assert_eq!(window.focus(), Control::Finish);
    assert_eq!(
        window.event(&mut fake, Event::Enter(Control::Finish)),
        Request::Start {
            exe: format!("{GAME}\\{LAUNCHER}"),
            folder: GAME.to_owned()
        }
    );
    assert_eq!(window.started(true), Request::End);
}

#[test]
fn a_launcher_that_does_not_start_is_said_on_the_last_page() {
    let mut fake = Fake::pc();
    let mut window = Window::new(&mut fake, payload(), None);
    window.event(&mut fake, press(Control::Install));
    window.work(&mut fake);
    window.event(&mut fake, press(Control::Finish));
    assert_eq!(window.started(false), Request::Nothing);
    assert_eq!(
        window.lines().last().map(String::as_str),
        Some(text::START_FAILED)
    );
    assert!(!window.offer_start());
    assert_eq!(
        window.event(&mut fake, press(Control::Finish)),
        Request::End
    );
}

#[test]
fn the_start_box_is_unticked_before_steams_first_start_and_can_be_unticked() {
    let mut fake = Fake::pc();
    fake.delete(&format!("{SYSTEM_X86}\\msvcr120.dll"));
    let mut window = Window::new(&mut fake, payload(), None);
    window.event(&mut fake, press(Control::Install));
    window.work(&mut fake);
    assert_eq!(window.lines()[0], text::FIRST_START);
    assert!(window.offer_start() && !window.start_now());
    assert_eq!(
        window.event(&mut fake, press(Control::Finish)),
        Request::End
    );

    let mut fake = Fake::pc();
    let mut window = Window::new(&mut fake, payload(), None);
    window.event(&mut fake, press(Control::Install));
    window.work(&mut fake);
    window.event(&mut fake, Event::Toggle(Control::StartNow));
    assert!(!window.start_now());
    assert_eq!(window.event(&mut fake, Event::Escape), Request::End);
}

#[test]
fn a_refusal_stays_on_the_ready_page_and_writes_nothing() {
    let mut fake = Fake::pc();
    fake.file(&format!("{GAME}\\{SUBDATA}"), b"changed");
    let before = fake.tree(GAME);
    let mut window = Window::new(&mut fake, payload(), None);
    assert_eq!(window.message(), Some(text::NOT_STOCK));
    assert_eq!(
        window.event(&mut fake, press(Control::Install)),
        Request::Nothing
    );
    assert_eq!(window.page(), Page::Ready);
    assert_eq!(window.message(), Some(text::NOT_STOCK));
    assert_eq!(fake.tree(GAME), before);
}

#[test]
fn a_typed_folder_that_holds_an_install_offers_update_first() {
    let mut fake = Fake::pc();
    let other = "D:\\Games\\Disgaea PC";
    fake.folder("D:\\");
    fake.folder("D:\\Games");
    fake.folder(other);
    fake.stock(other);
    fake.file(&format!("{other}\\{LAUNCHER}"), b"old launcher");
    let mut window = Window::new(&mut fake, payload(), None);
    window.set_folder(other);
    assert_eq!(
        window.event(&mut fake, press(Control::Install)),
        Request::Nothing
    );
    assert!(window.installed());
    assert_eq!(window.action(), text::UPDATE);
    assert_eq!(window.ready_heading(), text::HEADING_INSTALLED);
    assert_eq!(
        fake.bytes(&format!("{other}\\{LAUNCHER}")),
        Some(&b"old launcher"[..])
    );
    assert_eq!(
        window.event(&mut fake, press(Control::Install)),
        Request::Work
    );
    window.work(&mut fake);
    assert_eq!(window.heading(), text::INSTALLED);
    // An install without saved settings: the launcher starts every mod off.
    assert_eq!(window.lines()[1], text::MODS_OFF);
}

#[test]
fn files_changed_while_the_window_is_open_offer_the_page_again() {
    let mut fake = Fake::pc();
    let mut window = Window::new(&mut fake, payload(), None);
    assert_eq!(window.action(), text::INSTALL);
    // Another Setup installs into the same folder while this window waits.
    fake.file(&format!("{GAME}\\{LAUNCHER}"), b"launcher");
    assert_eq!(
        window.event(&mut fake, press(Control::Install)),
        Request::Nothing
    );
    assert_eq!(window.action(), text::UPDATE);
    assert_eq!(
        fake.bytes(&format!("{GAME}\\{LAUNCHER}")),
        Some(&b"launcher"[..])
    );
    // And the other way round: Remove after the install went.
    fake.delete(&format!("{GAME}\\{LAUNCHER}"));
    assert_eq!(
        window.event(&mut fake, press(Control::Remove)),
        Request::Nothing
    );
    assert_eq!(window.action(), text::INSTALL);
}

#[test]
fn a_folder_chooser_that_cannot_open_is_said() {
    let mut fake = Fake::pc();
    fake.registry.clear();
    let mut window = Window::new(&mut fake, payload(), None);
    window.browse_failed("Class not registered");
    assert_eq!(
        window.message(),
        Some(
            format!(
                "{} Windows said: Class not registered.",
                text::BROWSE_FAILED
            )
            .as_str()
        )
    );
    assert_eq!(window.focus(), Control::Folder);
    window.browse_failed("");
    assert_eq!(
        window.message(),
        Some(format!("{} {}", text::BROWSE_FAILED, text::NO_REASON).as_str())
    );
}

#[test]
fn a_failed_update_says_not_updated() {
    let mut fake = Fake::pc();
    fake.file(&format!("{GAME}\\{LAUNCHER}"), b"old launcher");
    fake.fail(common::Op::Write, "XINPUT9_1_0.dll.setup-new", 1);
    let mut window = Window::new(&mut fake, payload(), None);
    assert_eq!(
        window.event(&mut fake, press(Control::Install)),
        Request::Work
    );
    window.work(&mut fake);
    assert_eq!(window.heading(), text::NOT_UPDATED);
    assert_eq!(window.finish(), text::CLOSE);
}

#[test]
fn enter_in_the_field_looks_at_the_folder_only() {
    let mut fake = Fake::pc();
    let mut window = Window::new(&mut fake, payload(), None);
    window.set_folder("E:\\Nowhere");
    assert_eq!(
        window.event(&mut fake, Event::Enter(Control::Folder)),
        Request::Nothing
    );
    assert_eq!(window.message(), Some(text::NO_GAME));
    window.set_folder(GAME);
    assert_eq!(
        window.event(&mut fake, Event::Enter(Control::Desktop)),
        Request::Work
    );
}

#[test]
fn browse_takes_the_chosen_folder() {
    let mut fake = Fake::pc();
    fake.registry.clear();
    let mut window = Window::new(&mut fake, payload(), None);
    assert_eq!(
        window.event(&mut fake, press(Control::Browse)),
        Request::Browse
    );
    window.browsed(&mut fake, None);
    assert_eq!(window.folder(), "");
    window.browsed(&mut fake, Some(GAME.to_owned()));
    assert_eq!(window.folder(), GAME);
    assert_eq!(window.message(), None);
    assert_eq!(window.focus(), Control::Install);
}

#[test]
fn unticked_desktop_box_makes_no_desktop_shortcut() {
    let mut fake = Fake::pc();
    let mut window = Window::new(&mut fake, payload(), None);
    window.event(&mut fake, Event::Toggle(Control::Desktop));
    assert!(!window.desktop());
    window.event(&mut fake, press(Control::Install));
    window.work(&mut fake);
    assert_eq!(fake.shortcut(&format!("{DESKTOP}\\{SHORTCUT}")), None);
    assert_eq!(window.lines()[0], text::USE_SHORTCUT);
}

#[test]
fn cancel_and_escape_close_the_ready_page() {
    for event in [
        Event::Escape,
        Event::Close,
        press(Control::Cancel),
        Event::Enter(Control::Cancel),
    ] {
        let mut fake = Fake::pc();
        let before = fake.tree(GAME);
        let mut window = Window::new(&mut fake, payload(), None);
        assert_eq!(window.event(&mut fake, event), Request::End, "{event:?}");
        assert_eq!(fake.tree(GAME), before);
    }
}

#[test]
fn remove_from_the_first_page() {
    let mut fake = Fake::pc();
    let stock = fake.tree(GAME);
    let mut window = Window::new(&mut fake, payload(), None);
    window.event(&mut fake, press(Control::Install));
    window.work(&mut fake);
    let mut window = Window::new(&mut fake, payload(), None);
    assert!(window.installed());
    assert_eq!(window.intro(), text::INTRO_INSTALLED);
    assert_eq!(
        window.event(&mut fake, press(Control::Remove)),
        Request::Work
    );
    assert_eq!(window.working(), text::REMOVING);
    window.work(&mut fake);
    assert_eq!(window.heading(), text::REMOVED);
    assert_eq!(window.lines(), [text::AS_BEFORE.to_owned()]);
    assert!(!window.offer_start());
    assert_eq!(window.finish(), text::FINISH);
    assert_eq!(
        window.event(&mut fake, Event::Enter(Control::Finish)),
        Request::End
    );
    assert_eq!(fake.tree(GAME), stock);
}

#[test]
fn remove_refuses_while_the_game_runs() {
    let mut fake = Fake::pc();
    fake.file(&format!("{GAME}\\{LAUNCHER}"), b"launcher");
    fake.running.insert("dis1_st.exe".into());
    let mut window = Window::new(&mut fake, payload(), None);
    assert_eq!(
        window.event(&mut fake, press(Control::Remove)),
        Request::Nothing
    );
    assert_eq!(window.message(), Some(text::RUNNING));
    assert!(fake.bytes(&format!("{GAME}\\{LAUNCHER}")).is_some());
}
