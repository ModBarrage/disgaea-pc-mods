//! Visual styles for the window: the MSVC linker embeds an application manifest naming
//! Common Controls 6 (`rust/SOURCES.md` § Disgaea 1 PC launcher, from the captured
//! "Enabling Visual Styles" page and the linker's /MANIFEST and /MANIFESTDEPENDENCY pages).

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo::rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo::rustc-link-arg-bins=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }
}
