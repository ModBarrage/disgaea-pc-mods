//! `disgaea-pc-mods`: the Disgaea 1 PC mods launcher. A Windows program with no console.
#![windows_subsystem = "windows"]

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    disgaea1_pc_launcher::windows::run()
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("disgaea-pc-mods runs on Windows");
    ExitCode::from(2)
}
