//! The window's three pages, boxes and key rules (SPEC B50-B59), with every check, install and
//! Remove it starts. The Win32 window (`windows::gui`) only draws this model and feeds it
//! events, so the page flow is tested on any machine.
//!
//! The folder field sends no event while the player types, so the folder is looked at again
//! when a button is pressed or Enter is pressed in it: if it then turns out to hold an install
//! where the page offered Install, or the other way round (a changed field, or files changed
//! while the window was open), the page changes to offer what fits and nothing is written
//! until the player presses again.

use crate::check::{check, check_remove, holds_install};
use crate::install::{Options, install};
use crate::remove::remove;
use crate::steam::find_game;
use crate::text;
use crate::{Host, LAUNCHER, Payload, folder_text, join};

/// A page of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// The folder, the boxes and Install, or Update or repair and Remove.
    Ready,
    /// Installing or removing.
    Working,
    /// What happened.
    Done,
}

/// A control of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// The game folder field.
    Folder,
    /// Browse.
    Browse,
    /// The desktop shortcut box.
    Desktop,
    /// The Start menu shortcut box.
    StartMenu,
    /// Install, or Update or repair: the ready page's default button.
    Install,
    /// Remove.
    Remove,
    /// Cancel.
    Cancel,
    /// The last page's Start box.
    StartNow,
    /// The last page's Finish or Close.
    Finish,
}

/// What happened in the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// A box was clicked or got Space.
    Toggle(Control),
    /// A button was clicked or got Space.
    Press(Control),
    /// Enter, with the focus on this control.
    Enter(Control),
    /// Escape.
    Escape,
    /// The window's close button or Alt+F4.
    Close,
}

/// What the window must do after an event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Draw the model again.
    Nothing,
    /// Show the folder dialog, then call [`Window::browsed`].
    Browse,
    /// Draw the progress page, then call [`Window::work`].
    Work,
    /// Start this program in this folder, then call [`Window::started`].
    Start {
        /// The launcher.
        exe: String,
        /// The game folder.
        folder: String,
    },
    /// Close the window.
    End,
}

/// The last page's Start box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Start {
    NotOffered,
    Ticked,
    Unticked,
}

/// What the window will do on the progress page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Job {
    Install { first_start: bool },
    Remove,
}

/// The window's state.
#[derive(Debug)]
pub struct Window {
    payload: Payload,
    page: Page,
    folder: String,
    installed: bool,
    message: Option<String>,
    desktop: bool,
    start_menu: bool,
    job: Job,
    heading: &'static str,
    lines: Vec<String>,
    start: Start,
    focus: Control,
}

impl Window {
    /// The ready page for `folder` when one is given (Setup's one optional argument: a game
    /// folder dropped on it), else for the Steam copy Setup finds, else with an empty field
    /// (SPEC B01-B05).
    pub fn new(host: &mut impl Host, payload: Payload, folder: Option<String>) -> Self {
        let folder = folder
            .filter(|folder| !folder_text(folder).is_empty())
            .or_else(|| find_game(host))
            .unwrap_or_default();
        let mut window = Self {
            payload,
            page: Page::Ready,
            folder,
            installed: false,
            message: None,
            desktop: true,
            start_menu: true,
            job: Job::Remove,
            heading: "",
            lines: Vec::new(),
            start: Start::NotOffered,
            focus: Control::Install,
        };
        window.look(host);
        if window.folder.is_empty() {
            window.focus = Control::Browse;
        }
        window
    }

    /// The page shown.
    #[must_use]
    pub fn page(&self) -> Page {
        self.page
    }

    /// The text of the folder field.
    #[must_use]
    pub fn folder(&self) -> &str {
        &self.folder
    }

    /// Take the folder field's text as the player left it.
    pub fn set_folder(&mut self, text: &str) {
        text.clone_into(&mut self.folder);
    }

    /// Whether the folder last looked at holds an install: the ready page then offers Update
    /// or repair and Remove.
    #[must_use]
    pub fn installed(&self) -> bool {
        self.installed
    }

    /// The ready page's heading.
    #[must_use]
    pub fn ready_heading(&self) -> &'static str {
        if self.installed {
            text::HEADING_INSTALLED
        } else {
            text::HEADING_NEW
        }
    }

    /// The ready page's line under the heading.
    #[must_use]
    pub fn intro(&self) -> &'static str {
        if self.installed {
            text::INTRO_INSTALLED
        } else {
            text::INTRO_NEW
        }
    }

    /// The default button's label.
    #[must_use]
    pub fn action(&self) -> &'static str {
        if self.installed {
            text::UPDATE
        } else {
            text::INSTALL
        }
    }

    /// The ready page's message: why Setup will not write to the folder, or that no Steam
    /// copy was found.
    #[must_use]
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Whether the desktop box is ticked.
    #[must_use]
    pub fn desktop(&self) -> bool {
        self.desktop
    }

    /// Whether the Start menu box is ticked.
    #[must_use]
    pub fn start_menu(&self) -> bool {
        self.start_menu
    }

    /// The progress page's line.
    #[must_use]
    pub fn working(&self) -> &'static str {
        match self.job {
            Job::Install { .. } => text::INSTALLING,
            Job::Remove => text::REMOVING,
        }
    }

    /// The last page's heading.
    #[must_use]
    pub fn heading(&self) -> &'static str {
        self.heading
    }

    /// The last page's lines, in order.
    #[must_use]
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// Whether the last page shows the Start box.
    #[must_use]
    pub fn offer_start(&self) -> bool {
        self.start != Start::NotOffered
    }

    /// Whether the Start box is ticked.
    #[must_use]
    pub fn start_now(&self) -> bool {
        self.start == Start::Ticked
    }

    /// The last page's button: Finish after a success, Close after a failure.
    #[must_use]
    pub fn finish(&self) -> &'static str {
        if self.heading == text::INSTALLED || self.heading == text::REMOVED {
            text::FINISH
        } else {
            text::CLOSE
        }
    }

    /// The control that should have the keyboard focus.
    #[must_use]
    pub fn focus(&self) -> Control {
        self.focus
    }

    /// Apply one event.
    pub fn event(&mut self, host: &mut impl Host, event: Event) -> Request {
        match (self.page, event) {
            (
                Page::Ready,
                Event::Close
                | Event::Escape
                | Event::Press(Control::Cancel)
                | Event::Enter(Control::Cancel),
            )
            | (Page::Done, Event::Close | Event::Escape) => Request::End,
            (Page::Ready, Event::Toggle(Control::Desktop)) => {
                self.desktop = !self.desktop;
                Request::Nothing
            }
            (Page::Ready, Event::Toggle(Control::StartMenu)) => {
                self.start_menu = !self.start_menu;
                Request::Nothing
            }
            (Page::Ready, Event::Press(Control::Browse) | Event::Enter(Control::Browse)) => {
                Request::Browse
            }
            (Page::Ready, Event::Enter(Control::Folder)) => {
                self.look(host);
                Request::Nothing
            }
            (Page::Ready, Event::Press(Control::Remove) | Event::Enter(Control::Remove)) => {
                self.act(host, Job::Remove)
            }
            (Page::Ready, Event::Press(Control::Install) | Event::Enter(_)) => {
                self.act(host, Job::Install { first_start: false })
            }
            (Page::Done, Event::Toggle(Control::StartNow)) => {
                self.start = match self.start {
                    Start::Ticked => Start::Unticked,
                    Start::Unticked => Start::Ticked,
                    Start::NotOffered => Start::NotOffered,
                };
                Request::Nothing
            }
            (Page::Done, Event::Press(Control::Finish) | Event::Enter(_)) => {
                if self.start == Start::Ticked {
                    let folder = folder_text(&self.folder).to_owned();
                    Request::Start {
                        exe: join(&folder, LAUNCHER),
                        folder,
                    }
                } else {
                    Request::End
                }
            }
            // The progress page takes no event.
            _ => Request::Nothing,
        }
    }

    /// The folder dialog's answer: a chosen folder, or `None` when it was cancelled.
    pub fn browsed(&mut self, host: &mut impl Host, folder: Option<String>) {
        if let Some(folder) = folder {
            self.folder = folder;
            self.look(host);
            self.focus = Control::Install;
        }
    }

    /// The folder dialog could not open, for this reason: the page says so and points to the
    /// field.
    pub fn browse_failed(&mut self, reason: &str) {
        self.message = Some(format!(
            "{} {}",
            text::BROWSE_FAILED,
            text::windows_said(reason)
        ));
        self.focus = Control::Folder;
    }

    /// Install or remove, on the progress page; then the last page.
    pub fn work(&mut self, host: &mut impl Host) {
        if self.page != Page::Working {
            return;
        }
        let folder = folder_text(&self.folder).to_owned();
        match self.job {
            Job::Install { first_start } => {
                let options = Options {
                    desktop: self.desktop,
                    start_menu: self.start_menu,
                };
                match install(host, &folder, &self.payload, options, first_start) {
                    Ok(installed) => {
                        self.heading = text::INSTALLED;
                        self.lines = installed.lines();
                        // Started before Steam's first start, the game cannot run.
                        self.start = if first_start {
                            Start::Unticked
                        } else {
                            Start::Ticked
                        };
                    }
                    Err(failed) => {
                        self.heading = failed.heading();
                        self.lines = failed.lines();
                    }
                }
            }
            Job::Remove => {
                let removed = remove(host, &folder, &self.payload);
                self.heading = removed.heading();
                self.lines = removed.lines();
            }
        }
        self.page = Page::Done;
        self.focus = Control::Finish;
    }

    /// Whether Finish started the launcher: on a failure the last page says so and stays.
    pub fn started(&mut self, ok: bool) -> Request {
        if ok {
            return Request::End;
        }
        self.lines.push(text::START_FAILED.to_owned());
        self.start = Start::NotOffered;
        Request::Nothing
    }

    /// Look at the folder without writing: whether it holds an install, and why Setup would
    /// not install there.
    fn look(&mut self, host: &mut impl Host) {
        let folder = folder_text(&self.folder).to_owned();
        self.installed = !folder.is_empty() && holds_install(host, &folder, &self.payload);
        self.message = check(host, &folder, &self.payload, false)
            .err()
            .map(|refusal| refusal.sentence());
    }

    /// Press Install, Update or repair, or Remove.
    fn act(&mut self, host: &mut impl Host, job: Job) -> Request {
        let offered = self.installed;
        self.look(host);
        if self.installed != offered {
            return Request::Nothing;
        }
        match job {
            Job::Install { .. } => match check(host, &self.folder, &self.payload, true) {
                Ok(ready) => {
                    self.job = Job::Install {
                        first_start: ready.first_start,
                    };
                }
                Err(refusal) => {
                    self.message = Some(refusal.sentence());
                    return Request::Nothing;
                }
            },
            Job::Remove => {
                if let Err(refusal) = check_remove(host, &self.folder, &self.payload) {
                    self.message = Some(refusal.sentence());
                    return Request::Nothing;
                }
                self.job = Job::Remove;
            }
        }
        self.message = None;
        self.page = Page::Working;
        Request::Work
    }
}
