//! Proxy `XINPUT9_1_0.dll` for the 32-bit Steam build of Disgaea 1 PC: the
//! mod list, the lab tables and Geo speed. This crate is the DLL's entry
//! point and its four exports; the logic is `disgaea1-pc-input-core`.

#[cfg(all(target_os = "windows", target_arch = "x86"))]
#[expect(
    unsafe_code,
    reason = "the DLL entry point and the XInput exports are unmangled symbols"
)]
mod windows;
