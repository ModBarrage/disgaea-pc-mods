//! The Win32 calls Setup makes that the launcher does not: COM for the folder dialog and the
//! shortcuts, the registry read, the known folders and dropping queued input. Declarations are transcribed from the
//! Windows SDK 10.0.22621.0 headers and the Microsoft Learn pages pinned in `rust/SOURCES.md`
//! (section "Disgaea 1 PC installer"). Every `unsafe` block of Setup is in this module or the
//! launcher's `windows::raw`. Nothing here writes the registry, opens the network or asks for
//! elevation.

use std::ffi::c_void;
use std::io;
use std::ptr::{NonNull, null_mut};

type Handle = *mut c_void;

/// guiddef.h `_GUID`.
#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

/// `knownfolders.h` `FOLDERID_Desktop`.
const FOLDERID_DESKTOP: Guid = Guid {
    data1: 0xb4bf_cc3a,
    data2: 0xdb2c,
    data3: 0x424c,
    data4: [0xb0, 0x29, 0x7f, 0xe9, 0x9a, 0x87, 0xc6, 0x41],
};
/// `knownfolders.h` `FOLDERID_Programs`.
const FOLDERID_PROGRAMS: Guid = Guid {
    data1: 0xa77f_5d77,
    data2: 0x2e2b,
    data3: 0x44c3,
    data4: [0xa6, 0xa2, 0xab, 0xa6, 0x01, 0x05, 0x4a, 0x51],
};
/// `knownfolders.h` `FOLDERID_LocalAppData`.
const FOLDERID_LOCAL_APP_DATA: Guid = Guid {
    data1: 0xf1b3_2785,
    data2: 0x6fba,
    data3: 0x4fcf,
    data4: [0x9d, 0x55, 0x7b, 0x8e, 0x7f, 0x15, 0x70, 0x91],
};
/// `knownfolders.h` `FOLDERID_SystemX86`.
const FOLDERID_SYSTEM_X86: Guid = Guid {
    data1: 0xd652_31b0,
    data2: 0xb2f1,
    data3: 0x4857,
    data4: [0xa4, 0xce, 0xa8, 0xe7, 0xc6, 0xea, 0x7d, 0x27],
};
/// `shobjidl_core.h` `CLSID_FileOpenDialog`, {DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}.
const CLSID_FILE_OPEN_DIALOG: Guid = Guid {
    data1: 0xdc1c_5a9c,
    data2: 0xe88a,
    data3: 0x4dde,
    data4: [0xa5, 0xa1, 0x60, 0xf8, 0x2a, 0x20, 0xae, 0xf7],
};
/// `shobjidl_core.h` `IFileOpenDialog`, {d57c7288-d4ad-4768-be02-9d969532d960}.
const IID_FILE_OPEN_DIALOG: Guid = Guid {
    data1: 0xd57c_7288,
    data2: 0xd4ad,
    data3: 0x4768,
    data4: [0xbe, 0x02, 0x9d, 0x96, 0x95, 0x32, 0xd9, 0x60],
};
/// `shobjidl_core.h` `IShellItem`, {43826d1e-e718-42ee-bc55-a1e261c37bfe}.
const IID_SHELL_ITEM: Guid = Guid {
    data1: 0x4382_6d1e,
    data2: 0xe718,
    data3: 0x42ee,
    data4: [0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe],
};
/// `shobjidl_core.h` `CLSID_ShellLink`, {00021401-0000-0000-C000-000000000046}.
const CLSID_SHELL_LINK: Guid = Guid {
    data1: 0x0002_1401,
    data2: 0,
    data3: 0,
    data4: [0xc0, 0, 0, 0, 0, 0, 0, 0x46],
};
/// `shobjidl_core.h` `IShellLinkW`, {000214F9-0000-0000-C000-000000000046}.
const IID_SHELL_LINK_W: Guid = Guid {
    data1: 0x0002_14f9,
    data2: 0,
    data3: 0,
    data4: [0xc0, 0, 0, 0, 0, 0, 0, 0x46],
};
/// `objidl.h` `IPersistFile`, {0000010b-0000-0000-C000-000000000046}.
const IID_PERSIST_FILE: Guid = Guid {
    data1: 0x0000_010b,
    data2: 0,
    data3: 0,
    data4: [0xc0, 0, 0, 0, 0, 0, 0, 0x46],
};

const S_OK: i32 = 0;
/// objbase.h.
const COINIT_APARTMENTTHREADED: u32 = 0x2;
/// objbase.h.
const COINIT_DISABLE_OLE1DDE: u32 = 0x4;
/// wtypesbase.h.
const CLSCTX_INPROC_SERVER: u32 = 0x1;
/// coml2api.h.
const STGM_READ: u32 = 0;
/// `shobjidl_core.h` `_FILEOPENDIALOGOPTIONS`.
const FOS_NOCHANGEDIR: u32 = 0x8;
const FOS_PICKFOLDERS: u32 = 0x20;
const FOS_FORCEFILESYSTEM: u32 = 0x40;
const FOS_PATHMUSTEXIST: u32 = 0x800;
/// `shobjidl_core.h` `SIGDN_FILESYSPATH`.
const SIGDN_FILESYSPATH: i32 = 0x8005_8000_u32.cast_signed();
/// `shobjidl_core.h` `SLGP_RAWPATH`.
const SLGP_RAWPATH: u32 = 0x4;
/// `winreg.h` `RRF_RT_REG_SZ`.
const RRF_RT_REG_SZ: u32 = 0x2;
/// `winerror.h` `ERROR_SUCCESS`.
const ERROR_SUCCESS: i32 = 0;
/// `HRESULT_FROM_WIN32(ERROR_CANCELLED)`: `winerror.h` `ERROR_CANCELLED` is 1223.
const CANCELLED: i32 = 0x8007_04c7_u32.cast_signed();
/// `winerror.h` `FACILITY_WIN32`, as `HRESULT_FACILITY` reads it.
const FACILITY_WIN32: u32 = 7;
/// `winuser.h` `PM_REMOVE`.
const PM_REMOVE: u32 = 0x0001;
/// `winuser.h` `WM_KEYFIRST`, `WM_KEYLAST` (Windows XP and later), `WM_MOUSEFIRST` and
/// `WM_MOUSELAST` (Windows Vista and later).
const WM_KEYFIRST: u32 = 0x0100;
const WM_KEYLAST: u32 = 0x0109;
const WM_MOUSEFIRST: u32 = 0x0200;
const WM_MOUSELAST: u32 = 0x020e;
/// More than `MAX_PATH`: the longest target [`shortcut_target`] reads.
const PATH_UNITS: usize = 1024;

fn hkey_current_user() -> Handle {
    // winreg.h: `#define HKEY_CURRENT_USER (( HKEY ) (ULONG_PTR)((LONG)0x80000001) )`.
    (0x8000_0001_u32.cast_signed() as isize) as Handle
}

fn hkey_local_machine() -> Handle {
    // winreg.h: `#define HKEY_LOCAL_MACHINE (( HKEY ) (ULONG_PTR)((LONG)0x80000002) )`.
    (0x8000_0002_u32.cast_signed() as isize) as Handle
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
    fn CoUninitialize();
    fn CoCreateInstance(
        class: *const Guid,
        outer: Handle,
        context: u32,
        interface: *const Guid,
        object: *mut Handle,
    ) -> i32;
    fn CoTaskMemFree(memory: *mut c_void);
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: Handle, path: *mut *mut u16)
    -> i32;
    fn SHCreateItemFromParsingName(
        path: *const u16,
        bind: Handle,
        interface: *const Guid,
        object: *mut Handle,
    ) -> i32;
}

/// `winuser.h` `POINT`.
#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

/// `winuser.h` `MSG` (without the `_MAC`-only field).
#[repr(C)]
struct Msg {
    hwnd: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    pt: Point,
}

/// `windef.h` `RECT`.
#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn PeekMessageW(msg: *mut Msg, hwnd: Handle, min: u32, max: u32, remove: u32) -> i32;
    fn MoveWindow(hwnd: Handle, x: i32, y: i32, width: i32, height: i32, repaint: i32) -> i32;
    fn GetClientRect(hwnd: Handle, rect: *mut Rect) -> i32;
    fn GetWindowRect(hwnd: Handle, rect: *mut Rect) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(
        key: Handle,
        subkey: *const u16,
        value: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut c_void,
        size: *mut u32,
    ) -> i32;
}

/// UTF-16 with a terminating NUL.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// The text of a NUL-terminated UTF-16 string.
///
/// # Safety
/// `text` is null or points at a NUL-terminated string.
unsafe fn from_wide(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }
    let mut length = 0;
    // SAFETY: the caller's promise; the loop stops at the NUL.
    while unsafe { *text.add(length) } != 0 {
        length += 1;
    }
    // SAFETY: `length` units precede the NUL just found.
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, length) })
}

/// A failed call's HRESULT as an error for the player: a Win32 code (`HRESULT_FROM_WIN32`)
/// carries Windows' own words for it; any other has none to give. Each call site names its
/// call for the reader.
fn failed(_call: &str, result: i32) -> io::Error {
    let result = result.cast_unsigned();
    if (result >> 16) & 0x1fff == FACILITY_WIN32 {
        io::Error::from_raw_os_error((result & 0xffff).cast_signed())
    } else {
        io::Error::other("")
    }
}

/// Move and size a child window, in its parent's client pixels; its tab place stays.
pub(crate) fn place_control(hwnd: Handle, (x, y, width, height): (i32, i32, i32, i32)) {
    // SAFETY: a window of this thread.
    let _placed = unsafe { MoveWindow(hwnd, x, y, width, height, 1) };
}

/// Make a top-level window's client area `height` pixels high, keeping its top-left corner
/// and its width; nothing happens when it already is.
pub(crate) fn set_client_height(hwnd: Handle, height: i32) {
    let empty = || Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let (mut window, mut client) = (empty(), empty());
    // SAFETY: a window of this thread and two writable RECTs.
    let read = unsafe {
        GetWindowRect(hwnd, &raw mut window) != 0 && GetClientRect(hwnd, &raw mut client) != 0
    };
    let now = client.bottom - client.top;
    if !read || now == height {
        return;
    }
    let outer = window.bottom - window.top - now + height;
    // SAFETY: as above; the corner and width are the window's own.
    let _sized = unsafe {
        MoveWindow(
            hwnd,
            window.left,
            window.top,
            window.right - window.left,
            outer,
            1,
        )
    };
}

/// Throw away the keys and clicks queued for this thread's windows.
pub(crate) fn drop_queued_input() {
    let mut msg = Msg {
        hwnd: null_mut(),
        message: 0,
        wparam: 0,
        lparam: 0,
        time: 0,
        pt: Point { x: 0, y: 0 },
    };
    for (min, max) in [(WM_KEYFIRST, WM_KEYLAST), (WM_MOUSEFIRST, WM_MOUSELAST)] {
        // SAFETY: a writable MSG; every window of this thread; each call removes one message.
        while unsafe { PeekMessageW(&raw mut msg, null_mut(), min, max, PM_REMOVE) } != 0 {}
    }
}

fn check(what: &str, result: i32) -> io::Result<()> {
    if result < 0 {
        Err(failed(what, result))
    } else {
        Ok(())
    }
}

/// COM for this thread, single-threaded as the shell's dialogs require, until it drops.
#[derive(Debug)]
pub(crate) struct Apartment(bool);

impl Apartment {
    /// Join a single-threaded apartment.
    pub(crate) fn new() -> Self {
        // SAFETY: the reserved argument is null; the flags are documented values.
        let result = unsafe {
            CoInitializeEx(
                null_mut(),
                COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
            )
        };
        // S_OK and S_FALSE both need a matching CoUninitialize; a failure needs none.
        Self(result >= 0)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: matches the successful CoInitializeEx on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// One owned COM interface pointer, released when it drops.
struct Com(NonNull<c_void>);

type Release = unsafe extern "system" fn(Handle) -> u32;
type QueryInterface = unsafe extern "system" fn(Handle, *const Guid, *mut Handle) -> i32;

impl Com {
    fn out(what: &str, create: impl FnOnce(*mut Handle) -> i32) -> io::Result<Self> {
        let mut object = null_mut();
        check(what, create(&raw mut object))?;
        NonNull::new(object)
            .map(Self)
            .ok_or_else(|| io::Error::other(format!("{what}: no interface")))
    }

    fn create(class: &Guid, interface: &Guid, what: &str) -> io::Result<Self> {
        Self::out(what, |object| {
            // SAFETY: GUIDs and the out pointer are valid for the call.
            unsafe { CoCreateInstance(class, null_mut(), CLSCTX_INPROC_SERVER, interface, object) }
        })
    }

    fn ptr(&self) -> Handle {
        self.0.as_ptr()
    }

    /// The function in vtable slot `slot`.
    ///
    /// # Safety
    /// The object implements an interface whose vtable has a function of type `F` there.
    unsafe fn method<F: Copy>(&self, slot: usize) -> F {
        // SAFETY: a live COM object's first field is its vtable pointer; the slot is the
        // caller's promise.
        unsafe { (*self.ptr().cast::<*const F>()).add(slot).read() }
    }

    fn query(&self, interface: &Guid, what: &str) -> io::Result<Self> {
        Self::out(what, |object| {
            // SAFETY: slot 0 of every interface is IUnknown::QueryInterface.
            unsafe { self.method::<QueryInterface>(0)(self.ptr(), interface, object) }
        })
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: slot 2 of every interface is IUnknown::Release; the reference is ours.
        unsafe { self.method::<Release>(2)(self.ptr()) };
    }
}

/// A folder Windows names (`Known` in the library).
#[derive(Debug, Clone, Copy)]
pub(crate) enum Folder {
    Desktop,
    Programs,
    LocalAppData,
    SystemX86,
}

/// The path of a known folder.
///
/// # Errors
/// The shell did not return it.
pub(crate) fn known_folder(folder: Folder) -> io::Result<String> {
    let id = match folder {
        Folder::Desktop => &FOLDERID_DESKTOP,
        Folder::Programs => &FOLDERID_PROGRAMS,
        Folder::LocalAppData => &FOLDERID_LOCAL_APP_DATA,
        Folder::SystemX86 => &FOLDERID_SYSTEM_X86,
    };
    let mut path: *mut u16 = null_mut();
    // SAFETY: the GUID and the out pointer are valid; flag 0 is KF_FLAG_DEFAULT.
    let result = unsafe { SHGetKnownFolderPath(id, 0, null_mut(), &raw mut path) };
    // SAFETY: on S_OK the path is a NUL-terminated string the shell allocated.
    let text = (result == S_OK).then(|| unsafe { from_wide(path) });
    // SAFETY: the caller frees the path, even on failure; null is allowed.
    unsafe { CoTaskMemFree(path.cast()) };
    text.ok_or_else(|| failed("SHGetKnownFolderPath", result))
}

/// A `REG_SZ` value, `None` when the key or value is absent or not `REG_SZ`. Read only.
pub(crate) fn registry_text(local_machine: bool, key: &str, value: &str) -> Option<String> {
    let hive = if local_machine {
        hkey_local_machine()
    } else {
        hkey_current_user()
    };
    let (key, value) = (wide(key), wide(value));
    for _ in 0..4 {
        let mut size = 0u32;
        // SAFETY: a predefined key; NUL-terminated strings; a null buffer asks for the size.
        let result = unsafe {
            RegGetValueW(
                hive,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                null_mut(),
                &raw mut size,
            )
        };
        if result != ERROR_SUCCESS {
            return None;
        }
        let mut buffer = vec![0u16; usize::try_from(size).ok()?.div_ceil(2) + 1];
        let mut filled = u32::try_from(buffer.len() * 2).ok()?;
        // SAFETY: the buffer is writable for `filled` bytes.
        let result = unsafe {
            RegGetValueW(
                hive,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                buffer.as_mut_ptr().cast(),
                &raw mut filled,
            )
        };
        if result == ERROR_SUCCESS {
            let units = usize::try_from(filled).ok()? / 2;
            let end = buffer[..units.min(buffer.len())]
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(units.min(buffer.len()));
            return Some(String::from_utf16_lossy(&buffer[..end]));
        }
        // ERROR_MORE_DATA: the value grew between the calls; ask again.
    }
    None
}

/// The folder dialog over `owner`, opened at `start` when it names a folder. The chosen
/// folder, `None` when the player cancelled.
///
/// # Errors
/// The dialog could not be shown or its answer read.
pub(crate) fn pick_folder(owner: Handle, title: &str, start: &str) -> io::Result<Option<String>> {
    type GetOptions = unsafe extern "system" fn(Handle, *mut u32) -> i32;
    type SetOptions = unsafe extern "system" fn(Handle, u32) -> i32;
    type SetTitle = unsafe extern "system" fn(Handle, *const u16) -> i32;
    type SetFolder = unsafe extern "system" fn(Handle, Handle) -> i32;
    type Show = unsafe extern "system" fn(Handle, Handle) -> i32;
    type GetResult = unsafe extern "system" fn(Handle, *mut Handle) -> i32;
    type GetDisplayName = unsafe extern "system" fn(Handle, i32, *mut *mut u16) -> i32;
    let dialog = Com::create(
        &CLSID_FILE_OPEN_DIALOG,
        &IID_FILE_OPEN_DIALOG,
        "CoCreateInstance(FileOpenDialog)",
    )?;
    let mut options = 0u32;
    // SAFETY: IFileDialog slot 10 is GetOptions, slot 9 SetOptions (shobjidl_core.h).
    check("GetOptions", unsafe {
        dialog.method::<GetOptions>(10)(dialog.ptr(), &raw mut options)
    })?;
    let options =
        options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR;
    // SAFETY: as above.
    check("SetOptions", unsafe {
        dialog.method::<SetOptions>(9)(dialog.ptr(), options)
    })?;
    let title = wide(title);
    // SAFETY: IFileDialog slot 17 is SetTitle; the string outlives the call.
    check("SetTitle", unsafe {
        dialog.method::<SetTitle>(17)(dialog.ptr(), title.as_ptr())
    })?;
    if !start.trim().is_empty() && std::path::Path::new(start.trim()).is_dir() {
        let path = wide(start.trim());
        // A folder the shell cannot parse only means the dialog opens where it last was.
        if let Ok(item) = Com::out("SHCreateItemFromParsingName", |object| {
            // SAFETY: a NUL-terminated path, no bind context, a valid IID and out pointer.
            unsafe {
                SHCreateItemFromParsingName(path.as_ptr(), null_mut(), &IID_SHELL_ITEM, object)
            }
        }) {
            // SAFETY: IFileDialog slot 12 is SetFolder; the item is live for the call.
            let _set = unsafe { dialog.method::<SetFolder>(12)(dialog.ptr(), item.ptr()) };
        }
    }
    // SAFETY: IModalWindow slot 3 is Show; the owner is this thread's window.
    let shown = unsafe { dialog.method::<Show>(3)(dialog.ptr(), owner) };
    if shown == CANCELLED {
        return Ok(None);
    }
    check("Show", shown)?;
    // SAFETY: IFileDialog slot 20 is GetResult.
    let item = Com::out("GetResult", |object| unsafe {
        dialog.method::<GetResult>(20)(dialog.ptr(), object)
    })?;
    let mut name: *mut u16 = null_mut();
    // SAFETY: IShellItem slot 5 is GetDisplayName; the shell allocates the name.
    let result =
        unsafe { item.method::<GetDisplayName>(5)(item.ptr(), SIGDN_FILESYSPATH, &raw mut name) };
    // SAFETY: on success a NUL-terminated string the shell allocated.
    let text = (result >= 0).then(|| unsafe { from_wide(name) });
    // SAFETY: the caller frees the name; null is allowed.
    unsafe { CoTaskMemFree(name.cast()) };
    text.map(Some)
        .ok_or_else(|| failed("GetDisplayName", result))
}

/// The raw target path of an existing shortcut file; empty when it stores none.
///
/// # Errors
/// The shortcut could not be loaded.
pub(crate) fn shortcut_target(link: &str) -> io::Result<String> {
    type Load = unsafe extern "system" fn(Handle, *const u16, u32) -> i32;
    type GetPath = unsafe extern "system" fn(Handle, *mut u16, i32, Handle, u32) -> i32;
    let shell_link = Com::create(
        &CLSID_SHELL_LINK,
        &IID_SHELL_LINK_W,
        "CoCreateInstance(ShellLink)",
    )?;
    let file = shell_link.query(&IID_PERSIST_FILE, "QueryInterface(IPersistFile)")?;
    let path = wide(link);
    // SAFETY: IPersistFile slot 5 is Load; the path outlives the call.
    check("Load", unsafe {
        file.method::<Load>(5)(file.ptr(), path.as_ptr(), STGM_READ)
    })?;
    let mut buffer = vec![0u16; PATH_UNITS];
    let units = i32::try_from(buffer.len()).unwrap_or(i32::MAX);
    // SAFETY: IShellLinkW slot 3 is GetPath; the buffer holds `units` units; no find data.
    let result = unsafe {
        shell_link.method::<GetPath>(3)(
            shell_link.ptr(),
            buffer.as_mut_ptr(),
            units,
            null_mut(),
            SLGP_RAWPATH,
        )
    };
    check("GetPath", result)?;
    // S_FALSE leaves no path; the buffer is then not written, so it stays empty.
    let end = buffer.iter().position(|&unit| unit == 0).unwrap_or(0);
    Ok(String::from_utf16_lossy(&buffer[..end]))
}

/// What a shortcut holds.
pub(crate) struct Link<'a> {
    pub(crate) file: &'a str,
    pub(crate) target: &'a str,
    pub(crate) folder: &'a str,
    pub(crate) icon: &'a str,
    pub(crate) description: &'a str,
}

/// Create or replace a shortcut file.
///
/// # Errors
/// A shell call failed.
pub(crate) fn write_shortcut(link: &Link<'_>) -> io::Result<()> {
    type SetText = unsafe extern "system" fn(Handle, *const u16) -> i32;
    type SetIconLocation = unsafe extern "system" fn(Handle, *const u16, i32) -> i32;
    type Save = unsafe extern "system" fn(Handle, *const u16, i32) -> i32;
    let shell_link = Com::create(
        &CLSID_SHELL_LINK,
        &IID_SHELL_LINK_W,
        "CoCreateInstance(ShellLink)",
    )?;
    // IShellLinkW slots: 20 SetPath, 9 SetWorkingDirectory, 7 SetDescription (shobjidl_core.h).
    for (slot, what, text) in [
        (20, "SetPath", link.target),
        (9, "SetWorkingDirectory", link.folder),
        (7, "SetDescription", link.description),
    ] {
        let text = wide(text);
        // SAFETY: each slot takes the object and one NUL-terminated string that outlives it.
        check(what, unsafe {
            shell_link.method::<SetText>(slot)(shell_link.ptr(), text.as_ptr())
        })?;
    }
    let icon = wide(link.icon);
    // SAFETY: IShellLinkW slot 17 is SetIconLocation; the path outlives the call.
    check("SetIconLocation", unsafe {
        shell_link.method::<SetIconLocation>(17)(shell_link.ptr(), icon.as_ptr(), 0)
    })?;
    let file = shell_link.query(&IID_PERSIST_FILE, "QueryInterface(IPersistFile)")?;
    let path = wide(link.file);
    // SAFETY: IPersistFile slot 6 is Save; TRUE makes the file the object's current file.
    check("Save", unsafe {
        file.method::<Save>(6)(file.ptr(), path.as_ptr(), 1)
    })
}
