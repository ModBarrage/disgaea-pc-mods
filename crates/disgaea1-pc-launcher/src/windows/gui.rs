//! The window: Win32 controls laid out at the system DPI, driven by the [`Window`] model (SPEC
//! B50-B52).

use super::raw::{self, Font, Hwnd, Kind, Main, UiEvent};
use crate::{Control, Event, Outcome, Setup, TITLE, Window};
use std::io;

const MOD_MENU: u16 = 101;
const ADVANCED: u16 = 102;
const PLAY: u16 = 103;
const CANCEL: u16 = 104;
const BACK: u16 = 105;
const OPTION: u16 = 200;
const TEXT: u16 = 0;

/// Layout in 96-DPI pixels.
const MARGIN: i32 = 16;
const INDENT: i32 = 28;
const WIDTH: i32 = 360;
const LINE: i32 = 24;
const BUTTON_WIDTH: i32 = 90;
const BUTTON_HEIGHT: i32 = 28;
const NOTICE_HEIGHT: i32 = 68;

struct Controls {
    mod_menu: Hwnd,
    advanced: Hwnd,
    play: Hwnd,
    cancel: Hwnd,
    back: Hwnd,
    options: Vec<Hwnd>,
    first: Vec<Hwnd>,
    second: Vec<Hwnd>,
}

/// Show the window until Play or Cancel.
///
/// # Errors
/// A window or control could not be created.
pub(crate) fn show(setup: &Setup) -> io::Result<Outcome> {
    let dpi = raw::dpi();
    let scale = |pixels: i32| pixels * i32::try_from(dpi).unwrap_or(96) / 96;
    let body = Font::message(dpi, false).ok_or_else(|| io::Error::other("no message font"))?;
    let heading = Font::message(dpi, true).ok_or_else(|| io::Error::other("no message font"))?;
    let mut model = Window::new(setup);
    let notice_height = if model.notice().is_some() {
        NOTICE_HEIGHT + 8
    } else {
        0
    };
    let first_height = MARGIN + LINE * 2 + BUTTON_HEIGHT + 8 + notice_height;
    let second_height = MARGIN + LINE * (1 + i32::try_from(model.labels().len()).unwrap_or(4));
    let buttons_y = first_height.max(second_height) + 16;
    let height = buttons_y + BUTTON_HEIGHT + MARGIN;
    let main = Main::new(TITLE, scale(WIDTH), scale(height), dpi)?;
    let controls = layout(&main, &model, (&body, &heading), buttons_y, &scale)?;
    render(&controls, &model, true);
    raw::show(main.hwnd(), true);
    raw::set_focus(controls.play);
    let mut outcome = Outcome::Cancel;
    main.run(|event| {
        let was_advanced = model.on_advanced();
        let Some(event) = translate(&controls, &model, event) else {
            return true;
        };
        if let Some(end) = model.event(event) {
            outcome = end;
            return false;
        }
        render(&controls, &model, was_advanced != model.on_advanced());
        true
    })?;
    drop(main);
    drop((body, heading));
    Ok(outcome)
}

/// Every control of both pages.
fn layout(
    main: &Main,
    model: &Window,
    (body, heading): (&Font, &Font),
    buttons_y: i32,
    scale: &dyn Fn(i32) -> i32,
) -> io::Result<Controls> {
    let at = |x: i32, y: i32, w: i32, h: i32| (scale(x), scale(y), scale(w), scale(h));
    let text_width = WIDTH - 2 * MARGIN;
    let mut first = vec![main.control(
        Kind::Text,
        "In the game",
        TEXT,
        at(MARGIN, MARGIN, text_width, LINE - 4),
        heading,
    )?];
    let mod_menu = main.control(
        Kind::CheckBox,
        "Mod Menu",
        MOD_MENU,
        at(INDENT, MARGIN + LINE, 240, LINE - 4),
        body,
    )?;
    let advanced = main.control(
        Kind::Button,
        "Advanced",
        ADVANCED,
        at(INDENT, MARGIN + LINE * 2, BUTTON_WIDTH, BUTTON_HEIGHT),
        body,
    )?;
    first.extend([mod_menu, advanced]);
    if let Some(notice) = model.notice() {
        let y = MARGIN + LINE * 2 + BUTTON_HEIGHT + 16;
        first.push(main.control(
            Kind::Text,
            notice,
            TEXT,
            at(MARGIN, y, text_width, NOTICE_HEIGHT),
            body,
        )?);
    }
    let mut second = vec![main.control(
        Kind::Text,
        "Mod Menu options",
        TEXT,
        at(MARGIN, MARGIN, text_width, LINE - 4),
        heading,
    )?];
    let mut options = Vec::new();
    for (index, label) in model.labels().iter().enumerate() {
        let y = MARGIN + LINE * (1 + i32::try_from(index).unwrap_or(0));
        let id = OPTION + u16::try_from(index).unwrap_or(0);
        options.push(main.control(
            Kind::CheckBox,
            label,
            id,
            at(INDENT, y, 240, LINE - 4),
            body,
        )?);
    }
    second.extend(options.iter().copied());
    let back = main.control(
        Kind::Button,
        "Back",
        BACK,
        at(MARGIN, buttons_y, BUTTON_WIDTH, BUTTON_HEIGHT),
        body,
    )?;
    second.push(back);
    let right = WIDTH - MARGIN - BUTTON_WIDTH;
    let play = main.control(
        Kind::DefaultButton,
        "Play",
        PLAY,
        at(
            right - 8 - BUTTON_WIDTH,
            buttons_y,
            BUTTON_WIDTH,
            BUTTON_HEIGHT,
        ),
        body,
    )?;
    let cancel = main.control(
        Kind::Button,
        "Cancel",
        CANCEL,
        at(right, buttons_y, BUTTON_WIDTH, BUTTON_HEIGHT),
        body,
    )?;
    first.extend([play, cancel]);
    let controls = Controls {
        mod_menu,
        advanced,
        play,
        cancel,
        back,
        options,
        first,
        second,
    };
    Ok(controls)
}

/// The model event for a window event.
fn translate(controls: &Controls, model: &Window, event: UiEvent) -> Option<Event> {
    Some(match event {
        UiEvent::Clicked(MOD_MENU) => Event::Toggle(Control::ModMenu),
        UiEvent::Clicked(ADVANCED) => Event::Press(Control::Advanced),
        UiEvent::Clicked(PLAY) => Event::Press(Control::Play),
        UiEvent::Clicked(CANCEL) => Event::Press(Control::Cancel),
        UiEvent::Clicked(BACK) => Event::Press(Control::Back),
        UiEvent::Clicked(id) if id >= OPTION && usize::from(id - OPTION) < model.labels().len() => {
            Event::Toggle(Control::Option(usize::from(id - OPTION)))
        }
        UiEvent::Clicked(_) => return None,
        UiEvent::Enter(focus) => Event::Enter(control(controls, focus)),
        UiEvent::Escape => Event::Escape,
        UiEvent::Close => Event::Close,
    })
}

/// The control with the focus; any other focus counts as Play, which Enter on the first page
/// means anyway (SPEC B15).
fn control(controls: &Controls, focus: Option<Hwnd>) -> Control {
    let named = [
        (controls.mod_menu, Control::ModMenu),
        (controls.advanced, Control::Advanced),
        (controls.play, Control::Play),
        (controls.cancel, Control::Cancel),
        (controls.back, Control::Back),
    ];
    let Some(focus) = focus else {
        return Control::Play;
    };
    if let Some((_, control)) = named.iter().find(|(hwnd, _)| *hwnd == focus) {
        return *control;
    }
    controls
        .options
        .iter()
        .position(|hwnd| *hwnd == focus)
        .map_or(Control::Play, Control::Option)
}

/// Make the controls show the model; on a page change, also the focus.
fn render(controls: &Controls, model: &Window, page_changed: bool) {
    let advanced = model.on_advanced();
    for hwnd in &controls.first {
        raw::show(*hwnd, !advanced);
    }
    for hwnd in &controls.second {
        raw::show(*hwnd, advanced);
    }
    raw::set_check(controls.mod_menu, model.mod_menu());
    raw::enable(controls.advanced, model.advanced_enabled());
    for (hwnd, on) in controls.options.iter().zip(model.pending()) {
        raw::set_check(*hwnd, *on);
    }
    if page_changed {
        raw::set_focus(if model.focus() == Control::Back {
            controls.back
        } else {
            controls.play
        });
    }
}
