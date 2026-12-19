//! A3: the native calls the launcher declares, read from its source (with the window helpers
//! Setup shares: a text field, window text, text measuring and painting). No network, no other
//! process's memory, no elevation; `unsafe` and `extern` only in `src/windows/raw.rs`.

use std::collections::BTreeSet;
use std::path::Path;

const ALLOWED: &[&str] = &[
    "AdjustWindowRectExForDpi",
    "CloseHandle",
    "CoTaskMemFree",
    "CreateFontIndirectW",
    "CreateProcessW",
    "CreateToolhelp32Snapshot",
    "CreateWindowExW",
    "DefWindowProcW",
    "DeleteObject",
    "DestroyWindow",
    "DispatchMessageW",
    "DrawTextW",
    "EnableWindow",
    "GetDC",
    "GetDpiForSystem",
    "GetFocus",
    "GetMessageW",
    "GetModuleHandleW",
    "GetSystemMetrics",
    "GetWindowTextLengthW",
    "GetWindowTextW",
    "InitCommonControls",
    "IsDialogMessageW",
    "LoadCursorW",
    "MessageBoxW",
    "Process32FirstW",
    "Process32NextW",
    "RedrawWindow",
    "RegisterClassExW",
    "ReleaseDC",
    "SHGetKnownFolderPath",
    "SelectObject",
    "SendMessageW",
    "SetFocus",
    "SetProcessDpiAwarenessContext",
    "SetWindowTextW",
    "ShowWindow",
    "SystemParametersInfoForDpi",
    "TerminateProcess",
    "TranslateMessage",
    "WaitForSingleObject",
];

const FORBIDDEN: &[&str] = &[
    "ReadProcessMemory",
    "WriteProcessMemory",
    "OpenProcess",
    "VirtualAllocEx",
    "VirtualProtectEx",
    "CreateRemoteThread",
    "NtReadVirtualMemory",
    "socket",
    "connect",
    "WSAStartup",
    "getaddrinfo",
    "InternetOpenW",
    "WinHttpOpen",
    "URLDownloadToFileW",
    "ShellExecuteW",
    "ShellExecuteExW",
    "AdjustTokenPrivileges",
    "OpenProcessToken",
    "CreateProcessAsUserW",
    "DebugActiveProcess",
    "SetWindowsHookExW",
    "DeleteFileW",
];

fn sources(folder: &Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push((
                path.display().to_string(),
                std::fs::read_to_string(&path).unwrap(),
            ));
        }
    }
}

#[test]
fn a3_extern_census() {
    let mut files = Vec::new();
    sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let mut declared = BTreeSet::new();
    let mut libraries = BTreeSet::new();
    for (path, text) in &files {
        let raw = path.ends_with("windows/raw.rs") || path.ends_with("windows\\raw.rs");
        let mut inside = false;
        for line in text.lines().map(str::trim) {
            if line.starts_with("#[link(name = ") {
                libraries.insert(
                    line.trim_start_matches("#[link(name = \"")
                        .trim_end_matches("\")]")
                        .to_owned(),
                );
            }
            if line.starts_with("unsafe extern \"system\" {")
                || line.starts_with("extern \"system\" {")
            {
                assert!(raw, "{path}: an extern block outside raw.rs");
                inside = true;
            } else if inside && line == "}" {
                inside = false;
            } else if inside && let Some(rest) = line.strip_prefix("fn ") {
                declared.insert(rest.split('(').next().unwrap().to_owned());
            }
            if !raw {
                assert!(
                    !line.contains("unsafe ") && !line.contains("unsafe{"),
                    "{path}: unsafe outside raw.rs: {line}"
                );
            }
        }
    }
    let allowed: BTreeSet<String> = ALLOWED.iter().map(|n| (*n).to_owned()).collect();
    assert_eq!(declared, allowed);
    for name in FORBIDDEN.iter().copied() {
        assert!(!declared.contains(name), "{name}");
        for (path, text) in &files {
            assert!(!text.contains(&format!("{name}(")), "{path} calls {name}");
        }
    }
    assert_eq!(
        libraries,
        [
            "comctl32", "gdi32", "kernel32", "ole32", "shell32", "user32"
        ]
        .map(String::from)
        .into()
    );
    let all: String = files.iter().map(|(_, text)| text.as_str()).collect();
    for module in [
        "std::net",
        "std::os::windows::process",
        "remove_file",
        "remove_dir",
    ] {
        assert!(!all.contains(module), "{module}");
    }
}
