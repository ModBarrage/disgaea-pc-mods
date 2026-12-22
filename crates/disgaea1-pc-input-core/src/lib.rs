//! The logic of the proxy `XINPUT9_1_0.dll` for the 32-bit Steam build of
//! Disgaea 1 PC: build admission, the log, the four `XInput` forwarders, the
//! mod list, the lab tables and battle presentation. The DLL itself, its entry point
//! and its exports, is `disgaea1-pc-input`, which calls into `windows`.

pub mod admission;
#[cfg(any(test, all(target_os = "windows", target_arch = "x86")))]
mod battle;
#[cfg(any(test, all(target_os = "windows", target_arch = "x86")))]
mod geo;
#[cfg(any(test, all(target_os = "windows", target_arch = "x86")))]
mod modmenu;
#[cfg(any(test, all(target_os = "windows", target_arch = "x86")))]
mod settings;
#[cfg(any(test, all(target_os = "windows", target_arch = "x86")))]
mod shorten;
#[cfg(any(test, all(target_os = "windows", target_arch = "x86")))]
mod sound;
#[cfg(any(test, all(target_os = "windows", target_arch = "x86")))]
mod story;
#[cfg(any(test, all(target_os = "windows", target_arch = "x86")))]
mod walk;
#[cfg(all(target_os = "windows", target_arch = "x86"))]
#[expect(unsafe_code, reason = "narrow Win32 loader and game ABI boundary")]
pub mod windows;
