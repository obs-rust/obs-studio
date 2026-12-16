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

use core::ffi::CStr;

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

/// One DbgHelp export `get_dbghelp_imports()` loads from dbghelp.dll, in
/// the C's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DbgHelpSymbol {
    SymInitialize,
    SymCleanup,
    SymSetOptions,
    SymFunctionTableAccess64,
    SymGetModuleBase64,
    SymFromAddrW,
    SymGetModuleInfo64,
    SymRefreshModuleList,
    StackWalk64,
    EnumerateLoadedModulesW64,
    MiniDumpWriteDump,
}

impl DbgHelpSymbol {
    /// Every symbol, in the C's load order.
    pub const ALL: [Self; 11] = [
        Self::SymInitialize,
        Self::SymCleanup,
        Self::SymSetOptions,
        Self::SymFunctionTableAccess64,
        Self::SymGetModuleBase64,
        Self::SymFromAddrW,
        Self::SymGetModuleInfo64,
        Self::SymRefreshModuleList,
        Self::StackWalk64,
        Self::EnumerateLoadedModulesW64,
        Self::MiniDumpWriteDump,
    ];

    /// The C's symbol index, 0 through 10.
    pub fn index(self) -> usize {
        match self {
            Self::SymInitialize => 0,
            Self::SymCleanup => 1,
            Self::SymSetOptions => 2,
            Self::SymFunctionTableAccess64 => 3,
            Self::SymGetModuleBase64 => 4,
            Self::SymFromAddrW => 5,
            Self::SymGetModuleInfo64 => 6,
            Self::SymRefreshModuleList => 7,
            Self::StackWalk64 => 8,
            Self::EnumerateLoadedModulesW64 => 9,
            Self::MiniDumpWriteDump => 10,
        }
    }

    /// The export's name as the C passes it to `GetProcAddress()`.
    pub fn name(self) -> &'static CStr {
        match self {
            Self::SymInitialize => c"SymInitialize",
            Self::SymCleanup => c"SymCleanup",
            Self::SymSetOptions => c"SymSetOptions",
            Self::SymFunctionTableAccess64 => c"SymFunctionTableAccess64",
            Self::SymGetModuleBase64 => c"SymGetModuleBase64",
            Self::SymFromAddrW => c"SymFromAddrW",
            Self::SymGetModuleInfo64 => c"SymGetModuleInfo64",
            Self::SymRefreshModuleList => c"SymRefreshModuleList",
            Self::StackWalk64 => c"StackWalk64",
            Self::EnumerateLoadedModulesW64 => c"EnumerateLoadedModulesW64",
            Self::MiniDumpWriteDump => c"MiniDumpWriteDump",
        }
    }
}

/// What `host_symbol_name()` resolved: the symbol's offset, flags and the
/// length of the name it wrote into the caller's buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub offset: u64,
    pub flags: u32,
    pub name_len: usize,
}

/// One entry of a toolhelp thread snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadEntry {
    pub thread_id: u32,
    pub owner_process_id: u32,
}

/// The filter's re-entry flag: set once the filter starts handling an
/// exception, and never reset (the C's `inside_handler`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gate {
    inside: bool,
}

impl Gate {
    /// A filter that has not run yet.
    pub const fn new() -> Self {
        Self { inside: false }
    }

    /// Whether the filter lets this exception on untouched: a debugger is
    /// present, or the filter is already running.
    pub fn pass_on(&self, debugger: bool) -> bool {
        pass_on(debugger, self.inside)
    }

    /// Marks the filter as running.
    pub fn enter(&mut self) {
        self.inside = true;
    }

    /// Whether the filter has started handling an exception.
    pub fn is_inside(&self) -> bool {
        self.inside
    }
}

/// Whether `initialize_crash_handler()` has installed the filter (the C's
/// `initialized`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InitGate {
    initialized: bool,
}

impl InitGate {
    /// A handler that has not installed its filter yet.
    pub const fn new() -> Self {
        Self { initialized: false }
    }

    /// Whether the filter still has to be installed.
    pub fn should_install(&self) -> bool {
        !self.initialized
    }

    /// Marks the filter as installed.
    pub fn mark_installed(&mut self) {
        self.initialized = true;
    }
}

/// The exception the filter returned `EXCEPTION_CONTINUE_SEARCH` for; the
/// value `ExceptionFilter()` returns is a LONG.
pub const EXCEPTION_CONTINUE_SEARCH: i32 = 0;

/// The Windows calls and buffers `obs-win-crash-handler.c.h` keeps at each
/// step of the filter. Each method is the call the C makes there; `Host` is
/// implemented by the FFI adapter on Windows and by a fake in tests.
pub trait Host {
    type Snapshot: Copy;
    type Thread: Copy;
    type Trace: Copy;
    type Exception: Copy;

    fn load_dbghelp(&mut self) -> bool;
    fn load_dbghelp_symbol(&mut self, symbol: DbgHelpSymbol) -> bool;
    fn begin_exception(&mut self, exception: Self::Exception);
    fn get_system_time(&mut self);
    fn exception_code(&mut self) -> u32;
    fn sym_set_options(&mut self);
    fn sym_initialize_called(&mut self) -> bool;
    fn sym_initialize(&mut self, invade: bool);
    fn sym_refresh_module_list(&mut self);
    fn alloc_sym_info(&mut self);
    fn has_sym_info(&mut self) -> bool;
    fn win_version(&mut self) -> WinVersion;
    fn open_processor_key(&mut self) -> bool;
    fn read_processor_name(&mut self, out: &mut [u8]) -> Option<usize>;
    fn close_processor_key(&mut self);
    fn main_trace(&self) -> Self::Trace;
    fn local_trace(&mut self) -> Self::Trace;
    fn instruction_ptr(&self, trace: Self::Trace) -> u64;
    fn init_instruction_data(&mut self, trace: Self::Trace);
    fn frame_pc(&self, trace: Self::Trace) -> u64;
    fn frame_values(&self, trace: Self::Trace) -> MaskFrame;
    fn set_frame_values(&mut self, trace: Self::Trace, frame: MaskFrame);
    fn stack_walk(&mut self, thread: Self::Thread, trace: Self::Trace) -> bool;
    fn module_name_for_address(&mut self, address: u64, out: &mut [u8]) -> usize;
    fn lowercase_name(&mut self, name: &mut [u8]);
    fn symbol_name(&mut self, address: u64, out: &mut [u8]) -> Option<Symbol>;
    fn enumerate_modules<F>(&mut self, visit: F)
    where
        F: FnMut(&mut Self, &[u8], u64, u32) -> bool;
    fn append_report(&mut self, text: &[u8]);
    fn append_module_list(&mut self, text: &[u8]);
    fn append_module_list_to_report(&mut self);
    fn bcrash(&mut self);
    fn current_thread_id(&self) -> u32;
    fn current_process_id(&self) -> u32;
    fn create_thread_snapshot(&mut self) -> Option<Self::Snapshot>;
    fn snapshot_first(&mut self, snapshot: Self::Snapshot) -> Option<ThreadEntry>;
    fn snapshot_next(&mut self, snapshot: Self::Snapshot) -> Option<ThreadEntry>;
    fn close_snapshot(&mut self, snapshot: Self::Snapshot);
    fn open_thread(&mut self, thread_id: u32) -> Option<Self::Thread>;
    fn close_thread(&mut self, thread: Self::Thread);
    fn read_thread_context(&mut self, thread: Self::Thread, trace: Self::Trace);
    fn thread_name(&mut self, thread: Self::Thread, out: &mut Vec<u8>) -> bool;
    fn release_thread_name(&mut self);
    fn date_time(&mut self, out: &mut [u8]) -> usize;
    fn is_64_bit(&mut self) -> bool;
    fn obs_version(&self) -> &'static [u8];
    fn release_id(&self) -> &'static [u8];
    fn windows_is_64_bit(&mut self) -> bool;
    fn is_debugger_present(&mut self) -> bool;
    fn install_filter(&mut self);
}

const MAX_PATH: usize = 260;
const HEADER_CAP: usize = 8192;
const CPU_QUERY_CAP: usize = 4096;
const CPU_ERROR: &[u8] = b"<unable to query>";

/// The faulting module's lowercased name from `enum_all_modules()`.
struct ModuleName {
    buf: [u8; MAX_PATH],
    len: usize,
}

impl ModuleName {
    fn bytes(&self) -> &[u8] {
        self.buf.get(..self.len).unwrap_or(&[])
    }
}

fn nul_terminated(bytes: &[u8]) -> &[u8] {
    match bytes.iter().position(|&byte| byte == 0) {
        Some(len) => bytes.get(..len).unwrap_or(&[]),
        None => bytes,
    }
}

fn get_dbghelp_imports<H: Host>(host: &mut H) -> bool {
    if !host.load_dbghelp() {
        return false;
    }
    for symbol in DbgHelpSymbol::ALL {
        if !host.load_dbghelp_symbol(symbol) {
            return false;
        }
    }
    true
}

fn init_sym_info<H: Host>(host: &mut H) {
    host.sym_set_options();
    if !host.sym_initialize_called() {
        host.sym_initialize(true);
    } else {
        host.sym_refresh_module_list();
    }
    host.alloc_sym_info();
}

fn init_cpu_info<'a, H: Host>(host: &mut H, buf: &'a mut [u8; CPU_QUERY_CAP]) -> Option<&'a [u8]> {
    if !host.open_processor_key() {
        return Some(CPU_ERROR);
    }
    let info = match host.read_processor_name(buf) {
        None => Some(CPU_ERROR),
        Some(0) => None,
        Some(len) => buf.get(..len),
    };
    host.close_processor_key();
    info
}

fn init_module_info<H: Host>(host: &mut H) -> Option<ModuleName> {
    let is_64_bit = host.is_64_bit();
    let mut matched = None;
    host.enumerate_modules(|host, name, base, size| {
        let trace = host.main_trace();
        if report::contains(host.instruction_ptr(trace), base, size) {
            let mut buf = [0u8; MAX_PATH];
            let limit = MAX_PATH.saturating_sub(1);
            let len = name.len().min(limit);
            if let (Some(dst), Some(src)) = (buf.get_mut(..len), name.get(..len)) {
                dst.copy_from_slice(src);
            }
            host.lowercase_name(&mut buf);
            matched = if len == 0 {
                None
            } else {
                Some(ModuleName { buf, len })
            };
        }
        let mut line = [0u8; 1024];
        if let Some(line_len) = module_line(&mut line, base, size, name, is_64_bit)
            && let Some(text) = line.get(..line_len)
        {
            host.append_module_list(text);
        }
        true
    });
    matched
}

fn write_header<H: Host>(
    host: &mut H,
    win_version: WinVersion,
    module_name: Option<&[u8]>,
    cpu_info: Option<&[u8]>,
) {
    let mut date_time = [0u8; 80];
    let date_len = host.date_time(&mut date_time);
    let date_time = date_time.get(..date_len).unwrap_or(&[]);
    let exception_code = host.exception_code();
    let main = host.main_trace();
    let fault_address = host.instruction_ptr(main);
    let obs_version = host.obs_version();
    let release_id = host.release_id();
    let windows_bitness: &[u8] = if host.windows_is_64_bit() {
        b"64"
    } else {
        b"32"
    };
    let obs_bitness: &[u8] = if host.is_64_bit() { b"64" } else { b"32" };
    let module_name = match module_name {
        Some(name) if !name.is_empty() => Some(name),
        _ => None,
    };
    let info = Header {
        exception_code,
        date_time,
        fault_address,
        module_name,
        obs_version,
        obs_bitness,
        win_version,
        release_id,
        windows_bitness,
        cpu_info,
    };
    let mut out = [0u8; HEADER_CAP];
    if let Some(len) = header(&mut out, &info)
        && let Some(text) = out.get(..len)
    {
        host.append_report(text);
    }
}

fn walk_stack<H: Host>(host: &mut H, thread: H::Thread, trace: H::Trace) -> bool {
    if !host.stack_walk(thread, trace) {
        return false;
    }
    let pc = host.frame_pc(trace);
    let mut module_buf = [0u8; MAX_PATH];
    let _ = host.module_name_for_address(pc, &mut module_buf);
    let module_bytes = nul_terminated(&module_buf);
    let module: &[u8] = if module_bytes.is_empty() {
        b"<unknown>"
    } else {
        let start = match module_bytes.iter().rposition(|&byte| byte == b'\\') {
            Some(pos) => pos.saturating_add(1),
            None => 0,
        };
        module_bytes.get(start..).unwrap_or(&[])
    };

    let mut symbol_buf = [0u8; 256];
    let resolved = if host.has_sym_info() {
        host.symbol_name(pc, &mut symbol_buf)
    } else {
        None
    };
    let mut values = host.frame_values(trace);
    let is_64_bit = host.is_64_bit();
    if !is_64_bit {
        values = mask_frame(values);
        host.set_frame_values(trace, values);
    }
    let (symbol, symbol_offset) = match resolved {
        Some(symbol) if report::names_symbol(symbol.flags) => {
            (symbol_buf.get(..symbol.name_len), symbol.offset)
        }
        Some(symbol) => (None, symbol.offset),
        None => (None, 0),
    };
    let info = Frame {
        stack: values.stack,
        pc: values.pc,
        args: values.params,
        module,
        symbol,
        symbol_offset,
    };
    let mut line = [0u8; 1024];
    if let Some(len) = frame(&mut line, &info, is_64_bit)
        && let Some(text) = line.get(..len)
    {
        host.append_report(text);
    }
    true
}

fn write_thread_trace<H: Host>(
    host: &mut H,
    thread_id: u32,
    owner_process_id: u32,
    first_thread: bool,
) {
    let thread = thread_trace(
        first_thread,
        thread_id,
        owner_process_id,
        host.current_thread_id(),
        host.current_process_id(),
    );
    if !thread.traced {
        return;
    }
    let Some(handle) = host.open_thread(thread_id) else {
        return;
    };
    let trace = host.local_trace();
    host.read_thread_context(handle, trace);
    host.init_instruction_data(trace);

    let mut thread_name = Vec::new();
    let named = host.thread_name(handle, &mut thread_name);
    if named && report::name_prefix(thread_name.len()) {
        thread_name.insert(0, b' ');
    }
    let is_64_bit = host.is_64_bit();
    let mut banner = vec![0u8; thread_name.len().saturating_add(256)];
    let name = if named {
        Some(thread_name.as_slice())
    } else {
        None
    };
    if let Some(len) = thread_banner(&mut banner, thread_id, name, thread.crashed, is_64_bit)
        && let Some(text) = banner.get(..len)
    {
        host.append_report(text);
    }
    host.release_thread_name();

    let stack_trace = if thread.crashed {
        host.main_trace()
    } else {
        trace
    };
    while walk_stack(host, handle, stack_trace) {}
    host.close_thread(handle);
}

fn write_thread_pass<H: Host>(host: &mut H, snapshot: H::Snapshot, first: bool) {
    let mut entry = host.snapshot_first(snapshot);
    while let Some(current) = entry {
        write_thread_trace(host, current.thread_id, current.owner_process_id, first);
        entry = host.snapshot_next(snapshot);
    }
}

fn write_thread_traces<H: Host>(host: &mut H) {
    let Some(snapshot) = host.create_thread_snapshot() else {
        return;
    };
    write_thread_pass(host, snapshot, true);
    write_thread_pass(host, snapshot, false);
    host.close_snapshot(snapshot);
}

fn write_module_list<H: Host>(host: &mut H) {
    let [prefix, table] = module_list_header(host.is_64_bit());
    host.append_report(prefix);
    host.append_report(table);
    host.append_module_list_to_report();
}

/// `handle_exception()`: everything the filter does once it has let this
/// exception in, up to appending the module list.
pub fn handle_exception<H: Host>(host: &mut H, exception: H::Exception) {
    if !get_dbghelp_imports(host) {
        return;
    }
    host.begin_exception(exception);
    host.get_system_time();
    init_sym_info(host);
    let win_version = host.win_version();
    let mut cpu_buf = [0u8; CPU_QUERY_CAP];
    let cpu_info = init_cpu_info(host, &mut cpu_buf);
    let main = host.main_trace();
    host.init_instruction_data(main);
    let module_name = init_module_info(host);
    write_header(
        host,
        win_version,
        module_name.as_ref().map(ModuleName::bytes),
        cpu_info,
    );
    write_thread_traces(host);
    write_module_list(host);
}

/// `exception_handler()`: whether a debugger is present or the filter is
/// already running, then the report and `bcrash()`.
pub fn exception_handler<H: Host>(host: &mut H, exception: H::Exception, gate: &mut Gate) -> i32 {
    let debugger = host.is_debugger_present();
    if gate.pass_on(debugger) {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    gate.enter();
    handle_exception(host, exception);
    host.bcrash();
    0
}

/// `initialize_crash_handler()`: install the filter once.
pub fn initialize_crash_handler<H: Host>(host: &mut H, init: &mut InitGate) {
    if init.should_install() {
        host.install_filter();
        init.mark_installed();
    }
}
