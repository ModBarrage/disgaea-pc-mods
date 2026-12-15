//! B10-B19: the window model's pages, boxes and keys.
mod common;

use common::Fake;
use disgaea1_pc_launcher::{Choice, Control, Event, Outcome, Setup, Window};
use std::collections::BTreeMap;

fn setup(mod_menu: bool, on: bool) -> Setup {
    let mut fake = Fake::game().with_packs();
    if !mod_menu {
        fake.put("mods\\loader.json", br#"{"mod_menu": false}"#);
    }
    if on {
        fake.put(
            "mods\\loader-options.txt",
            b"disgaea1-mod-options 1\ngeo-speed/geo-speed on\n",
        );
    }
    fake.setup()
}

fn play(mod_menu: bool, on: bool) -> Outcome {
    Outcome::Play(Choice {
        mod_menu,
        options: BTreeMap::from([
            ("geo-speed/geo-speed".to_owned(), on),
            ("walk-speed/walk-speed".to_owned(), false),
        ]),
    })
}

#[test]
fn b10_first_page() {
    let window = Window::new(&setup(true, true));
    assert!(!window.on_advanced() && window.mod_menu() && window.advanced_enabled());
    assert_eq!(
        (window.pending(), window.focus()),
        (&[true, false][..], Control::Play)
    );
    assert_eq!(window.labels(), ["Geo speed", "Walk speed"]);
    let window = Window::new(&setup(false, false));
    assert!(!window.mod_menu() && !window.advanced_enabled());
}

#[test]
fn b11_mod_menu_box_gates_advanced() {
    let mut window = Window::new(&setup(true, false));
    assert_eq!(window.event(Event::Toggle(Control::ModMenu)), None);
    assert!(!window.mod_menu() && !window.advanced_enabled());
    assert_eq!(window.event(Event::Toggle(Control::ModMenu)), None);
    assert!(window.mod_menu() && window.advanced_enabled());
}

#[test]
fn b12_advanced_opens_with_focus_on_back_unless_disabled() {
    for event in [
        Event::Press(Control::Advanced),
        Event::Enter(Control::Advanced),
    ] {
        let mut window = Window::new(&setup(true, false));
        assert_eq!(window.event(event), None);
        assert!(window.on_advanced());
        assert_eq!(window.focus(), Control::Back);
        let mut window = Window::new(&setup(false, false));
        assert_eq!(window.event(event), None);
        assert!(!window.on_advanced());
        assert_eq!(window.focus(), Control::Play);
    }
}

#[test]
fn b13_b14_option_boxes_and_back() {
    for back in [
        Event::Press(Control::Back),
        Event::Enter(Control::Back),
        Event::Escape,
    ] {
        let mut window = Window::new(&setup(true, false));
        window.event(Event::Press(Control::Advanced));
        assert_eq!(window.event(Event::Toggle(Control::Option(0))), None);
        assert_eq!(window.pending(), [true, false]);
        assert_eq!(window.event(back), None);
        assert!(!window.on_advanced());
        assert_eq!(
            (window.pending(), window.focus()),
            (&[true, false][..], Control::Play)
        );
    }
}

#[test]
fn b15_enter_on_the_first_page() {
    let mut window = Window::new(&setup(true, false));
    assert_eq!(
        window.event(Event::Enter(Control::Cancel)),
        Some(Outcome::Cancel)
    );
    for focus in [
        Control::Play,
        Control::ModMenu,
        Control::Back,
        Control::Option(0),
    ] {
        let mut window = Window::new(&setup(true, false));
        assert_eq!(
            window.event(Event::Enter(focus)),
            Some(play(true, false)),
            "{focus:?}"
        );
    }
}

#[test]
fn b16_enter_on_the_advanced_page_is_never_play() {
    for focus in [
        Control::Play,
        Control::Cancel,
        Control::ModMenu,
        Control::Option(0),
        Control::Advanced,
    ] {
        let mut window = Window::new(&setup(true, false));
        window.event(Event::Press(Control::Advanced));
        assert_eq!(window.event(Event::Enter(focus)), None, "{focus:?}");
        assert!(window.on_advanced());
    }
}

#[test]
fn b17_cancel_escape_and_close() {
    for event in [Event::Escape, Event::Press(Control::Cancel), Event::Close] {
        let mut window = Window::new(&setup(true, false));
        assert_eq!(window.event(event), Some(Outcome::Cancel));
    }
    let mut window = Window::new(&setup(true, false));
    window.event(Event::Press(Control::Advanced));
    assert_eq!(window.event(Event::Close), Some(Outcome::Cancel));
}

#[test]
fn b18_play_carries_the_choice_and_hidden_controls_do_nothing() {
    let mut window = Window::new(&setup(true, false));
    window.event(Event::Press(Control::Advanced));
    window.event(Event::Toggle(Control::Option(0)));
    for hidden in [
        Event::Toggle(Control::ModMenu),
        Event::Press(Control::Cancel),
        Event::Press(Control::Play),
        Event::Toggle(Control::Option(5)),
    ] {
        assert_eq!(window.event(hidden), None, "{hidden:?}");
        assert!(window.on_advanced() && window.mod_menu());
    }
    window.event(Event::Press(Control::Back));
    assert_eq!(window.event(Event::Toggle(Control::Option(0))), None);
    assert_eq!(window.pending(), [true, false]);
    window.event(Event::Toggle(Control::ModMenu));
    assert_eq!(
        window.event(Event::Press(Control::Play)),
        Some(play(false, true))
    );
}

#[test]
fn b19_notice_names_unsupported_packs() {
    let mut fake = Fake::game().with_packs();
    assert_eq!(Window::new(&fake.setup()).notice(), None);
    for name in ["a", "b"] {
        fake.put(&format!("mods\\{name}\\mod.json"), b"{}");
    }
    assert_eq!(
        Window::new(&fake.setup()).notice(),
        Some("Not supported by this release, left as they are: a, b")
    );
    for name in ["c", "d", "e", "f", "g"] {
        fake.put(&format!("mods\\{name}\\mod.json"), b"{}");
    }
    assert_eq!(
        Window::new(&fake.setup()).notice(),
        Some("Not supported by this release, left as they are: a, b, c, d, e, and 2 more")
    );
}

#[test]
fn b19_long_names_are_cut_to_fit() {
    let mut fake = Fake::game().with_packs();
    fake.put(&format!("mods\\{}\\mod.json", "x".repeat(40)), b"{}");
    fake.put("mods\\exactly-twenty-four-char\\mod.json", b"{}");
    assert_eq!(
        Window::new(&fake.setup()).notice(),
        Some(format!(
            "Not supported by this release, left as they are: exactly-twenty-four-char, {}…",
            "x".repeat(23)
        ))
        .as_deref()
    );
}
