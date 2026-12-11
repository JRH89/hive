//! libghostty-vt backend (experimental, `ghostty` feature; ADR-0031).
//!
//! Hand-written bindings for the few functions used, checked against the
//! libghostty-vt 1.1.0 headers. The C ABI is stable from 1.0, and every enum
//! value used here is explicit in the headers.

use std::ffi::c_void;
use std::num::NonZeroU16;
use std::ptr;

use hive_protocol::TermSize;

use super::Emulator;

/// Same cap as the vt100 backend's responder.
const MAX_SIGNAL: usize = 256;

/// Colours reported to OSC 10/11 queries, as in `responder.rs`.
const FG: Rgb = Rgb {
    r: 0xe8,
    g: 0xea,
    b: 0xf0,
};
const BG: Rgb = Rgb {
    r: 0x11,
    g: 0x13,
    b: 0x18,
};

mod sys {
    #![allow(non_camel_case_types)]
    use std::ffi::c_void;

    pub type Terminal = *mut c_void;
    pub type Formatter = *mut c_void;
    pub type Result = i32;
    pub const SUCCESS: Result = 0;

    #[repr(C)]
    pub struct GhosttyString {
        pub ptr: *const u8,
        pub len: usize,
    }

    #[repr(C)]
    pub struct ProgressReport {
        pub state: i32,
        pub progress: i8,
    }

    // GhosttyTerminalOption
    pub const OPT_USERDATA: i32 = 1;
    pub const OPT_WRITE_PTY: i32 = 2;
    pub const OPT_TITLE_CHANGED: i32 = 6;
    pub const OPT_COLOR_FOREGROUND: i32 = 12;
    pub const OPT_COLOR_BACKGROUND: i32 = 13;
    pub const OPT_SCROLLBACK_MAX_LINES: i32 = 29;
    pub const OPT_PROGRESS_REPORT: i32 = 31;

    // GhosttyTerminalData
    pub const DATA_COLS: i32 = 1;
    pub const DATA_ROWS: i32 = 2;
    pub const DATA_ACTIVE_SCREEN: i32 = 6;
    pub const DATA_TITLE: i32 = 12;
    pub const DATA_SCROLLBACK_ROWS: i32 = 15;
    pub const SCREEN_ALTERNATE: i32 = 1;

    // GhosttyFormatterOption / GhosttyFormatterFormat
    pub const FMT_OPT_EMIT: i32 = 1;
    pub const FMT_OPT_TRIM: i32 = 3;
    pub const FMT_OPT_EXTRAS: i32 = 5;
    pub const FMT_PLAIN: i32 = 0;
    pub const FMT_VT: i32 = 1;
    pub const EXTRAS_ALL: u32 = 0xFFF;

    unsafe extern "C" {
        pub fn ghostty_terminal_new(
            allocator: *const c_void,
            terminal: *mut Terminal,
            cols: u16,
            rows: u16,
        ) -> Result;
        pub fn ghostty_terminal_free(terminal: Terminal);
        pub fn ghostty_terminal_resize(
            terminal: Terminal,
            cols: u16,
            rows: u16,
            cell_width_px: u32,
            cell_height_px: u32,
        ) -> Result;
        pub fn ghostty_terminal_set(
            terminal: Terminal,
            option: i32,
            value: *const c_void,
        ) -> Result;
        pub fn ghostty_terminal_get(terminal: Terminal, data: i32, out: *mut c_void) -> Result;
        pub fn ghostty_terminal_vt_write(terminal: Terminal, data: *const u8, len: usize);
        pub fn ghostty_formatter_terminal_new(
            allocator: *const c_void,
            formatter: *mut Formatter,
            terminal: Terminal,
        ) -> Result;
        pub fn ghostty_formatter_set(
            formatter: Formatter,
            option: i32,
            value: *const c_void,
        ) -> Result;
        pub fn ghostty_formatter_format_alloc(
            formatter: Formatter,
            allocator: *const c_void,
            out_ptr: *mut *mut u8,
            out_len: *mut usize,
        ) -> Result;
        pub fn ghostty_formatter_free(formatter: Formatter);
        pub fn ghostty_free(allocator: *const c_void, ptr: *mut u8, len: usize);
    }
}

#[repr(C)]
struct Rgb {
    r: u8,
    g: u8,
    b: u8,
}

/// What callbacks record. Boxed so its address, given to the library as
/// userdata, stays put.
#[derive(Default)]
struct Effects {
    replies: Vec<u8>,
    title: String,
    progress: String,
}

pub(crate) struct Ghostty {
    terminal: sys::Terminal,
    /// Plain text of the active screen, for `contents`.
    plain: sys::Formatter,
    /// Escape sequences that recreate the screen, for `snapshot`.
    vt: sys::Formatter,
    effects: Box<Effects>,
}

// The handles are only used through `&mut self`/`&self`, under the
// session's `term` lock; the library keeps no thread-local state.
unsafe impl Send for Ghostty {}

fn check(result: sys::Result, what: &str) {
    assert_eq!(result, sys::SUCCESS, "libghostty-vt: {what} failed");
}

impl Ghostty {
    pub(crate) fn new(rows: NonZeroU16, cols: NonZeroU16, scrollback: usize) -> Ghostty {
        let mut effects = Box::<Effects>::default();
        let mut terminal = ptr::null_mut();
        // SAFETY: valid out pointers; the terminal outlives both formatters
        // (freed last in Drop), and `effects` outlives the terminal.
        unsafe {
            check(
                sys::ghostty_terminal_new(ptr::null(), &mut terminal, cols.get(), rows.get()),
                "terminal_new",
            );
            let set = |opt, value: *const c_void| {
                check(
                    sys::ghostty_terminal_set(terminal, opt, value),
                    "terminal_set",
                );
            };
            set(
                sys::OPT_USERDATA,
                (&mut *effects as *mut Effects).cast::<c_void>(),
            );
            set(sys::OPT_WRITE_PTY, write_pty as *const c_void);
            set(sys::OPT_TITLE_CHANGED, title_changed as *const c_void);
            set(sys::OPT_PROGRESS_REPORT, progress_report as *const c_void);
            set(
                sys::OPT_COLOR_FOREGROUND,
                (&FG as *const Rgb).cast::<c_void>(),
            );
            set(
                sys::OPT_COLOR_BACKGROUND,
                (&BG as *const Rgb).cast::<c_void>(),
            );
            set(
                sys::OPT_SCROLLBACK_MAX_LINES,
                (&scrollback as *const usize).cast::<c_void>(),
            );
            let formatter = |emit: i32, trim: bool, extras: u32| {
                let mut f = ptr::null_mut();
                check(
                    sys::ghostty_formatter_terminal_new(ptr::null(), &mut f, terminal),
                    "formatter_new",
                );
                let fset = |opt, value: *const c_void| {
                    check(sys::ghostty_formatter_set(f, opt, value), "formatter_set");
                };
                fset(sys::FMT_OPT_EMIT, (&emit as *const i32).cast());
                fset(sys::FMT_OPT_TRIM, (&trim as *const bool).cast());
                if emit == sys::FMT_VT {
                    fset(sys::FMT_OPT_EXTRAS, (&extras as *const u32).cast());
                }
                f
            };
            let plain = formatter(sys::FMT_PLAIN, true, 0);
            let vt = formatter(sys::FMT_VT, false, sys::EXTRAS_ALL);
            Ghostty {
                terminal,
                plain,
                vt,
                effects,
            }
        }
    }

    fn get_u16(&self, data: i32) -> u16 {
        let mut v: u16 = 0;
        // SAFETY: COLS/ROWS are documented as uint16_t outputs.
        unsafe {
            check(
                sys::ghostty_terminal_get(self.terminal, data, (&mut v as *mut u16).cast()),
                "terminal_get",
            );
        }
        v
    }

    fn format(&self, formatter: sys::Formatter) -> Vec<u8> {
        let mut out = ptr::null_mut();
        let mut len = 0;
        // SAFETY: the buffer is copied, then freed with the same (default)
        // allocator, as format_alloc documents.
        unsafe {
            if sys::ghostty_formatter_format_alloc(formatter, ptr::null(), &mut out, &mut len)
                != sys::SUCCESS
            {
                return Vec::new();
            }
            if out.is_null() {
                return Vec::new();
            }
            let bytes = std::slice::from_raw_parts(out, len).to_vec();
            sys::ghostty_free(ptr::null(), out, len);
            bytes
        }
    }
}

impl Drop for Ghostty {
    fn drop(&mut self) {
        // SAFETY: formatters borrow the terminal, so they go first.
        unsafe {
            sys::ghostty_formatter_free(self.plain);
            sys::ghostty_formatter_free(self.vt);
            sys::ghostty_terminal_free(self.terminal);
        }
    }
}

impl Emulator for Ghostty {
    fn process(&mut self, bytes: &[u8]) {
        // SAFETY: callbacks run synchronously inside this call and only
        // touch `effects`, which nothing else borrows meanwhile.
        unsafe { sys::ghostty_terminal_vt_write(self.terminal, bytes.as_ptr(), bytes.len()) }
    }

    fn resize(&mut self, rows: NonZeroU16, cols: NonZeroU16) {
        // SAFETY: valid handle. Pixel sizes are unknown to the daemon; 0 is
        // reported for them, as for a headless terminal.
        unsafe {
            check(
                sys::ghostty_terminal_resize(self.terminal, cols.get(), rows.get(), 0, 0),
                "resize",
            );
        }
    }

    fn size(&self) -> TermSize {
        TermSize {
            rows: self.get_u16(sys::DATA_ROWS),
            cols: self.get_u16(sys::DATA_COLS),
        }
    }

    fn alternate_screen(&self) -> bool {
        let mut screen: i32 = 0;
        // SAFETY: ACTIVE_SCREEN writes a GhosttyTerminalScreen (an int enum).
        unsafe {
            check(
                sys::ghostty_terminal_get(
                    self.terminal,
                    sys::DATA_ACTIVE_SCREEN,
                    (&mut screen as *mut i32).cast(),
                ),
                "active_screen",
            );
        }
        screen == sys::SCREEN_ALTERNATE
    }

    fn snapshot(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if self.alternate_screen() {
            out.extend_from_slice(b"\x1b[?1049h");
        }
        out.extend(self.format(self.vt));
        out
    }

    fn contents(&self) -> String {
        // The formatter writes scrollback first, one line per row (wrapped
        // lines aren't joined), so the visible screen starts after it.
        let mut history: usize = 0;
        // SAFETY: SCROLLBACK_ROWS writes a size_t.
        unsafe {
            check(
                sys::ghostty_terminal_get(
                    self.terminal,
                    sys::DATA_SCROLLBACK_ROWS,
                    (&mut history as *mut usize).cast(),
                ),
                "scrollback_rows",
            );
        }
        let text = String::from_utf8_lossy(&self.format(self.plain)).into_owned();
        text.split('\n')
            .skip(history)
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn title(&self) -> &str {
        &self.effects.title
    }

    fn progress(&self) -> &str {
        &self.effects.progress
    }

    fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.effects.replies)
    }
}

fn capped(bytes: &[u8]) -> String {
    String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_SIGNAL)]).into_owned()
}

/// # Safety
/// Called by libghostty-vt with the userdata set in `Ghostty::new`.
unsafe extern "C" fn write_pty(
    _: sys::Terminal,
    userdata: *mut c_void,
    data: *const u8,
    len: usize,
) {
    let effects = unsafe { &mut *userdata.cast::<Effects>() };
    effects
        .replies
        .extend_from_slice(unsafe { std::slice::from_raw_parts(data, len) });
}

/// # Safety
/// As [`write_pty`]. Reading the title inside the callback is documented.
unsafe extern "C" fn title_changed(terminal: sys::Terminal, userdata: *mut c_void) {
    let effects = unsafe { &mut *userdata.cast::<Effects>() };
    let mut s = sys::GhosttyString {
        ptr: ptr::null(),
        len: 0,
    };
    let ok = unsafe {
        sys::ghostty_terminal_get(
            terminal,
            sys::DATA_TITLE,
            (&mut s as *mut sys::GhosttyString).cast(),
        )
    };
    if ok == sys::SUCCESS && !s.ptr.is_null() {
        effects.title = capped(unsafe { std::slice::from_raw_parts(s.ptr, s.len) });
    }
}

/// Keeps the OSC 9;4 payload in the form manifests match: `4;state;percent`.
///
/// # Safety
/// As [`write_pty`].
unsafe extern "C" fn progress_report(
    _: sys::Terminal,
    userdata: *mut c_void,
    report: *const sys::ProgressReport,
) {
    let effects = unsafe { &mut *userdata.cast::<Effects>() };
    let report = unsafe { &*report };
    effects.progress = if report.progress < 0 {
        format!("4;{};", report.state)
    } else {
        format!("4;{};{}", report.state, report.progress)
    };
}
