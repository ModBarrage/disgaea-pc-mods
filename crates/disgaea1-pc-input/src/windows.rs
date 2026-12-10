//! The DLL's entry point and the four `XInput` exports, each a call into
//! `disgaea1-pc-input-core`.

use disgaea1_pc_input_core::windows::{self as core, DLL_PROCESS_ATTACH, Handle};
use std::ffi::c_void;

/// Admit the image while the loader initializes this static import, before
/// the game's entry point runs, publish it, and install what the launch asked
/// for ([`core::install`]). The loader runs this on the process's first
/// thread, the game's main thread.
#[unsafe(no_mangle)]
extern "system" fn DllMain(module: Handle, reason: u32, _reserved: *mut c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        core::own(module);
        match core::admit() {
            Ok(base) => {
                core::publish(base);
                core::note(format_args!("game build admitted; stock input"));
            }
            Err(reason) => core::note(format_args!("game build refused: {reason}; stock game")),
        }
        core::install();
    }
    1
}

#[unsafe(export_name = "XInputGetState")]
extern "system" fn xinput_get_state(user: u32, state: *mut c_void) -> u32 {
    // SAFETY: the game's call, its arguments passed on unchanged.
    unsafe { core::get_state(user, state) }
}

#[unsafe(export_name = "XInputSetState")]
extern "system" fn xinput_set_state(user: u32, vibration: *mut c_void) -> u32 {
    // SAFETY: the game's call, its arguments passed on unchanged.
    unsafe { core::set_state(user, vibration) }
}

#[unsafe(export_name = "XInputGetCapabilities")]
extern "system" fn xinput_get_capabilities(user: u32, flags: u32, caps: *mut c_void) -> u32 {
    // SAFETY: the game's call, its arguments passed on unchanged.
    unsafe { core::capabilities(user, flags, caps) }
}

#[unsafe(export_name = "XInputGetDSoundAudioDeviceGuids")]
extern "system" fn xinput_audio_guids(user: u32, render: *mut c_void, capture: *mut c_void) -> u32 {
    // SAFETY: the game's call, its arguments passed on unchanged.
    unsafe { core::audio_guids(user, render, capture) }
}
