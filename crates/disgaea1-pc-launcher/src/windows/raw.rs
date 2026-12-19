//! Win32 declarations and their safe wrappers, transcribed from the Windows SDK 10.0.19041.0
//! headers and the Microsoft Learn pages pinned in `rust/SOURCES.md` (section "Disgaea 1 PC
//! launcher"). Every `unsafe` block and every handle of the launcher is in this module. No call
//! here reads or writes another process's memory, opens the network, or asks for elevation.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::io;
use std::ptr::{null, null_mut};

type Handle = *mut c_void;

/// winuser.h `tagWNDCLASSEXW`.
#[repr(C)]
struct WndClassExW {
    size: u32,
    style: u32,
    wnd_proc: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
    cls_extra: i32,
    wnd_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu_name: *const u16,
    class_name: *const u16,
    icon_small: Handle,
}

/// windef.h `tagPOINT`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {
    x: i32,
    y: i32,
}

/// windef.h `tagRECT`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

/// winuser.h `tagMSG`.
#[repr(C)]
struct Msg {
    hwnd: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    pt: Point,
}

/// wingdi.h `tagLOGFONTW`.
#[repr(C)]
#[derive(Clone, Copy)]
struct LogFontW {
    height: i32,
    width: i32,
    escapement: i32,
    orientation: i32,
    weight: i32,
    italic: u8,
    underline: u8,
    strike_out: u8,
    char_set: u8,
    out_precision: u8,
    clip_precision: u8,
    quality: u8,
    pitch_and_family: u8,
    face_name: [u16; 32],
}

/// winuser.h `tagNONCLIENTMETRICSW`.
#[repr(C)]
struct NonClientMetricsW {
    size: u32,
    border_width: i32,
    scroll_width: i32,
    scroll_height: i32,
    caption_width: i32,
    caption_height: i32,
    caption_font: LogFontW,
    small_caption_width: i32,
    small_caption_height: i32,
    small_caption_font: LogFontW,
    menu_width: i32,
    menu_height: i32,
    menu_font: LogFontW,
    status_font: LogFontW,
    message_font: LogFontW,
    padded_border_width: i32,
}

/// processthreadsapi.h `_STARTUPINFOW`.
#[repr(C)]
struct StartupInfoW {
    cb: u32,
    reserved: *mut u16,
    desktop: *mut u16,
    title: *mut u16,
    x: u32,
    y: u32,
    x_size: u32,
    y_size: u32,
    x_count_chars: u32,
    y_count_chars: u32,
    fill_attribute: u32,
    flags: u32,
    show_window: u16,
    cb_reserved2: u16,
    reserved2: *mut u8,
    std_input: Handle,
    std_output: Handle,
    std_error: Handle,
}

/// processthreadsapi.h `_PROCESS_INFORMATION`.
#[repr(C)]
struct ProcessInformation {
    process: Handle,
    thread: Handle,
    process_id: u32,
    thread_id: u32,
}

/// tlhelp32.h `tagPROCESSENTRY32W`.
#[repr(C)]
struct ProcessEntry32W {
    size: u32,
    usage: u32,
    process_id: u32,
    default_heap_id: usize,
    module_id: u32,
    threads: u32,
    parent_process_id: u32,
    priority_class_base: i32,
    flags: u32,
    exe_file: [u16; 260],
}

/// guiddef.h `_GUID`.
#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const WM_CLOSE: u32 = 0x0010;
const WM_SETFONT: u32 = 0x0030;
const WM_KEYDOWN: u32 = 0x0100;
const WM_COMMAND: u32 = 0x0111;
const BM_SETCHECK: u32 = 0x00f1;
const BN_CLICKED: usize = 0;
const VK_RETURN: usize = 0x0d;
const VK_ESCAPE: usize = 0x1b;
const WS_CAPTION: u32 = 0x00c0_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_MINIMIZEBOX: u32 = 0x0002_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const BS_PUSHBUTTON: u32 = 0;
const BS_DEFPUSHBUTTON: u32 = 1;
const BS_AUTOCHECKBOX: u32 = 3;
const SS_LEFT: u32 = 0;
const SW_HIDE: i32 = 0;
const SW_SHOW: i32 = 5;
const IDC_ARROW: usize = 0x7f00;
const COLOR_BTNFACE: usize = 0x0f;
const SPI_GETNONCLIENTMETRICS: u32 = 0x0029;
const MB_OK: u32 = 0;
const MB_ICONERROR: u32 = 0x10;
const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;
const FW_BOLD: i32 = 700;
/// `shared/winerror.h:389`.
const ERROR_NO_MORE_FILES: i32 = 18;
const TH32CS_SNAPPROCESS: u32 = 0x2;
const WAIT_OBJECT_0: u32 = 0;
const KF_FLAG_DEFAULT: u32 = 0;
const S_OK: i32 = 0;
/// knownfolders.h `FOLDERID_LocalAppData`, {F1B32785-6FBA-4FCF-9D55-7B8E7F157091}.
const FOLDERID_LOCAL_APP_DATA: Guid = Guid {
    data1: 0xf1b3_2785,
    data2: 0x6fba,
    data3: 0x4fcf,
    data4: [0x9d, 0x55, 0x7b, 0x8e, 0x7f, 0x15, 0x70, 0x91],
};

fn dpi_awareness_context_system_aware() -> Handle {
    // windef.h: `#define DPI_AWARENESS_CONTEXT_SYSTEM_AWARE ((DPI_AWARENESS_CONTEXT)-2)`.
    (-2isize) as Handle
}

fn invalid_handle_value() -> Handle {
    // handleapi.h: `#define INVALID_HANDLE_VALUE ((HANDLE)(LONG_PTR)-1)`.
    (-1isize) as Handle
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassExW(class: *const WndClassExW) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class_name: *const u16,
        window_name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        param: *mut c_void,
    ) -> Handle;
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn ShowWindow(hwnd: Handle, show: i32) -> i32;
    fn DefWindowProcW(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize;
    fn GetMessageW(msg: *mut Msg, hwnd: Handle, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn IsDialogMessageW(dialog: Handle, msg: *mut Msg) -> i32;
    fn SendMessageW(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize;
    fn SetFocus(hwnd: Handle) -> Handle;
    fn GetFocus() -> Handle;
    fn EnableWindow(hwnd: Handle, enable: i32) -> i32;
    fn GetSystemMetrics(index: i32) -> i32;
    fn AdjustWindowRectExForDpi(
        rect: *mut Rect,
        style: u32,
        menu: i32,
        ex_style: u32,
        dpi: u32,
    ) -> i32;
    fn MessageBoxW(hwnd: Handle, text: *const u16, caption: *const u16, kind: u32) -> i32;
    fn LoadCursorW(instance: Handle, name: *const u16) -> Handle;
    fn SystemParametersInfoForDpi(
        action: u32,
        param: u32,
        value: *mut c_void,
        ini: u32,
        dpi: u32,
    ) -> i32;
    fn GetDpiForSystem() -> u32;
    fn SetProcessDpiAwarenessContext(context: Handle) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateFontIndirectW(font: *const LogFontW) -> Handle;
    fn DeleteObject(object: Handle) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
    fn CreateProcessW(
        application: *const u16,
        command_line: *mut u16,
        process_attributes: *mut c_void,
        thread_attributes: *mut c_void,
        inherit_handles: i32,
        flags: u32,
        environment: *mut c_void,
        directory: *const u16,
        startup: *mut StartupInfoW,
        information: *mut ProcessInformation,
    ) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
    fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
    fn TerminateProcess(process: Handle, exit_code: u32) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> Handle;
    fn Process32FirstW(snapshot: Handle, entry: *mut ProcessEntry32W) -> i32;
    fn Process32NextW(snapshot: Handle, entry: *mut ProcessEntry32W) -> i32;
}

#[link(name = "comctl32")]
unsafe extern "system" {
    fn InitCommonControls();
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: Handle, path: *mut *mut u16)
    -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoTaskMemFree(memory: *mut c_void);
}

/// UTF-16 with a terminating NUL.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn size_of_u32<T>() -> u32 {
    u32::try_from(size_of::<T>()).unwrap_or(u32::MAX)
}

/// Load Common Controls 6 for the window's visual styles, as the captured "Enabling Visual
/// Styles" page asks of a program with the manifest `build.rs` embeds.
pub fn common_controls() {
    // SAFETY: no arguments; it only registers control classes.
    unsafe { InitCommonControls() };
}

/// Make the process system DPI aware (SPEC B52). A refusal leaves it as the system scales it.
pub fn dpi_aware() {
    // SAFETY: the argument is one of the documented DPI_AWARENESS_CONTEXT values.
    let _set = unsafe { SetProcessDpiAwarenessContext(dpi_awareness_context_system_aware()) };
}

/// The system DPI.
pub fn dpi() -> u32 {
    // SAFETY: no arguments; returns a value.
    unsafe { GetDpiForSystem() }
}

/// The primary screen's size.
pub(crate) fn screen() -> (i32, i32) {
    // SAFETY: documented metric indexes; returns values.
    unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
}

/// An error box over no window (SPEC B50).
pub fn error_box(title: &str, text: &str) {
    let (text, title) = (wide(text), wide(title));
    // SAFETY: both strings are NUL-terminated and live across the call.
    let _answer = unsafe {
        MessageBoxW(
            null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        )
    };
}

/// The user's local application data folder (SPEC `paths`).
///
/// # Errors
/// The shell did not return the folder.
pub(crate) fn local_app_data() -> io::Result<String> {
    let mut path: *mut u16 = null_mut();
    // SAFETY: the GUID and the out pointer are valid; the shell allocates the path.
    let result = unsafe {
        SHGetKnownFolderPath(
            &FOLDERID_LOCAL_APP_DATA,
            KF_FLAG_DEFAULT,
            null_mut(),
            &raw mut path,
        )
    };
    let text = if result == S_OK && !path.is_null() {
        let mut length = 0;
        // SAFETY: on S_OK the path is a NUL-terminated string the shell allocated.
        while unsafe { *path.add(length) } != 0 {
            length += 1;
        }
        // SAFETY: `length` units precede the NUL just found.
        Some(String::from_utf16_lossy(unsafe {
            std::slice::from_raw_parts(path, length)
        }))
    } else {
        None
    };
    // SAFETY: the documentation asks the caller to free the path, even on failure; null is allowed.
    unsafe { CoTaskMemFree(path.cast()) };
    text.ok_or_else(|| io::Error::other(format!("SHGetKnownFolderPath returned {result:#x}")))
}

/// Whether a process named `name` (ASCII case ignored) with a thread is running (SPEC B53).
///
/// # Errors
/// The process snapshot failed.
pub fn process_running(name: &str) -> io::Result<bool> {
    // SAFETY: documented flag; the process id is ignored for this flag.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == invalid_handle_value() {
        return Err(io::Error::last_os_error());
    }
    let mut entry = ProcessEntry32W {
        size: size_of_u32::<ProcessEntry32W>(),
        usage: 0,
        process_id: 0,
        default_heap_id: 0,
        module_id: 0,
        threads: 0,
        parent_process_id: 0,
        priority_class_base: 0,
        flags: 0,
        exe_file: [0; 260],
    };
    // SAFETY: the snapshot is valid and the entry's size field is set.
    let mut copied = unsafe { Process32FirstW(snapshot, &raw mut entry) } != 0;
    let result = loop {
        if !copied {
            // FALSE with ERROR_NO_MORE_FILES is the end of the list; any other error means
            // the list could not be read, which is not "not running".
            let error = io::Error::last_os_error();
            break if error.raw_os_error() == Some(ERROR_NO_MORE_FILES) {
                Ok(false)
            } else {
                Err(error)
            };
        }
        let end = entry
            .exe_file
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(entry.exe_file.len());
        let exe = String::from_utf16_lossy(&entry.exe_file[..end]);
        if entry.threads > 0 && exe.eq_ignore_ascii_case(name) {
            break Ok(true);
        }
        // SAFETY: as above.
        copied = unsafe { Process32NextW(snapshot, &raw mut entry) } != 0;
    };
    // SAFETY: the snapshot is ours and closed once.
    let _closed = unsafe { CloseHandle(snapshot) };
    result
}

/// A process this launcher started.
pub struct Child {
    process: Handle,
}

impl Child {
    /// Start `exe` with this command line in `folder`; the child and its id (SPEC B53).
    ///
    /// # Errors
    /// `CreateProcessW` failed.
    pub fn start(exe: &str, line: &str, folder: &str) -> io::Result<(Self, u32)> {
        let (exe, mut line, folder) = (wide(exe), wide(line), wide(folder));
        let mut startup = StartupInfoW {
            cb: size_of_u32::<StartupInfoW>(),
            reserved: null_mut(),
            desktop: null_mut(),
            title: null_mut(),
            x: 0,
            y: 0,
            x_size: 0,
            y_size: 0,
            x_count_chars: 0,
            y_count_chars: 0,
            fill_attribute: 0,
            flags: 0,
            show_window: 0,
            cb_reserved2: 0,
            reserved2: null_mut(),
            std_input: null_mut(),
            std_output: null_mut(),
            std_error: null_mut(),
        };
        let mut information = ProcessInformation {
            process: null_mut(),
            thread: null_mut(),
            process_id: 0,
            thread_id: 0,
        };
        // SAFETY: every string is NUL-terminated and outlives the call; the command line is a
        // writable buffer as the documentation requires; the structures are initialised.
        let created = unsafe {
            CreateProcessW(
                exe.as_ptr(),
                line.as_mut_ptr(),
                null_mut(),
                null_mut(),
                0,
                0,
                null_mut(),
                folder.as_ptr(),
                &raw mut startup,
                &raw mut information,
            )
        };
        if created == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the thread handle is ours and not used.
        let _closed = unsafe { CloseHandle(information.thread) };
        Ok((
            Self {
                process: information.process,
            },
            information.process_id,
        ))
    }

    /// Whether it has exited.
    pub(crate) fn exited(&self) -> bool {
        // SAFETY: the handle is ours until drop; a zero timeout only tests it.
        unsafe { WaitForSingleObject(self.process, 0) == WAIT_OBJECT_0 }
    }

    /// Stop it.
    pub(crate) fn stop(&self) {
        // SAFETY: the handle is ours and has PROCESS_TERMINATE, as CreateProcessW returns it.
        let _stopped = unsafe { TerminateProcess(self.process, 1) };
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and closed once; the process goes on running.
        let _closed = unsafe { CloseHandle(self.process) };
    }
}

/// A window or control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hwnd(Handle);

/// What the window's message loop saw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiEvent {
    /// A button or box was clicked or got Space: its id.
    Clicked(u16),
    /// Enter, with the focus on this window or control.
    Enter(Option<Hwnd>),
    /// Escape.
    Escape,
    /// The close button or Alt+F4.
    Close,
}

/// What a control is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Plain text.
    Text,
    /// A push button.
    Button,
    /// The default push button.
    DefaultButton,
    /// A check box.
    CheckBox,
}

thread_local! {
    static EVENTS: RefCell<VecDeque<UiEvent>> = const { RefCell::new(VecDeque::new()) };
}

fn push(event: UiEvent) {
    EVENTS.with(|events| events.borrow_mut().push_back(event));
}

unsafe extern "system" fn window_proc(
    hwnd: Handle,
    msg: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    match msg {
        WM_COMMAND if (wparam >> 16) & 0xffff == BN_CLICKED && lparam != 0 => {
            push(UiEvent::Clicked(
                u16::try_from(wparam & 0xffff).unwrap_or(0),
            ));
            0
        }
        WM_CLOSE => {
            push(UiEvent::Close);
            0
        }
        // SAFETY: the arguments are the ones the system passed in.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// A font for the window's controls.
pub struct Font(Handle);

impl Font {
    /// The system message font at this DPI, bold when asked (SPEC B52).
    pub fn message(dpi: u32, bold: bool) -> Option<Self> {
        let empty = LogFontW {
            height: 0,
            width: 0,
            escapement: 0,
            orientation: 0,
            weight: 0,
            italic: 0,
            underline: 0,
            strike_out: 0,
            char_set: 0,
            out_precision: 0,
            clip_precision: 0,
            quality: 0,
            pitch_and_family: 0,
            face_name: [0; 32],
        };
        let mut metrics = NonClientMetricsW {
            size: size_of_u32::<NonClientMetricsW>(),
            border_width: 0,
            scroll_width: 0,
            scroll_height: 0,
            caption_width: 0,
            caption_height: 0,
            caption_font: empty,
            small_caption_width: 0,
            small_caption_height: 0,
            small_caption_font: empty,
            menu_width: 0,
            menu_height: 0,
            menu_font: empty,
            status_font: empty,
            message_font: empty,
            padded_border_width: 0,
        };
        // SAFETY: the structure's size field is set and it is writable for its whole size.
        let read = unsafe {
            SystemParametersInfoForDpi(
                SPI_GETNONCLIENTMETRICS,
                metrics.size,
                (&raw mut metrics).cast(),
                0,
                dpi,
            )
        };
        if read == 0 {
            return None;
        }
        let mut font = metrics.message_font;
        if bold {
            font.weight = FW_BOLD;
        }
        // SAFETY: a filled LOGFONTW.
        let handle = unsafe { CreateFontIndirectW(&raw const font) };
        (!handle.is_null()).then_some(Self(handle))
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: the font is ours; the window using it is destroyed before it drops.
        let _deleted = unsafe { DeleteObject(self.0) };
    }
}

/// The launcher's one top-level window.
pub struct Main {
    hwnd: Hwnd,
}

const MAIN_STYLE: u32 = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;

fn instance() -> Handle {
    // SAFETY: null names the calling process's executable.
    unsafe { GetModuleHandleW(null()) }
}

impl Main {
    /// A hidden window with this title whose client area is `width` by `height`, its outer
    /// top-left placed as gui.py `place` places it (SPEC B50).
    ///
    /// # Errors
    /// The class or the window could not be created.
    pub fn new(title: &str, width: i32, height: i32, dpi: u32) -> io::Result<Self> {
        let class = wide("DisgaeaPcModsLauncher");
        let title = wide(title);
        // SAFETY: the predefined arrow cursor, as the documentation shows with a null instance.
        let cursor = unsafe { LoadCursorW(null_mut(), IDC_ARROW as *const u16) };
        let description = WndClassExW {
            size: size_of_u32::<WndClassExW>(),
            style: 0,
            wnd_proc: window_proc,
            cls_extra: 0,
            wnd_extra: 0,
            instance: instance(),
            icon: null_mut(),
            cursor,
            background: (COLOR_BTNFACE + 1) as Handle,
            menu_name: null(),
            class_name: class.as_ptr(),
            icon_small: null_mut(),
        };
        // SAFETY: a filled class description whose strings outlive the call.
        if unsafe { RegisterClassExW(&raw const description) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut outer = Rect {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
        // SAFETY: a writable RECT.
        let _adjusted = unsafe { AdjustWindowRectExForDpi(&raw mut outer, MAIN_STYLE, 0, 0, dpi) };
        let (outer_width, outer_height) = (outer.right - outer.left, outer.bottom - outer.top);
        let (screen_width, screen_height) = screen();
        let x = (screen_width - outer_width).div_euclid(2);
        let y = (screen_height - outer_height).div_euclid(3);
        // SAFETY: a registered class; strings outlive the call; no parent or menu.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                MAIN_STYLE,
                x,
                y,
                outer_width,
                outer_height,
                null_mut(),
                null_mut(),
                instance(),
                null_mut(),
            )
        };
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { hwnd: Hwnd(hwnd) })
    }

    /// A child control at this client rectangle with this id and font.
    ///
    /// # Errors
    /// The control could not be created.
    pub fn control(
        &self,
        kind: Kind,
        text: &str,
        id: u16,
        (x, y, width, height): (i32, i32, i32, i32),
        font: &Font,
    ) -> io::Result<Hwnd> {
        let (class, style) = match kind {
            Kind::Text => ("STATIC", SS_LEFT),
            Kind::Button => ("BUTTON", BS_PUSHBUTTON | WS_TABSTOP),
            Kind::DefaultButton => ("BUTTON", BS_DEFPUSHBUTTON | WS_TABSTOP),
            Kind::CheckBox => ("BUTTON", BS_AUTOCHECKBOX | WS_TABSTOP),
        };
        let (class, text) = (wide(class), wide(text));
        // SAFETY: system classes; strings outlive the call; a child's menu argument is its id.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                text.as_ptr(),
                WS_CHILD | style,
                x,
                y,
                width,
                height,
                self.hwnd.0,
                usize::from(id) as Handle,
                instance(),
                null_mut(),
            )
        };
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a live control and a live font; lParam 0 asks no redraw before it is shown.
        unsafe { SendMessageW(hwnd, WM_SETFONT, font.0 as usize, 0) };
        Ok(Hwnd(hwnd))
    }

    /// The window itself.
    pub fn hwnd(&self) -> Hwnd {
        self.hwnd
    }

    /// Run the message loop, giving `handle` each event until it returns `false`.
    ///
    /// # Errors
    /// `GetMessageW` failed.
    pub fn run(&self, mut handle: impl FnMut(UiEvent) -> bool) -> io::Result<()> {
        let mut msg = Msg {
            hwnd: null_mut(),
            message: 0,
            wparam: 0,
            lparam: 0,
            time: 0,
            pt: Point::default(),
        };
        loop {
            // SAFETY: a writable MSG; every window of this thread.
            let got = unsafe { GetMessageW(&raw mut msg, null_mut(), 0, 0) };
            if got == -1 {
                return Err(io::Error::last_os_error());
            }
            if got == 0 {
                return Ok(());
            }
            // Bit 30 of a key message's lParam is the key's previous state: set, the key was
            // already down and this is an automatic repeat, which never acts.
            let repeat = msg.lparam & (1 << 30) != 0;
            match (msg.message, msg.wparam) {
                (WM_KEYDOWN, VK_RETURN | VK_ESCAPE) if repeat => {}
                (WM_KEYDOWN, VK_RETURN) => push(UiEvent::Enter(focus())),
                (WM_KEYDOWN, VK_ESCAPE) => push(UiEvent::Escape),
                // SAFETY: the message GetMessageW filled, and this window.
                _ if unsafe { IsDialogMessageW(self.hwnd.0, &raw mut msg) } != 0 => {}
                _ => {
                    // SAFETY: as above.
                    unsafe {
                        TranslateMessage(&raw const msg);
                        DispatchMessageW(&raw const msg);
                    }
                }
            }
            while let Some(event) = EVENTS.with(|events| events.borrow_mut().pop_front()) {
                if !handle(event) {
                    return Ok(());
                }
            }
        }
    }
}

impl Drop for Main {
    fn drop(&mut self) {
        // SAFETY: the window is ours and destroyed once; its controls go with it.
        let _destroyed = unsafe { DestroyWindow(self.hwnd.0) };
        EVENTS.with(|events| events.borrow_mut().clear());
    }
}

/// The control with the keyboard focus, when it is one of this thread's.
fn focus() -> Option<Hwnd> {
    // SAFETY: no arguments.
    let hwnd = unsafe { GetFocus() };
    (!hwnd.is_null()).then_some(Hwnd(hwnd))
}

/// Show or hide a window or control.
pub fn show(hwnd: Hwnd, visible: bool) {
    // SAFETY: a window of this thread.
    let _was = unsafe { ShowWindow(hwnd.0, if visible { SW_SHOW } else { SW_HIDE }) };
}

/// Enable or disable a control.
pub(crate) fn enable(hwnd: Hwnd, enabled: bool) {
    // SAFETY: a window of this thread.
    let _was = unsafe { EnableWindow(hwnd.0, i32::from(enabled)) };
}

/// Give a control the keyboard focus.
pub fn set_focus(hwnd: Hwnd) {
    // SAFETY: a window of this thread.
    let _previous = unsafe { SetFocus(hwnd.0) };
}

/// Tick or clear a check box.
pub fn set_check(hwnd: Hwnd, on: bool) {
    // SAFETY: a check box of this thread.
    unsafe { SendMessageW(hwnd.0, BM_SETCHECK, usize::from(on), 0) };
}

// Shared with Setup (`disgaea1-pc-installer`), which shows its window with this module's
// window class, fonts, controls and key rules. The launcher built from this file must stay
// byte for byte the v0.12.0 one, which Setup installs, so what Setup adds is added here at
// the end of the file and marked `#[inline]`, which leaves the launcher's code generation as
// it was: functions added above or without `#[inline]` changed the built launcher, these did
// not (measured on Windows 11 on 2026-12-19 with build-release.ps1).

#[link(name = "user32")]
unsafe extern "system" {
    fn SetWindowTextW(hwnd: Handle, text: *const u16) -> i32;
    fn GetWindowTextW(hwnd: Handle, text: *mut u16, max: i32) -> i32;
    fn GetWindowTextLengthW(hwnd: Handle) -> i32;
    fn RedrawWindow(hwnd: Handle, rect: *const Rect, region: Handle, flags: u32) -> i32;
    fn GetDC(hwnd: Handle) -> Handle;
    fn ReleaseDC(hwnd: Handle, dc: Handle) -> i32;
    fn DrawTextW(dc: Handle, text: *const u16, count: i32, rect: *mut Rect, format: u32) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
}

const ES_AUTOHSCROLL: u32 = 0x0080;
const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;
const DT_WORDBREAK: u32 = 0x0000_0010;
const DT_CALCRECT: u32 = 0x0000_0400;
const DT_NOPREFIX: u32 = 0x0000_0800;
const RDW_INVALIDATE: u32 = 0x0001;
const RDW_ERASE: u32 = 0x0004;
const RDW_ALLCHILDREN: u32 = 0x0080;
const RDW_UPDATENOW: u32 = 0x0100;

impl Hwnd {
    /// The window handle, for calls this module does not make.
    #[inline]
    #[must_use]
    pub fn raw(self) -> *mut c_void {
        self.0
    }
}

impl Main {
    /// A one-line text field at this client rectangle with this id, text and font (Setup's
    /// folder field; the launcher has none).
    ///
    /// # Errors
    /// The control could not be created.
    #[inline]
    pub fn edit(
        &self,
        text: &str,
        id: u16,
        (x, y, width, height): (i32, i32, i32, i32),
        font: &Font,
    ) -> io::Result<Hwnd> {
        let (class, text) = (wide("EDIT"), wide(text));
        // SAFETY: a system class; strings outlive the call; a child's menu argument is its id.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_CLIENTEDGE,
                class.as_ptr(),
                text.as_ptr(),
                WS_CHILD | WS_TABSTOP | ES_AUTOHSCROLL,
                x,
                y,
                width,
                height,
                self.hwnd.0,
                usize::from(id) as Handle,
                instance(),
                null_mut(),
            )
        };
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a live control and a live font.
        unsafe { SendMessageW(hwnd, WM_SETFONT, font.0 as usize, 0) };
        Ok(Hwnd(hwnd))
    }
}

/// The height in pixels that `text` takes in `font` when it wraps at `width` pixels, as a
/// plain-text control draws it, measured on the screen's device context before any window
/// exists; 0 when it cannot be measured.
#[inline]
#[must_use]
pub fn text_height(font: &Font, text: &str, width: i32) -> i32 {
    let text = wide(text);
    let mut rect = Rect {
        left: 0,
        top: 0,
        right: width,
        bottom: 0,
    };
    // SAFETY: a null window asks for the screen's device context, checked before use.
    let dc = unsafe { GetDC(null_mut()) };
    if dc.is_null() {
        return 0;
    }
    // SAFETY: a live device context and font; the old font is selected back before release.
    let height = unsafe {
        let old = SelectObject(dc, font.0);
        let drawn = DrawTextW(
            dc,
            text.as_ptr(),
            -1,
            &raw mut rect,
            DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX,
        );
        SelectObject(dc, old);
        drawn
    };
    // SAFETY: the screen device context GetDC returned, released once.
    let _released = unsafe { ReleaseDC(null_mut(), dc) };
    if height == 0 { 0 } else { rect.bottom }
}

/// Replace a window's or control's text.
#[inline]
pub fn set_text(hwnd: Hwnd, text: &str) {
    let text = wide(text);
    // SAFETY: a window of this thread and a NUL-terminated string that outlives the call.
    let _set = unsafe { SetWindowTextW(hwnd.0, text.as_ptr()) };
}

/// A window's or control's text.
#[inline]
#[must_use]
pub fn text(hwnd: Hwnd) -> String {
    // SAFETY: a window of this thread.
    let length = unsafe { GetWindowTextLengthW(hwnd.0) };
    let Ok(length) = usize::try_from(length) else {
        return String::new();
    };
    let mut buffer = vec![0u16; length + 1];
    let capacity = i32::try_from(buffer.len()).unwrap_or(i32::MAX);
    // SAFETY: the buffer is writable for `capacity` units, the terminating NUL included.
    let copied = unsafe { GetWindowTextW(hwnd.0, buffer.as_mut_ptr(), capacity) };
    let copied = usize::try_from(copied).unwrap_or(0).min(length);
    String::from_utf16_lossy(&buffer[..copied])
}

/// Paint a window and its controls now, before the thread goes on to other work.
#[inline]
pub fn paint(hwnd: Hwnd) {
    // SAFETY: a window of this thread; null rectangle and region mean the whole window.
    let _painted = unsafe {
        RedrawWindow(
            hwnd.0,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
        )
    };
}
