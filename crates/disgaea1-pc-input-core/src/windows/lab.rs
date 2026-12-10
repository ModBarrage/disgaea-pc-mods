//! One opt-in call detour before the engine constructs either VM cache.

use super::{BASE, Redirect, read_copy, redirect_call, runtime, write_copy};
use std::path::Path;
use std::sync::atomic::Ordering;

const FLAG: &str = "--disgaea1-mods-tables";
/// The relative call after `mov ecx, context` in the one startup routine.
const CALL: usize = 0x8_afa3;
const INIT: usize = 0xc_0cf0;
const CONTEXT: usize = 0x31_b510;
const PACK: usize = 0x26_475c;
const SCENE_COUNT: usize = 0x31_fd34;
const SCRIPT_MEMBER: usize = 0x190;
const TALK_MEMBER: usize = 0xd_1df0;
pub(super) const EXE_HASH: [u8; 32] = [
    0x61, 0x32, 0x81, 0x36, 0xfe, 0x2b, 0x94, 0x7d, 0xf7, 0xe6, 0x97, 0x11, 0xd3, 0xeb, 0x33, 0x7e,
    0xa3, 0xa0, 0x3c, 0xa8, 0x88, 0xcf, 0x48, 0x75, 0xa9, 0x6f, 0x52, 0x31, 0xa6, 0x42, 0x97, 0xd1,
];

pub(super) fn requested() -> bool {
    std::env::args_os().skip(1).any(|arg| arg == FLAG)
}

/// Set this one call aside for lab use before the game can execute it.
/// File reads wait for the call, outside the loader lock.
pub(super) fn install(base: usize) -> Result<(), &'static str> {
    let call = base + CALL;
    let mut load_context = [0; 5];
    let mut expected = [0xb9, 0, 0, 0, 0];
    expected[1..].copy_from_slice(&(base + CONTEXT).to_le_bytes());
    if !read_copy(call - 5, &mut load_context) || load_context != expected {
        return Err("unexpected VM startup call");
    }
    match redirect_call(call, base + INIT, (initialize_vm as *const ()).addr()) {
        Ok(()) => Ok(()),
        Err(Redirect::Unexpected) => Err("unexpected VM startup call"),
        Err(Redirect::Protect) => Err("cannot make VM startup call writable"),
        Err(Redirect::Write) => Err("could not install the VM startup call"),
    }
}

extern "thiscall" fn initialize_vm(context: usize) -> usize {
    let base = BASE.load(Ordering::Acquire);
    let result = bind(base, context);
    // SAFETY: install checked the stock call target and the caller's ECX.
    // This is the same x86 thiscall with the same context and no stack arguments.
    let original: unsafe extern "thiscall" fn(usize) -> usize =
        unsafe { std::mem::transmute(base + INIT) };
    // SAFETY: the original startup call receives either the unchanged stock
    // context or the same context with two checked, retained source buffers.
    let returned = unsafe { original(context) };
    if let Some(runtime) = runtime() {
        match result {
            Ok(()) => runtime.log(format_args!("lab tables bound")),
            Err(error) => runtime.log(format_args!("lab refused: {error}")),
        }
    }
    returned
}

fn bind(base: usize, context: usize) -> Result<(), String> {
    let mut args = std::env::args_os().skip(1).skip_while(|arg| arg != FLAG);
    let (Some(_), Some(talk), Some(script), None) =
        (args.next(), args.next(), args.next(), args.next())
    else {
        return Err("expected both table paths".into());
    };
    let exe = std::env::current_exe().and_then(std::fs::read);
    if !exe.is_ok_and(|bytes| sha256::sha256(&bytes) == EXE_HASH) {
        return Err("unexpected executable SHA-256".into());
    }
    let talk = load(Path::new(&talk), "talk")?;
    let script = load(Path::new(&script), "script")?;
    let stock = stock_sources(base, context)?;
    let replacement = source_pair(script.as_ptr().addr(), talk.as_ptr().addr());
    match replace_sources(&stock, &replacement, |bytes| write_copy(context + 8, bytes)) {
        Ok(()) => {}
        Err(WriteFailure::Restored) => {
            return Err("could not write both VM sources".into());
        }
        Err(WriteFailure::Unrestored) => std::process::abort(),
    }
    // The game's directory and code pointers borrow these tables until exit.
    Box::leak(script);
    Box::leak(talk);
    Ok(())
}

fn load(path: &Path, format: &str) -> Result<Box<[u8]>, String> {
    if !path.is_absolute() {
        return Err(format!("{format} requires an absolute Windows path"));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {format}: {e}"))?;
    disgaea1_script_core::File::parse(&bytes, format)
        .map_err(|e| format!("invalid {format}: {e}"))?;
    Ok(bytes.into_boxed_slice())
}

fn stock_sources(base: usize, context: usize) -> Result<[u8; 8], &'static str> {
    let mut bytes = [0; 0x4ac];
    if context != base + CONTEXT || !read_copy(context, &mut bytes) {
        return Err("unrecognized VM context");
    }
    if !context_pristine(&bytes) {
        return Err("VM context is already initialized or active");
    }
    if super::read_word(base + SCENE_COUNT) != Some(0) {
        return Err("scene tasks are active");
    }
    let pack = super::read_word(base + PACK)
        .filter(|&pack| pack != 0)
        .ok_or("START.DAT pack is missing")?;
    let script = pack
        .checked_add(SCRIPT_MEMBER)
        .ok_or("invalid START.DAT address")?;
    let talk = pack
        .checked_add(TALK_MEMBER)
        .ok_or("invalid START.DAT address")?;
    let expected = source_pair(script, talk);
    if bytes[8..16] != expected
        || super::read_word(pack + 4) != Some(SCRIPT_MEMBER)
        || super::read_word(pack + 8) != Some(TALK_MEMBER)
        || super::read_word(script) != Some(3821)
        || super::read_word(talk) != Some(1520)
        || super::read_word(talk + 4) != Some(1520)
    {
        return Err("VM sources do not match the stock START.DAT members");
    }
    Ok(expected)
}

fn context_pristine(bytes: &[u8; 0x4ac]) -> bool {
    // SCRIPT and TALK caches, the selector and TALK PC, and all 256
    // scene-task slots are empty before initialization.
    [0x24..0x40, 0x50..0x54, 0x5c..0x64, 0xac..0x4ac]
        .into_iter()
        .all(|region| bytes[region].iter().all(|&byte| byte == 0))
}

fn source_pair(script: usize, talk: usize) -> [u8; 8] {
    let mut pair = [0; 8];
    pair[..4].copy_from_slice(&script.to_le_bytes());
    pair[4..].copy_from_slice(&talk.to_le_bytes());
    pair
}

#[derive(Debug, PartialEq, Eq)]
enum WriteFailure {
    Restored,
    Unrestored,
}

/// The writer accepts a pair only after a complete write and readback.
fn replace_sources(
    stock: &[u8; 8],
    replacement: &[u8; 8],
    mut write: impl FnMut(&[u8; 8]) -> bool,
) -> Result<(), WriteFailure> {
    if write(replacement) {
        Ok(())
    } else if write(stock) {
        Err(WriteFailure::Restored)
    } else {
        Err(WriteFailure::Unrestored)
    }
}

#[cfg(test)]
mod tests {
    use super::{WriteFailure, context_pristine, replace_sources, source_pair};

    #[test]
    fn only_a_pristine_context_accepts_the_script_then_talk_pair() {
        let mut context = [0; 0x4ac];
        let pair = source_pair(0x1234_5678, 0x9abc_def0);
        assert_eq!(pair, [0x78, 0x56, 0x34, 0x12, 0xf0, 0xde, 0xbc, 0x9a]);
        context[8..16].copy_from_slice(&pair);
        assert!(context_pristine(&context));
        for field in [0x24, 0x34, 0x3c, 0x50, 0x5c, 0x60, 0xac, 0x4a8] {
            context[field] = 1;
            assert!(!context_pristine(&context), "{field:#x}");
            context[field] = 0;
        }
    }

    #[test]
    fn a_partial_write_requires_verified_restoration_of_the_pair() {
        let stock = [1; 8];
        let replacement = [2; 8];
        for restored in [true, false] {
            let mut memory = stock;
            let result = replace_sources(&stock, &replacement, |bytes| {
                if bytes == &replacement {
                    memory[..4].copy_from_slice(&bytes[..4]);
                    return false;
                }
                assert_eq!(bytes, &stock);
                if restored {
                    memory = *bytes;
                }
                restored
            });
            if restored {
                assert_eq!(result, Err(WriteFailure::Restored));
                assert_eq!(memory, stock);
            } else {
                assert_eq!(result, Err(WriteFailure::Unrestored));
                assert_ne!(memory, stock);
            }
        }
    }
}
