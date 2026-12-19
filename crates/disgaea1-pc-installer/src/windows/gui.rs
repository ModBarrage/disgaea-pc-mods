//! The window: the launcher's window class, fonts and controls, laid out at the system DPI and
//! driven by the [`Window`] model (SPEC B50-B59).

use super::raw::{drop_queued_input, pick_folder, place_control, set_client_height};
use crate::layout::{
    self, BOX, BUTTON_HEIGHT, BUTTON_WIDTH, FIELD, HEADING, LABEL, MARGIN, WIDE_BUTTON, WIDTH,
};
use crate::text;
use crate::{Control, Event, Host, Page, Request, Window};
use disgaea1_pc_launcher::windows::raw::{self, Child, Font, Hwnd, Kind, Main, UiEvent};
use std::io;
use std::thread;
use std::time::{Duration, Instant};

const BROWSE: u16 = 101;
const DESKTOP: u16 = 102;
const START_MENU: u16 = 103;
const REMOVE: u16 = 104;
const ACTION: u16 = 105;
const CANCEL: u16 = 106;
const START_NOW: u16 = 107;
const FINISH: u16 = 108;
const FOLDER: u16 = 109;
const TEXT: u16 = 0;

/// The shortest time the progress page stays, so it is read rather than flashed.
const WORKING_MS: u64 = 600;

struct Controls {
    heading: Hwnd,
    intro: Hwnd,
    label: Hwnd,
    folder: Hwnd,
    browse: Hwnd,
    desktop: Hwnd,
    start_menu: Hwnd,
    message: Hwnd,
    remove: Hwnd,
    action: Hwnd,
    cancel: Hwnd,
    lines: Hwnd,
    start_now: Hwnd,
    finish: Hwnd,
    ready: Vec<Hwnd>,
}

/// Paragraphs as one control's text.
fn paragraphs(lines: &[String]) -> String {
    lines.join("\r\n\r\n")
}

/// Text heights in the body font at the system DPI.
struct Measure<'a> {
    dpi: u32,
    body: &'a Font,
}

impl Measure<'_> {
    fn scale(&self, pixels: i32) -> i32 {
        layout::scale(self.dpi, pixels)
    }

    /// The height `text` wraps to across the page, at least one label row.
    fn height(&self, text: &str) -> i32 {
        raw::text_height(self.body, text, layout::inner(self.dpi)).max(self.scale(LABEL))
    }

    /// Where the page the model shows puts its rows, and the client height that fits it.
    fn fit(&self, model: &Window) -> Fit {
        match model.page() {
            Page::Ready => Fit::Ready(layout::ready(
                self.dpi,
                self.height(model.intro()),
                model
                    .message()
                    .filter(|message| !message.is_empty())
                    .map(|message| self.height(message)),
            )),
            Page::Working => Fit::Working(layout::working(self.dpi)),
            Page::Done => Fit::Done(layout::done(
                self.dpi,
                self.height(&paragraphs(model.lines())),
                model.offer_start(),
            )),
        }
    }
}

/// One page's layout.
enum Fit {
    Ready(layout::Ready),
    Working(i32),
    Done(layout::Done),
}

impl Fit {
    fn height(&self) -> i32 {
        match self {
            Self::Ready(ready) => ready.height,
            Self::Working(height) => *height,
            Self::Done(done) => done.height,
        }
    }
}

/// Every control of the three pages, in tab order, at no size: [`arrange`] places them.
fn create(main: &Main, model: &Window, (body, heading): (&Font, &Font)) -> io::Result<Controls> {
    let none = (0, 0, 0, 0);
    let heading = main.control(Kind::Text, "", TEXT, none, heading)?;
    let intro = main.control(Kind::Text, "", TEXT, none, body)?;
    let label = main.control(Kind::Text, text::FOLDER, TEXT, none, body)?;
    let folder = main.edit(model.folder(), FOLDER, none, body)?;
    let browse = main.control(Kind::Button, text::BROWSE, BROWSE, none, body)?;
    let desktop = main.control(Kind::CheckBox, text::DESKTOP, DESKTOP, none, body)?;
    let start_menu = main.control(Kind::CheckBox, text::START_MENU, START_MENU, none, body)?;
    let message = main.control(Kind::Text, "", TEXT, none, body)?;
    let remove = main.control(Kind::Button, text::REMOVE, REMOVE, none, body)?;
    let action = main.control(Kind::DefaultButton, "", ACTION, none, body)?;
    let cancel = main.control(Kind::Button, text::CANCEL, CANCEL, none, body)?;
    let lines = main.control(Kind::Text, "", TEXT, none, body)?;
    let start_now = main.control(Kind::CheckBox, text::START_NOW, START_NOW, none, body)?;
    let finish = main.control(Kind::DefaultButton, "", FINISH, none, body)?;
    Ok(Controls {
        heading,
        intro,
        label,
        folder,
        browse,
        desktop,
        start_menu,
        message,
        remove,
        action,
        cancel,
        lines,
        start_now,
        finish,
        ready: vec![
            intro, label, folder, browse, desktop, start_menu, message, cancel,
        ],
    })
}

/// Put the page's controls where `fit` says and make the client area as high as the page; the
/// top-left corner stays and the width is fixed (SPEC B55).
fn arrange(main: &Main, controls: &Controls, measure: &Measure<'_>, fit: &Fit) {
    let s = |pixels: i32| measure.scale(pixels);
    let (left, right) = (s(MARGIN), s(WIDTH - MARGIN));
    let inner = layout::inner(measure.dpi);
    let line = |y: i32, height: i32| (left, y, inner, height);
    let button = |y: i32, x: i32, width: i32| (x, y, s(width), s(BUTTON_HEIGHT));
    let cancel_x = right - s(BUTTON_WIDTH);
    place(controls.heading, line(s(MARGIN), s(HEADING)));
    match fit {
        Fit::Ready(page) => {
            place(controls.intro, line(page.intro_y, page.intro_height));
            place(controls.label, line(page.label_y, s(LABEL)));
            let field_width = inner - s(8) - s(BUTTON_WIDTH);
            place(controls.folder, (left, page.field_y, field_width, s(FIELD)));
            place(
                controls.browse,
                (
                    right - s(BUTTON_WIDTH),
                    page.field_y,
                    s(BUTTON_WIDTH),
                    s(FIELD),
                ),
            );
            place(controls.desktop, line(page.desktop_y, s(BOX)));
            place(controls.start_menu, line(page.start_menu_y, s(BOX)));
            place(controls.message, line(page.message_y, page.message_height));
            place(controls.remove, button(page.buttons_y, left, BUTTON_WIDTH));
            place(
                controls.action,
                button(
                    page.buttons_y,
                    cancel_x - s(8) - s(WIDE_BUTTON),
                    WIDE_BUTTON,
                ),
            );
            place(
                controls.cancel,
                button(page.buttons_y, cancel_x, BUTTON_WIDTH),
            );
        }
        Fit::Working(_) => {}
        Fit::Done(page) => {
            place(controls.lines, line(page.lines_y, page.lines_height));
            place(controls.start_now, line(page.start_now_y, s(BOX)));
            place(
                controls.finish,
                button(page.buttons_y, cancel_x, BUTTON_WIDTH),
            );
        }
    }
    set_client_height(main.hwnd().raw(), fit.height());
}

/// Move and size one control, in client pixels.
fn place(hwnd: Hwnd, rect: (i32, i32, i32, i32)) {
    place_control(hwnd.raw(), rect);
}

/// Show the window until it ends.
///
/// # Errors
/// A window or control could not be created.
pub(crate) fn show(host: &mut impl Host, mut model: Window) -> io::Result<()> {
    let dpi = raw::dpi();
    // Windows gives no reason when it has no message font.
    let body = Font::message(dpi, false).ok_or_else(|| io::Error::other(""))?;
    let heading = Font::message(dpi, true).ok_or_else(|| io::Error::other(""))?;
    let measure = Measure { dpi, body: &body };
    let main = Main::new(
        text::TITLE,
        layout::width(dpi),
        measure.fit(&model).height(),
        dpi,
    )?;
    let controls = create(&main, &model, (&body, &heading))?;
    render(&main, &controls, &measure, &model);
    raw::show(main.hwnd(), true);
    focus(&controls, model.focus());
    main.run(|event| {
        if model.page() == Page::Ready {
            model.set_folder(&raw::text(controls.folder));
        }
        let Some(event) = translate(&controls, event) else {
            return true;
        };
        let page = model.page();
        let mut request = model.event(host, event);
        loop {
            request = match request {
                Request::Nothing => break,
                Request::End => return false,
                Request::Browse => {
                    match pick_folder(
                        main.hwnd().raw(),
                        text::BROWSE_TITLE,
                        crate::folder_text(model.folder()),
                    ) {
                        Ok(chosen) => {
                            let changed = chosen.is_some();
                            model.browsed(host, chosen);
                            if changed {
                                raw::set_text(controls.folder, model.folder());
                            }
                        }
                        Err(error) => model.browse_failed(&crate::reason(&error)),
                    }
                    Request::Nothing
                }
                Request::Work => {
                    render(&main, &controls, &measure, &model);
                    raw::paint(main.hwnd());
                    let started = Instant::now();
                    model.work(host);
                    let spent = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                    if spent < WORKING_MS {
                        thread::sleep(Duration::from_millis(WORKING_MS - spent));
                    }
                    // Keys and clicks made while the work ran were meant for the page before:
                    // a second Enter must not press Finish on a last page not yet seen.
                    drop_queued_input();
                    Request::Nothing
                }
                Request::Start { exe, folder } => {
                    let line = format!("\"{exe}\"");
                    // The launcher goes on running after Setup closes its handle.
                    let ok = Child::start(&exe, &line, &folder).is_ok();
                    model.started(ok)
                }
            };
        }
        render(&main, &controls, &measure, &model);
        if page != model.page()
            || matches!(
                event,
                Event::Press(Control::Browse) | Event::Enter(Control::Browse)
            )
        {
            focus(&controls, model.focus());
        }
        true
    })?;
    drop(main);
    drop((body, heading));
    Ok(())
}

/// The model event for a window event.
fn translate(controls: &Controls, event: UiEvent) -> Option<Event> {
    Some(match event {
        UiEvent::Clicked(BROWSE) => Event::Press(Control::Browse),
        UiEvent::Clicked(DESKTOP) => Event::Toggle(Control::Desktop),
        UiEvent::Clicked(START_MENU) => Event::Toggle(Control::StartMenu),
        UiEvent::Clicked(REMOVE) => Event::Press(Control::Remove),
        UiEvent::Clicked(ACTION) => Event::Press(Control::Install),
        UiEvent::Clicked(CANCEL) => Event::Press(Control::Cancel),
        UiEvent::Clicked(START_NOW) => Event::Toggle(Control::StartNow),
        UiEvent::Clicked(FINISH) => Event::Press(Control::Finish),
        UiEvent::Clicked(_) => return None,
        UiEvent::Enter(focus) => Event::Enter(control(controls, focus)),
        UiEvent::Escape => Event::Escape,
        UiEvent::Close => Event::Close,
    })
}

/// The control with the focus; any other focus counts as the page's default button.
fn control(controls: &Controls, focus: Option<Hwnd>) -> Control {
    let named = [
        (controls.folder, Control::Folder),
        (controls.browse, Control::Browse),
        (controls.desktop, Control::Desktop),
        (controls.start_menu, Control::StartMenu),
        (controls.remove, Control::Remove),
        (controls.action, Control::Install),
        (controls.cancel, Control::Cancel),
        (controls.start_now, Control::StartNow),
        (controls.finish, Control::Finish),
    ];
    focus
        .and_then(|focus| named.iter().find(|(hwnd, _)| *hwnd == focus))
        .map_or(Control::Install, |(_, control)| *control)
}

/// Give the model's control the keyboard focus.
fn focus(controls: &Controls, control: Control) {
    raw::set_focus(match control {
        Control::Folder => controls.folder,
        Control::Browse => controls.browse,
        Control::Desktop => controls.desktop,
        Control::StartMenu => controls.start_menu,
        Control::Remove => controls.remove,
        Control::Install => controls.action,
        Control::Cancel => controls.cancel,
        Control::StartNow => controls.start_now,
        Control::Finish => controls.finish,
    });
}

/// Make the controls show the model, laid out for the page it shows.
fn render(main: &Main, controls: &Controls, measure: &Measure<'_>, model: &Window) {
    let page = model.page();
    let ready = page == Page::Ready;
    let done = page == Page::Done;
    raw::set_text(
        controls.heading,
        match page {
            Page::Ready => model.ready_heading(),
            Page::Working => model.working(),
            Page::Done => model.heading(),
        },
    );
    raw::show(controls.heading, true);
    for hwnd in &controls.ready {
        raw::show(*hwnd, ready);
    }
    raw::show(controls.action, ready);
    raw::show(controls.remove, ready && model.installed());
    raw::show(controls.lines, done);
    raw::show(controls.start_now, done && model.offer_start());
    raw::show(controls.finish, done);
    if ready {
        raw::set_text(controls.intro, model.intro());
        raw::set_text(controls.action, model.action());
        raw::set_text(controls.message, model.message().unwrap_or(""));
        raw::set_check(controls.desktop, model.desktop());
        raw::set_check(controls.start_menu, model.start_menu());
    }
    if done {
        raw::set_text(controls.lines, &paragraphs(model.lines()));
        raw::set_check(controls.start_now, model.start_now());
        raw::set_text(controls.finish, model.finish());
    }
    arrange(main, controls, measure, &measure.fit(model));
}
