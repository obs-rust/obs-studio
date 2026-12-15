//! Safe core of `libobs/obs-win-crash-handler-text.c.h`: the text of
//! `libobs/obs-win-crash-handler.c.h`'s crash report.
//!
//! - [`header`]: the unhandled-exception header, date/time, fault address,
//!   libobs version, Windows version and CPU lines;
//! - [`thread_banner`]: `Thread <id>: <name> (Crashed)` and the frame table's
//!   column headings;
//! - [`frame`]: one frame line, with its symbol or without it;
//! - [`module_line`]: one module line;
//! - [`module_list_header`]: the module-list header's two appends.
//!
//! The C keeps `time()`/`localtime()`/`strftime()`, `OBS_VERSION`,
//! `is_64_bit_windows()`, the `win_version` fields, the module basename
//! choice, symbol resolution, `dstr_cat_dstr()` and every Win32/DbgHelp/
//! toolhelp call, each at its point, and passes their values in. These run
//! inside the unhandled exception filter, maybe with a damaged heap or
//! stack: each formats into the caller's buffer, allocates nothing, indexes
//! nothing and has no panic path, and none keeps state.
//!
//! The core is OS-free: it takes the C's bytes and values. A NULL C string
//! that the C's `%s` would print as `(null)` is an `Option` here, and the
//! core writes those six bytes.

/// The Windows version fields `write_header()` prints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WinVersion {
    pub major: i32,
    pub minor: i32,
    pub build: i32,
    pub revision: i32,
}

/// The values `write_header()` formats.
#[derive(Clone, Copy, Debug)]
pub struct Header<'a> {
    pub exception_code: u32,
    pub date_time: &'a [u8],
    pub fault_address: u64,
    pub module_name: Option<&'a [u8]>,
    pub obs_version: &'a [u8],
    pub obs_bitness: &'a [u8],
    pub win_version: WinVersion,
    pub release_id: &'a [u8],
    pub windows_bitness: &'a [u8],
    pub cpu_info: Option<&'a [u8]>,
}

/// The values `walk_stack()` formats into one frame line.
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    pub stack: u64,
    pub pc: u64,
    pub args: [u64; 4],
    pub module: &'a [u8],
    pub symbol: Option<&'a [u8]>,
    pub symbol_offset: u64,
}

/// The two appends `write_module_list()` makes before the module list.
pub const MODULE_LIST_PREFIX: &[u8] = b"\r\nLoaded modules:\r\n";
pub const MODULE_LIST_TABLE_64: &[u8] = b"Base Address                      Module\r\n";
pub const MODULE_LIST_TABLE_32: &[u8] = b"Base Address      Module\r\n";

/// Appends the header to `out`, returning the number of bytes written, or
/// `None` when `out` is too small.
pub fn header(out: &mut [u8], header: &Header<'_>) -> Option<usize> {
    let _ = (out, header);
    todo!()
}

/// Appends the thread banner and its frame table's column headings to `out`,
/// returning the number of bytes written, or `None` when `out` is too small.
pub fn thread_banner(
    out: &mut [u8],
    thread_id: u32,
    name: Option<&[u8]>,
    crashed: bool,
    is_64_bit: bool,
) -> Option<usize> {
    let _ = (out, thread_id, name, crashed, is_64_bit);
    todo!()
}

/// Appends one frame line to `out`, returning the number of bytes written, or
/// `None` when `out` is too small.
pub fn frame(out: &mut [u8], frame: &Frame<'_>, is_64_bit: bool) -> Option<usize> {
    let _ = (out, frame, is_64_bit);
    todo!()
}

/// Appends one module line to `out`, returning the number of bytes written,
/// or `None` when `out` is too small.
pub fn module_line(
    out: &mut [u8],
    base: u64,
    size: u32,
    name: &[u8],
    is_64_bit: bool,
) -> Option<usize> {
    let _ = (out, base, size, name, is_64_bit);
    todo!()
}

/// The module-list header's two appends: the `"Loaded modules:"` line and
/// the width-specific table heading.
pub fn module_list_header(is_64_bit: bool) -> [&'static [u8]; 2] {
    let _ = is_64_bit;
    todo!()
}
