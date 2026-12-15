//! Safe core of `libobs/obs-win-crash-handler-text.c.h` and
//! `libobs/obs-win-crash-handler-rules.c.h`: the report text and the
//! decisions of `libobs/obs-win-crash-handler.c.h`'s unhandled exception
//! filter.
//!
//! - [`header`]: the unhandled-exception header, date/time, fault address,
//!   libobs version, Windows version and CPU lines;
//! - [`thread_banner`]: `Thread <id>: <name> (Crashed)` and the frame table's
//!   column headings;
//! - [`frame`]: one frame line, with its symbol or without it;
//! - [`module_line`]: one module line;
//! - [`module_list_header`]: the module-list header's two appends;
//! - [`pass_on`]: whether the filter lets the exception through untouched, a
//!   debugger being present or the filter already running;
//! - [`thread_trace`]: whether `write_thread_traces()` traces a snapshot
//!   entry in this pass (the crashed thread in the first, the others in the
//!   second, never another process's) and whether it is the crashed one;
//! - [`mask_frame`]: the masks a 32-bit build applies to a frame's stack and
//!   PC addresses and its four parameters.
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
//! core writes those six bytes. A NULL thread name is empty, as the C's
//! caller passes it.
//!
//! Characterized, not endorsed: a frame without a symbol uses its PC as the
//! offset and ignores the passed one; a 32-bit module line's end wraps in
//! `uint64_t`; `%x` prints the exception code in lower case and every other
//! address in upper case.
//!
//! No intentional differences from the C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use crate::win_crash_report as report;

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

const TRACE_TOP_64: &[u8] =
    b"Stack            EIP              Arg0             Arg1             Arg2             Arg3             Address\r\n";
const TRACE_TOP_32: &[u8] = b"Stack    EIP      Arg0     Arg1     Arg2     Arg3     Address\r\n";
const NULL: &[u8] = b"(null)";

const UPPER_HEX: &[u8; 16] = b"0123456789ABCDEF";
const LOWER_HEX: &[u8; 16] = b"0123456789abcdef";

/// A byte sink over the caller's buffer. It never grows, never indexes out
/// of bounds and never allocates; a write past the end makes the result
/// `None` and later writes no-ops.
struct Buffer<'a> {
    out: &'a mut [u8],
    len: usize,
    full: bool,
}

impl<'a> Buffer<'a> {
    fn new(out: &'a mut [u8]) -> Self {
        Self {
            out,
            len: 0,
            full: false,
        }
    }

    fn push(&mut self, bytes: &[u8]) {
        if self.full {
            return;
        }
        let Some(end) = self.len.checked_add(bytes.len()) else {
            self.full = true;
            return;
        };
        if end > self.out.len() {
            self.full = true;
            return;
        }
        let Some(dst) = self.out.get_mut(self.len..end) else {
            self.full = true;
            return;
        };
        dst.copy_from_slice(bytes);
        self.len = end;
    }

    fn push_byte(&mut self, byte: u8) {
        self.push(&[byte]);
    }

    /// Upper- or lower-case hexadecimal, at least `min` digits.
    fn push_hex(&mut self, value: u64, min: usize, uppercase: bool) {
        let table = if uppercase { UPPER_HEX } else { LOWER_HEX };
        let mut digits = [0u8; 16];
        let mut len = 0usize;
        let mut value = value;
        loop {
            let Some(index) = usize::try_from(value & 0xF).ok() else {
                self.full = true;
                return;
            };
            let Some(digit) = table.get(index).copied() else {
                self.full = true;
                return;
            };
            let Some(slot) = digits.get_mut(len) else {
                self.full = true;
                return;
            };
            *slot = digit;
            len = len.saturating_add(1);
            value >>= 4;
            if value == 0 {
                break;
            }
        }

        for _ in 0..min.saturating_sub(len) {
            self.push_byte(b'0');
        }
        for &digit in digits.iter().take(len).rev() {
            self.push_byte(digit);
        }
    }

    /// A `u32` in decimal.
    fn push_u32(&mut self, value: u32) {
        let mut digits = [0u8; 10];
        let mut len = 0usize;
        let mut value = value;
        loop {
            let remainder = value.checked_rem(10).unwrap_or(0);
            let Some(digit) = u8::try_from(remainder).ok() else {
                self.full = true;
                return;
            };
            let Some(slot) = digits.get_mut(len) else {
                self.full = true;
                return;
            };
            *slot = b'0'.saturating_add(digit);
            len = len.saturating_add(1);
            let next = value.checked_div(10).unwrap_or(0);
            if next == 0 {
                break;
            }
            value = next;
        }
        for &digit in digits.iter().take(len).rev() {
            self.push_byte(digit);
        }
    }

    /// An `i32` in decimal, `%d`'s text.
    fn push_i32(&mut self, value: i32) {
        if value < 0 {
            self.push_byte(b'-');
        }
        self.push_u32(value.unsigned_abs());
    }

    fn push_cstr(&mut self, value: Option<&[u8]>) {
        self.push(value.unwrap_or(NULL));
    }

    fn finish(self) -> Option<usize> {
        if self.full { None } else { Some(self.len) }
    }
}

/// Appends the header to `out`, returning the number of bytes written, or
/// `None` when `out` is too small.
pub fn header(out: &mut [u8], header: &Header<'_>) -> Option<usize> {
    let mut b = Buffer::new(out);
    b.push(b"Unhandled exception: ");
    b.push_hex(u64::from(header.exception_code), 0, false);
    b.push(b"\r\nDate/Time: ");
    b.push(header.date_time);
    b.push(b"\r\nFault address: ");
    b.push_hex(header.fault_address, 0, true);
    b.push(b" (");
    b.push_cstr(header.module_name);
    b.push(b")\r\nlibobs version: ");
    b.push(header.obs_version);
    b.push(b" (");
    b.push(header.obs_bitness);
    b.push(b"-bit)\r\nWindows version: ");
    b.push_i32(header.win_version.major);
    b.push_byte(b'.');
    b.push_i32(header.win_version.minor);
    b.push(b" build ");
    b.push_i32(header.win_version.build);
    b.push(b" (release: ");
    b.push(header.release_id);
    b.push(b"; revision: ");
    b.push_i32(header.win_version.revision);
    b.push(b"; ");
    b.push(header.windows_bitness);
    b.push(b"-bit)\r\nCPU: ");
    b.push_cstr(header.cpu_info);
    b.push(b"\r\n\r\n");
    b.finish()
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
    let mut b = Buffer::new(out);
    b.push(b"\r\nThread ");
    b.push_hex(u64::from(thread_id), 0, true);
    b.push_byte(b':');
    if let Some(name) = name {
        b.push(name);
    }
    if crashed {
        b.push(b" (Crashed)");
    }
    b.push(b"\r\n");
    b.push(if is_64_bit {
        TRACE_TOP_64
    } else {
        TRACE_TOP_32
    });
    b.finish()
}

/// Appends one frame line to `out`, returning the number of bytes written, or
/// `None` when `out` is too small.
pub fn frame(out: &mut [u8], frame: &Frame<'_>, is_64_bit: bool) -> Option<usize> {
    let mut b = Buffer::new(out);
    let width = if is_64_bit { 16 } else { 8 };
    for value in [frame.stack, frame.pc]
        .into_iter()
        .chain(frame.args.iter().copied())
    {
        b.push_hex(value, width, true);
        b.push_byte(b' ');
    }
    b.push(frame.module);
    b.push_byte(b'!');
    if let Some(symbol) = frame.symbol {
        b.push(symbol);
        b.push(b"+0x");
        b.push_hex(frame.symbol_offset, 0, false);
    } else {
        b.push(b"0x");
        b.push_hex(frame.pc, 0, false);
    }
    b.push(b"\r\n");
    b.finish()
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
    let mut b = Buffer::new(out);
    let width = if is_64_bit { 16 } else { 8 };
    b.push_hex(base, width, true);
    b.push_byte(b'-');
    b.push_hex(base.wrapping_add(u64::from(size)), width, true);
    b.push_byte(b' ');
    b.push(name);
    b.push(b"\r\n");
    b.finish()
}

/// The module-list header's two appends: the `"Loaded modules:"` line and
/// the width-specific table heading.
pub fn module_list_header(is_64_bit: bool) -> [&'static [u8]; 2] {
    [
        MODULE_LIST_PREFIX,
        if is_64_bit {
            MODULE_LIST_TABLE_64
        } else {
            MODULE_LIST_TABLE_32
        },
    ]
}

/// One `STACKFRAME64`'s addresses and parameters, before and after a 32-bit
/// build's masks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaskFrame {
    pub stack: u64,
    pub pc: u64,
    pub params: [u64; 4],
}

/// What `write_thread_trace()` does with one snapshot entry: whether this
/// pass traces the thread, and whether its trace is the report's main one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thread {
    pub traced: bool,
    pub crashed: bool,
}

/// `exception_handler()`: whether the filter lets the exception through
/// untouched - a debugger is present, or the filter is already running
/// (`inside`).
pub fn pass_on(debugger: bool, inside: bool) -> bool {
    report::pass_on(debugger, || inside)
}

/// `write_thread_trace()`: the crashed-thread test, then the two skips (not
/// this pass, another process), in the C's order.
pub fn thread_trace(
    first_pass: bool,
    thread_id: u32,
    owner_process_id: u32,
    current_thread_id: u32,
    current_process_id: u32,
) -> Thread {
    let crashed = report::is_crashed(thread_id, current_thread_id);
    let traced = report::in_pass(first_pass, crashed)
        && !report::other_process(owner_process_id, current_process_id);
    Thread {
        traced,
        crashed: crashed && traced,
    }
}

/// `walk_stack()`'s 32-bit build: the low 36 bits of the stack and PC
/// addresses, the low 32 of each parameter.
pub fn mask_frame(frame: MaskFrame) -> MaskFrame {
    let MaskFrame { stack, pc, params } = frame;
    let [param0, param1, param2, param3] = params;
    MaskFrame {
        stack: report::mask_address(stack),
        pc: report::mask_address(pc),
        params: [
            report::mask_param(param0),
            report::mask_param(param1),
            report::mask_param(param2),
            report::mask_param(param3),
        ],
    }
}
