//! C ABI for `libobs/obs-win-crash-handler-text.c.h` and
//! `libobs/obs-win-crash-handler-rules.c.h`, the text and the decisions of
//! `obs-win-crash-handler.c.h`'s crash report, declared in
//! `libobs/obs-win-crash-handler-text.h` and
//! `libobs/obs-win-crash-handler-rules.h` without `EXPORT`.
//!
//! `obs-win-crash-handler.c.h` (still C) keeps `time()`/`localtime()`/
//! `strftime()`, `OBS_VERSION`, `is_64_bit_windows()`, the `win_version`
//! fields, the module basename choice, symbol resolution and every
//! Win32/DbgHelp/toolhelp call, and passes their values here. The five text
//! shims format into a heap buffer sized to its strings with the safe core,
//! which allocates nothing, then make the C's `dstr_catf()` append as one
//! `dstr_ncat()` of the same bytes (the module-list header as the C's two
//! `dstr_cat()`s), so the array grows at the original point and to the same
//! capacity. The three decision shims take and return plain values. All eight
//! stay hidden (`rust-hidden.d`).
//!
//! A NULL `str` does nothing. A NULL string the C's `%s` would print as
//! `(null)` becomes that text here; a NULL thread name stays empty, as the
//! C's caller passes it. Nothing else is dropped: the C reallocates for a
//! long thread name, and this runs in the unhandled-exception filter, where a
//! large stack frame would fault again on the stack-overflow crash it is
//! reporting.

use core::ffi::{c_char, c_int, c_uint};

use obs_util::ffi::dstr::{dstr, dstr_ncat};

use crate::ffi::module_paths::bytes;
use crate::win_crash_handler as rules;
use crate::win_crash_handler::{self as text, Frame, Header, WinVersion};

/// One frame or module line: six 17-byte columns, a `MAX_PATH` module and a
/// 256-byte symbol.
const LINE_BUFFER: usize = 1024;
/// Room for one line's fixed text and numeric fields, on top of its strings.
const TEXT_MARGIN: usize = 256;

/// A zeroed buffer for one line's formatted text, sized to the strings it
/// carries so the core never runs out of room.
fn format_buffer(fields: &[Option<&[u8]>]) -> Vec<u8> {
    let text: usize = fields
        .iter()
        .map(|field| field.map_or(0, <[u8]>::len))
        .sum();
    vec![0u8; TEXT_MARGIN + text]
}

/// A C string, `(null)` for NULL, as the C's `%s` prints it.
///
/// # Safety
///
/// `s` is null or NUL-terminated, and outlives `'a`.
unsafe fn c_str<'a>(s: *const c_char) -> &'a [u8] {
    // SAFETY: the caller guarantees a NUL-terminated string.
    unsafe { bytes(s) }.unwrap_or(b"(null)")
}

/// One `dstr_ncat()` of `piece`, the C's `dstr_catf()`/`dstr_cat()` append.
///
/// # Safety
///
/// `str` is a valid `struct dstr`.
unsafe fn ncat(str: *mut dstr, piece: &[u8]) {
    // SAFETY: `str` is valid and `piece` holds `piece.len()` bytes.
    unsafe { dstr_ncat(str, piece.as_ptr().cast(), piece.len()) };
}

/// `void obs_win_crash_handler_header(struct dstr *str, unsigned int
/// exception_code, const char *date_time, uint64_t fault_address, const char
/// *module_name, const char *obs_version, const char *obs_bitness, int
/// win_major, int win_minor, int win_build, const char *release_id, int
/// win_revision, const char *windows_bitness, const char *cpu_info)`.
///
/// # Safety
///
/// `str` is null or a valid `struct dstr`; every string is null or
/// NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_win_crash_handler_header(
    str: *mut dstr,
    exception_code: c_uint,
    date_time: *const c_char,
    fault_address: u64,
    module_name: *const c_char,
    obs_version: *const c_char,
    obs_bitness: *const c_char,
    win_major: c_int,
    win_minor: c_int,
    win_build: c_int,
    release_id: *const c_char,
    win_revision: c_int,
    windows_bitness: *const c_char,
    cpu_info: *const c_char,
) {
    if str.is_null() {
        return;
    }
    let header = Header {
        exception_code,
        // SAFETY: forwarded to the caller.
        date_time: unsafe { c_str(date_time) },
        fault_address,
        // SAFETY: forwarded to the caller.
        module_name: unsafe { bytes(module_name) },
        // SAFETY: forwarded to the caller.
        obs_version: unsafe { c_str(obs_version) },
        // SAFETY: forwarded to the caller.
        obs_bitness: unsafe { c_str(obs_bitness) },
        win_version: WinVersion {
            major: win_major,
            minor: win_minor,
            build: win_build,
            revision: win_revision,
        },
        // SAFETY: forwarded to the caller.
        release_id: unsafe { c_str(release_id) },
        // SAFETY: forwarded to the caller.
        windows_bitness: unsafe { c_str(windows_bitness) },
        // SAFETY: forwarded to the caller.
        cpu_info: unsafe { bytes(cpu_info) },
    };
    let mut out = format_buffer(&[
        Some(header.date_time),
        header.module_name,
        Some(header.obs_version),
        Some(header.obs_bitness),
        Some(header.release_id),
        Some(header.windows_bitness),
        header.cpu_info,
    ]);
    let Some(len) = text::header(&mut out, &header) else {
        return;
    };
    // SAFETY: `str` is a valid dstr and `out` holds `len` bytes.
    unsafe { ncat(str, &out[..len]) };
}

/// `void obs_win_crash_handler_thread_banner(struct dstr *str, uint32_t
/// thread_id, const char *thread_name, bool crashed, bool is_64_bit)`.
///
/// # Safety
///
/// `str` is null or a valid `struct dstr`; `thread_name` is null or
/// NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_win_crash_handler_thread_banner(
    str: *mut dstr,
    thread_id: u32,
    thread_name: *const c_char,
    crashed: bool,
    is_64_bit: bool,
) {
    if str.is_null() {
        return;
    }
    // SAFETY: forwarded to the caller.
    let name = unsafe { bytes(thread_name) };
    let mut out = format_buffer(&[name]);
    let Some(len) = text::thread_banner(&mut out, thread_id, name, crashed, is_64_bit) else {
        return;
    };
    // SAFETY: `str` is a valid dstr and `out` holds `len` bytes.
    unsafe { ncat(str, &out[..len]) };
}

/// `void obs_win_crash_handler_frame(struct dstr *str, bool is_64_bit,
/// uint64_t stack, uint64_t pc, uint64_t arg0, uint64_t arg1, uint64_t arg2,
/// uint64_t arg3, const char *module, const char *symbol, uint64_t
/// symbol_offset)`.
///
/// # Safety
///
/// `str` is null or a valid `struct dstr`; `module` and `symbol` are null or
/// NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_win_crash_handler_frame(
    str: *mut dstr,
    is_64_bit: bool,
    stack: u64,
    pc: u64,
    arg0: u64,
    arg1: u64,
    arg2: u64,
    arg3: u64,
    module: *const c_char,
    symbol: *const c_char,
    symbol_offset: u64,
) {
    if str.is_null() {
        return;
    }
    let frame = Frame {
        stack,
        pc,
        args: [arg0, arg1, arg2, arg3],
        // SAFETY: forwarded to the caller.
        module: unsafe { c_str(module) },
        // SAFETY: forwarded to the caller.
        symbol: unsafe { bytes(symbol) },
        symbol_offset,
    };
    let mut out = [0u8; LINE_BUFFER];
    let Some(len) = text::frame(&mut out, &frame, is_64_bit) else {
        return;
    };
    // SAFETY: `str` is a valid dstr and `out` holds `len` bytes.
    unsafe { ncat(str, &out[..len]) };
}

/// `void obs_win_crash_handler_module_line(struct dstr *str, bool is_64_bit,
/// uint64_t base, uint32_t size, const char *name)`.
///
/// # Safety
///
/// `str` is null or a valid `struct dstr`; `name` is null or NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_win_crash_handler_module_line(
    str: *mut dstr,
    is_64_bit: bool,
    base: u64,
    size: u32,
    name: *const c_char,
) {
    if str.is_null() {
        return;
    }
    // SAFETY: forwarded to the caller.
    let name = unsafe { c_str(name) };
    let mut out = [0u8; LINE_BUFFER];
    let Some(len) = text::module_line(&mut out, base, size, name, is_64_bit) else {
        return;
    };
    // SAFETY: `str` is a valid dstr and `out` holds `len` bytes.
    unsafe { ncat(str, &out[..len]) };
}

/// `void obs_win_crash_handler_module_list_header(struct dstr *str, bool
/// is_64_bit)`.
///
/// # Safety
///
/// `str` is null or a valid `struct dstr`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_win_crash_handler_module_list_header(str: *mut dstr, is_64_bit: bool) {
    if str.is_null() {
        return;
    }
    let [prefix, table] = text::module_list_header(is_64_bit);
    // SAFETY: `str` is a valid dstr and each piece is static.
    unsafe {
        ncat(str, prefix);
        ncat(str, table);
    }
}

/// `struct obs_win_crash_handler_frame`, the C's `STACKFRAME64` values.
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct obs_win_crash_handler_frame {
    pub stack: u64,
    pub pc: u64,
    pub params: [u64; 4],
}

/// `struct obs_win_crash_handler_thread`, its two `bool`s.
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct obs_win_crash_handler_thread {
    pub traced: bool,
    pub crashed: bool,
}

/// `bool obs_win_crash_handler_pass_on(bool debugger, bool inside)`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_win_crash_handler_pass_on(debugger: bool, inside: bool) -> bool {
    rules::pass_on(debugger, inside)
}

/// `struct obs_win_crash_handler_thread
/// obs_win_crash_handler_thread_trace(bool first_pass, uint32_t thread_id,
/// uint32_t owner_process_id, uint32_t current_thread_id, uint32_t
/// current_process_id)`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_win_crash_handler_thread_trace(
    first_pass: bool,
    thread_id: u32,
    owner_process_id: u32,
    current_thread_id: u32,
    current_process_id: u32,
) -> obs_win_crash_handler_thread {
    let thread = rules::thread_trace(
        first_pass,
        thread_id,
        owner_process_id,
        current_thread_id,
        current_process_id,
    );
    obs_win_crash_handler_thread {
        traced: thread.traced,
        crashed: thread.crashed,
    }
}

/// `struct obs_win_crash_handler_frame
/// obs_win_crash_handler_mask_frame(struct obs_win_crash_handler_frame
/// frame)`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_win_crash_handler_mask_frame(
    frame: obs_win_crash_handler_frame,
) -> obs_win_crash_handler_frame {
    let masked = rules::mask_frame(rules::MaskFrame {
        stack: frame.stack,
        pc: frame.pc,
        params: frame.params,
    });
    obs_win_crash_handler_frame {
        stack: masked.stack,
        pc: masked.pc,
        params: masked.params,
    }
}
