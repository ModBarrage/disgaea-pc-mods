//! `disgaea-pc-mods-setup`: Disgaea PC Mods Setup. A Windows program with no console.
#![windows_subsystem = "windows"]

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    disgaea1_pc_installer::windows::run()
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("disgaea-pc-mods-setup runs on Windows");
    ExitCode::from(2)
}
