//! The window's pages, boxes and key rules (SPEC B10-B19, gui.py `Window`).

use crate::{Choice, Setup};

/// A control of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// The Mod Menu box.
    ModMenu,
    /// The Advanced button.
    Advanced,
    /// Play.
    Play,
    /// Cancel.
    Cancel,
    /// Back, on the Advanced page.
    Back,
    /// The box of option `i`, on the Advanced page.
    Option(usize),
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

/// How the window ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Play, with the choice.
    Play(Choice),
    /// Cancel: nothing is saved or started.
    Cancel,
}

/// The window's state.
#[derive(Debug)]
pub struct Window {
    advanced: bool,
    mod_menu: bool,
    keys: Vec<String>,
    labels: Vec<String>,
    pending: Vec<bool>,
    focus: Control,
    notice: Option<String>,
}

impl Window {
    /// The first page for this setup (B10).
    #[must_use]
    pub fn new(setup: &Setup) -> Self {
        Self {
            advanced: false,
            mod_menu: setup.mod_menu,
            keys: setup.options.iter().map(crate::MenuOption::key).collect(),
            labels: setup.options.iter().map(|o| o.label.clone()).collect(),
            pending: setup.options.iter().map(|o| o.on).collect(),
            focus: Control::Play,
            notice: notice(&setup.unsupported),
        }
    }

    /// Whether the Advanced page is shown.
    #[must_use]
    pub fn on_advanced(&self) -> bool {
        self.advanced
    }

    /// Whether the Mod Menu box is ticked.
    #[must_use]
    pub fn mod_menu(&self) -> bool {
        self.mod_menu
    }

    /// Whether Advanced can be pressed: Mod Menu ticked and an option to show.
    #[must_use]
    pub fn advanced_enabled(&self) -> bool {
        self.mod_menu && !self.keys.is_empty()
    }

    /// The options' labels, in order.
    #[must_use]
    pub fn labels(&self) -> &[String] {
        &self.labels
    }

    /// The options' pending states, in order.
    #[must_use]
    pub fn pending(&self) -> &[bool] {
        &self.pending
    }

    /// The control that should have the keyboard focus.
    #[must_use]
    pub fn focus(&self) -> Control {
        self.focus
    }

    /// The line naming the packs this release does not load (B19).
    #[must_use]
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// Apply one event; `Some` ends the window.
    pub fn event(&mut self, event: Event) -> Option<Outcome> {
        match (self.advanced, event) {
            (_, Event::Close)
            | (
                false,
                Event::Escape | Event::Press(Control::Cancel) | Event::Enter(Control::Cancel),
            ) => Some(Outcome::Cancel),
            (false, Event::Toggle(Control::ModMenu)) => {
                self.mod_menu = !self.mod_menu;
                None
            }
            (false, Event::Press(Control::Advanced) | Event::Enter(Control::Advanced)) => {
                if self.advanced_enabled() {
                    self.advanced = true;
                    self.focus = Control::Back;
                }
                None
            }
            (false, Event::Press(Control::Play) | Event::Enter(_)) => {
                Some(Outcome::Play(self.choice()))
            }
            (true, Event::Toggle(Control::Option(i))) => {
                if let Some(on) = self.pending.get_mut(i) {
                    *on = !*on;
                }
                None
            }
            (true, Event::Press(Control::Back) | Event::Enter(Control::Back) | Event::Escape) => {
                self.advanced = false;
                self.focus = Control::Play;
                None
            }
            _ => None,
        }
    }

    fn choice(&self) -> Choice {
        Choice {
            mod_menu: self.mod_menu,
            options: self
                .keys
                .iter()
                .cloned()
                .zip(self.pending.iter().copied())
                .collect(),
        }
    }
}

fn notice(unsupported: &[String]) -> Option<String> {
    if unsupported.is_empty() {
        return None;
    }
    let mut names: Vec<String> = unsupported
        .iter()
        .take(5)
        .map(|name| {
            if name.chars().count() > 24 {
                format!("{}…", name.chars().take(23).collect::<String>())
            } else {
                name.clone()
            }
        })
        .collect();
    if unsupported.len() > 5 {
        names.push(format!("and {} more", unsupported.len() - 5));
    }
    Some(format!(
        "Not supported by this release, left as they are: {}",
        names.join(", ")
    ))
}
