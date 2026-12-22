//! Two jobs.
//!
//! The application manifest: the MSVC linker embeds one naming Common Controls 6, as the
//! launcher's `build.rs` does, and the execution level `asInvoker`, so Windows never asks for
//! administrator rights for this program (`rust/SOURCES.md` § Disgaea 1 PC installer: the
//! captured "/MANIFESTUAC" page and the UAC "Installer detection technology" section, which
//! applies only to programs without a requested execution level).
//!
//! The payload: every file under the folder `DISGAEA_PC_MODS_PAYLOAD` names, embedded with its
//! path below that folder (backslashes) and its SHA-256, in byte order of the path.
//! `build-release.ps1` stages that folder from the launcher and DLL it has just built. The
//! folder must hold exactly the release's eight files (`src/release-paths.in`), or the build
//! fails. Without the variable the payload is empty and the program says that it is damaged.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs};

const PAYLOAD: &str = "DISGAEA_PC_MODS_PAYLOAD";
const RELEASE: [&str; 8] = include!("src/release-paths.in");

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=src/release-paths.in");
    println!("cargo::rerun-if-env-changed={PAYLOAD}");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo::rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo::rustc-link-arg-bins=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
        println!("cargo::rustc-link-arg-bins=/MANIFESTUAC:level='asInvoker' uiAccess='false'");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap_or_default());
    let mut code = String::from("static FILES: &[crate::PayloadFile] = &[\n");
    if let Some(root) = env::var_os(PAYLOAD).filter(|root| !root.is_empty()) {
        let root = PathBuf::from(root);
        println!("cargo::rerun-if-changed={}", root.display());
        let mut files = Vec::new();
        walk(&root, &root, &mut files);
        files.sort();
        let mut found: Vec<&str> = files
            .iter()
            .map(|(relative, _)| relative.as_str())
            .collect();
        let mut wanted = RELEASE.to_vec();
        found.sort_unstable();
        wanted.sort_unstable();
        if found != wanted {
            fail(&format!(
                "the folder holds {}, not the release's {}",
                found.join(", "),
                wanted.join(", ")
            ));
        }
        for (index, (relative, path)) in files.iter().enumerate() {
            println!("cargo::rerun-if-changed={}", path.display());
            let bytes = fs::read(path).unwrap_or_else(|e| fail(&format!("read {relative}: {e}")));
            let digest = sha256::sha256(&bytes)
                .iter()
                .fold(String::new(), |mut text, byte| {
                    let _infallible = write!(text, "{byte:02x}");
                    text
                });
            let copy = format!("payload-{index}");
            fs::write(out.join(&copy), &bytes)
                .unwrap_or_else(|e| fail(&format!("write {copy}: {e}")));
            let _infallible = writeln!(
                code,
                "    crate::PayloadFile {{ path: {relative:?}, sha256: {digest:?}, bytes: include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{copy}\")) }},"
            );
        }
    }
    code.push_str("];\n");
    fs::write(out.join("payload.rs"), code).unwrap_or_else(|e| fail(&format!("payload.rs: {e}")));
}

/// Every file below `folder`, as (its path below `root` with backslashes, its path).
fn walk(root: &Path, folder: &Path, files: &mut Vec<(String, PathBuf)>) {
    let entries =
        fs::read_dir(folder).unwrap_or_else(|e| fail(&format!("{}: {e}", folder.display())));
    for entry in entries {
        let path = entry
            .unwrap_or_else(|e| fail(&format!("{}: {e}", folder.display())))
            .path();
        if path.is_dir() {
            walk(root, &path, files);
        } else {
            let relative = path
                .strip_prefix(root)
                .unwrap_or_else(|_| fail("a payload file outside its folder"))
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("\\");
            files.push((relative, path));
        }
    }
}

fn fail(why: &str) -> ! {
    println!("cargo::error={PAYLOAD}: {why}");
    std::process::exit(1)
}
