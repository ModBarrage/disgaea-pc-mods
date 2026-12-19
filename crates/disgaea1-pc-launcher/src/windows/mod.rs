//! The Windows program: the real host, the window and the error box (SPEC B50-B53).

mod gui;
mod host;
#[expect(
    unsafe_code,
    missing_debug_implementations,
    clippy::must_use_candidate,
    reason = "Win32 window, font, control, process and known-folder APIs, public for Setup"
)]
pub mod raw;

use crate::{Outcome, TITLE, join, play, startup};
use std::process::ExitCode;

/// Run the launcher: startup, the window, then Play. Exit 0 after Cancel or a started game,
/// 1 after an error box.
#[must_use]
pub fn run() -> ExitCode {
    raw::dpi_aware();
    raw::common_controls();
    let failed = |text: &str| {
        raw::error_box(TITLE, text);
        ExitCode::from(1)
    };
    let game = match std::env::current_exe() {
        Ok(exe) => match exe.parent().and_then(|folder| folder.to_str()) {
            Some(folder) => folder.to_owned(),
            None => return failed("The launcher's folder could not be read."),
        },
        Err(error) => return failed(&format!("The launcher's folder could not be read: {error}")),
    };
    let home = match raw::local_app_data() {
        Ok(folder) => join(&folder, TITLE),
        Err(error) => {
            return failed(&format!(
                "The local application data folder could not be read: {error}"
            ));
        }
    };
    let mut host = host::Real::new();
    let setup = match startup(&mut host, &game, &home) {
        Ok(setup) => setup,
        Err(fatal) => return failed(&fatal.shown(None)),
    };
    match gui::show(&setup) {
        Ok(Outcome::Cancel) => ExitCode::SUCCESS,
        Ok(Outcome::Play(choice)) => match play(&mut host, &setup, &choice) {
            Ok(_) => ExitCode::SUCCESS,
            Err(failure) => failed(&failure.fatal.shown(failure.log.as_deref())),
        },
        Err(error) => failed(&format!("The window could not be opened: {error}")),
    }
}
