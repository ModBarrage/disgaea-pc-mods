//! The Windows program: the real host and the window.

mod gui;
mod host;
#[expect(
    unsafe_code,
    reason = "ole32, shell32 and advapi32 are the COM, folder dialog, shortcut, known-folder and registry-read APIs"
)]
mod raw;

use crate::{Payload, Window, text};
use disgaea1_pc_launcher::windows::raw as ui;
use std::process::ExitCode;

/// Run Setup: its one optional argument is a game folder for the field (a folder dropped on
/// the program). Exit 0 when the window closes, 1 after an error box when it could not open.
#[must_use]
pub fn run() -> ExitCode {
    ui::dpi_aware();
    ui::common_controls();
    let apartment = raw::Apartment::new();
    let mut host = host::Real;
    let folder = std::env::args_os()
        .nth(1)
        .map(|folder| folder.to_string_lossy().into_owned());
    let model = Window::new(&mut host, Payload::embedded(), folder);
    let code = match gui::show(&mut host, model) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            ui::error_box(
                text::TITLE,
                &format!(
                    "{} {}",
                    text::NO_WINDOW,
                    text::windows_said(&crate::reason(&error))
                ),
            );
            ExitCode::from(1)
        }
    };
    drop(apartment);
    code
}
