//! C ABI for the Windows crash handler: the body, the report text and the
//! decisions of `obs-win-crash-handler.c.h`.
//!
//! The body is the safe core in [`crate::win_crash_handler`]. In the hybrid
//! build `libobs/obs-win-crash-handler-trampoline.c.h` owns the exception
//! filter Windows registers and calls
//! [`obs_win_crash_handler_exception_handler()`], which runs the core over the
//! C state in `obs-win-crash-handler-adapter.h`; `initialize_crash_handler()`
//! is the matching hidden entry for the one-time filter install. The C
//! reference keeps `libobs/obs-win-crash-handler.c.h` and its static adapter
//! calls, so these two entries exist only on Windows.
//!
//! The five text shims format into a heap buffer sized to their strings with
//! the safe core, which allocates nothing, then make the C's `dstr_catf()`
//! append as one `dstr_ncat()` of the same bytes (the module-list header as
//! the C's two `dstr_cat()`s), so the array grows at the original point and to
//! the same capacity. The three decision shims take and return plain values.
//! All eight stay hidden (`rust-hidden.d`), as do the two body entries.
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

/// The hybrid build's C-to-Rust entries (#6802) and the adapter host that
/// answers the safe core's steps from the C handler state.
#[cfg(windows)]
mod adapter {
    use core::ffi::{c_char, c_int, c_void};
    use core::{ptr, slice};

    use super::obs_win_crash_handler_frame;
    use crate::ffi::module_paths::bytes;
    use crate::win_crash_handler::{
        self as body, DbgHelpSymbol, Gate, Host, InitGate, MaskFrame, Symbol, ThreadEntry,
        WinVersion,
    };

    /// The C `struct exception_handler_data *` of the current filter, opaque
    /// to Rust: every field is read and written by the adapter in C.
    #[derive(Clone, Copy)]
    struct AdapterHost {
        data: *mut c_void,
    }

    /// The callback state passed through `enumerate_modules()`'s C wrapper.
    struct Visit<'a, F> {
        host: AdapterHost,
        visit: &'a mut F,
    }

    unsafe extern "C" {
        fn obs_win_crash_handler_host_load_dbghelp(data: *mut c_void) -> bool;
        fn obs_win_crash_handler_host_load_dbghelp_symbol(
            data: *mut c_void,
            symbol: u32,
            name: *const c_char,
        ) -> bool;
        fn obs_win_crash_handler_host_begin_exception(data: *mut c_void, exception: *mut c_void);
        fn obs_win_crash_handler_host_get_system_time(data: *mut c_void);
        fn obs_win_crash_handler_host_exception_code(data: *mut c_void) -> u32;
        fn obs_win_crash_handler_host_sym_set_options(data: *mut c_void);
        fn obs_win_crash_handler_host_sym_initialize_called() -> bool;
        fn obs_win_crash_handler_host_sym_initialize(data: *mut c_void, invade: bool);
        fn obs_win_crash_handler_host_sym_refresh_module_list(data: *mut c_void);
        fn obs_win_crash_handler_host_alloc_sym_info(data: *mut c_void);
        fn obs_win_crash_handler_host_has_sym_info(data: *mut c_void) -> bool;
        fn obs_win_crash_handler_host_win_version(
            data: *mut c_void,
            major: *mut i32,
            minor: *mut i32,
            build: *mut i32,
            revis: *mut i32,
        );
        fn obs_win_crash_handler_host_open_processor_key(data: *mut c_void) -> bool;
        fn obs_win_crash_handler_host_read_processor_name(
            data: *mut c_void,
            out: *mut *const c_char,
            len: *mut usize,
        ) -> bool;
        fn obs_win_crash_handler_host_close_processor_key(data: *mut c_void);
        fn obs_win_crash_handler_host_main_trace(data: *mut c_void) -> *mut c_void;
        fn obs_win_crash_handler_host_local_trace(data: *mut c_void) -> *mut c_void;
        fn obs_win_crash_handler_host_instruction_ptr(trace: *mut c_void) -> u64;
        fn obs_win_crash_handler_host_init_instruction_data(trace: *mut c_void);
        fn obs_win_crash_handler_host_frame_pc(trace: *mut c_void) -> u64;
        fn obs_win_crash_handler_host_frame_values(
            trace: *mut c_void,
        ) -> obs_win_crash_handler_frame;
        fn obs_win_crash_handler_host_set_frame_values(
            trace: *mut c_void,
            frame: obs_win_crash_handler_frame,
        );
        fn obs_win_crash_handler_host_stack_walk(
            data: *mut c_void,
            thread: *mut c_void,
            trace: *mut c_void,
        ) -> bool;
        fn obs_win_crash_handler_host_module_name_for_address(
            data: *mut c_void,
            address: u64,
            out: *mut c_char,
            cap: usize,
        ) -> usize;
        fn obs_win_crash_handler_host_lowercase_name(data: *mut c_void, name: *mut c_char);
        fn obs_win_crash_handler_host_symbol_name(
            data: *mut c_void,
            pc: u64,
            out: *mut c_char,
            cap: usize,
            offset: *mut u64,
            flags: *mut u32,
            name_len: *mut usize,
        ) -> bool;
        fn obs_win_crash_handler_host_enumerate_modules(
            data: *mut c_void,
            visit: unsafe extern "C" fn(*const c_char, usize, u64, u32, *mut c_void) -> bool,
            ctx: *mut c_void,
        );
        fn obs_win_crash_handler_host_append_report(
            data: *mut c_void,
            bytes: *const c_char,
            len: usize,
        );
        fn obs_win_crash_handler_host_append_module_list(
            data: *mut c_void,
            bytes: *const c_char,
            len: usize,
        );
        fn obs_win_crash_handler_host_append_module_list_to_report(data: *mut c_void);
        fn obs_win_crash_handler_host_bcrash(data: *mut c_void);
        fn obs_win_crash_handler_host_current_thread_id() -> u32;
        fn obs_win_crash_handler_host_current_process_id() -> u32;
        fn obs_win_crash_handler_host_create_thread_snapshot() -> *mut c_void;
        fn obs_win_crash_handler_host_snapshot_first(
            data: *mut c_void,
            snapshot: *mut c_void,
            thread_id: *mut u32,
            owner_process_id: *mut u32,
        ) -> bool;
        fn obs_win_crash_handler_host_snapshot_next(
            data: *mut c_void,
            snapshot: *mut c_void,
            thread_id: *mut u32,
            owner_process_id: *mut u32,
        ) -> bool;
        fn obs_win_crash_handler_host_close_snapshot(snapshot: *mut c_void);
        fn obs_win_crash_handler_host_open_thread(thread_id: u32) -> *mut c_void;
        fn obs_win_crash_handler_host_close_thread(thread: *mut c_void);
        fn obs_win_crash_handler_host_read_thread_context(thread: *mut c_void, trace: *mut c_void);
        fn obs_win_crash_handler_host_thread_name(
            data: *mut c_void,
            thread: *mut c_void,
            out: *mut *const c_char,
            len: *mut usize,
        ) -> bool;
        fn obs_win_crash_handler_host_release_thread_name(data: *mut c_void);
        fn obs_win_crash_handler_host_date_time(
            data: *mut c_void,
            out: *mut c_char,
            cap: usize,
        ) -> usize;
        fn obs_win_crash_handler_host_obs_version() -> *const c_char;
        fn obs_win_crash_handler_host_release_id() -> *const c_char;
        fn obs_win_crash_handler_host_is_64_bit() -> bool;
        fn obs_win_crash_handler_host_windows_is_64_bit() -> bool;
        fn obs_win_crash_handler_host_is_debugger_present(data: *mut c_void) -> bool;
        fn obs_win_crash_handler_host_install_filter();
    }

    /// One C `enumerate_loaded_modules64()` callback: rebuilds the visit state
    /// and hands the UTF-8 module name to the safe core's visitor.
    unsafe extern "C" fn visit_module<F>(
        name: *const c_char,
        len: usize,
        base: u64,
        size: u32,
        ctx: *mut c_void,
    ) -> bool
    where
        F: FnMut(&mut AdapterHost, &[u8], u64, u32) -> bool,
    {
        // SAFETY: `ctx` is the `Visit` on `enumerate_modules()`'s stack, live
        // for the whole C enumeration, and `F` is its concrete visitor type.
        let visit = unsafe { &mut *ctx.cast::<Visit<'_, F>>() };
        let name = if name.is_null() {
            &[][..]
        } else {
            // SAFETY: the adapter passes its UTF-8 copy and matching length.
            unsafe { slice::from_raw_parts(name.cast::<u8>(), len) }
        };
        (visit.visit)(&mut visit.host, name, base, size)
    }

    /// The C filter's `inside_handler` (set once, never cleared) and
    /// `initialize_crash_handler()`'s `initialized` latch. Only the handler
    /// thread touches them, as in the C's unsynchronized globals.
    static mut INSIDE_HANDLER: Gate = Gate::new();
    static mut INITIALIZED: InitGate = InitGate::new();

    /// `LONG obs_win_crash_handler_exception_handler(struct
    /// exception_handler_data *data, PEXCEPTION_POINTERS exception)`,
    /// called by the filter in `obs-win-crash-handler-trampoline.c.h`.
    ///
    /// # Safety
    ///
    /// `data` is the zeroed C `exception_handler_data` owned by the caller and
    /// `exception` is the Windows `PEXCEPTION_POINTERS` being dispatched.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn obs_win_crash_handler_exception_handler(
        data: *mut c_void,
        exception: *mut c_void,
    ) -> c_int {
        let mut host = AdapterHost { data };
        // SAFETY: the filter runs on one thread at a time (the gate rejects
        // re-entry) and Thread Local Storage is not involved.
        let gate_ptr = &raw mut INSIDE_HANDLER;
        let gate = unsafe { &mut *gate_ptr };
        body::exception_handler(&mut host, exception, gate)
    }

    /// `void initialize_crash_handler(void)`: installs the hybrid's filter
    /// once, as the C reference does.
    #[unsafe(no_mangle)]
    pub extern "C" fn initialize_crash_handler() {
        let mut host = AdapterHost {
            data: ptr::null_mut(),
        };
        // SAFETY: `initialize_crash_handler()` runs during libobs start-up,
        // before the filter can run.
        let init_ptr = &raw mut INITIALIZED;
        let init = unsafe { &mut *init_ptr };
        body::initialize_crash_handler(&mut host, init);
    }

    impl Host for AdapterHost {
        type Snapshot = *mut c_void;
        type Thread = *mut c_void;
        type Trace = *mut c_void;
        type Exception = *mut c_void;

        fn load_dbghelp(&mut self) -> bool {
            // SAFETY: `self.data` is the live handler state from the
            // trampoline or the initialize entry's callback.
            unsafe { obs_win_crash_handler_host_load_dbghelp(self.data) }
        }

        fn load_dbghelp_symbol(&mut self, symbol: DbgHelpSymbol) -> bool {
            // SAFETY: `self.data` is live and `symbol.name()` is static.
            unsafe {
                obs_win_crash_handler_host_load_dbghelp_symbol(
                    self.data,
                    symbol.index() as u32,
                    symbol.name().as_ptr(),
                )
            }
        }

        fn begin_exception(&mut self, exception: Self::Exception) {
            // SAFETY: `self.data` is live and `exception` is the pointer
            // handed to the filter.
            unsafe { obs_win_crash_handler_host_begin_exception(self.data, exception) };
        }

        fn get_system_time(&mut self) {
            // SAFETY: `self.data` is live.
            unsafe { obs_win_crash_handler_host_get_system_time(self.data) };
        }

        fn exception_code(&mut self) -> u32 {
            // SAFETY: `self.data` is live and has begun this exception.
            unsafe { obs_win_crash_handler_host_exception_code(self.data) }
        }

        fn sym_set_options(&mut self) {
            // SAFETY: `self.data` is live.
            unsafe { obs_win_crash_handler_host_sym_set_options(self.data) };
        }

        fn sym_initialize_called(&mut self) -> bool {
            // SAFETY: the adapter reads only its process-wide DbgHelp flag.
            unsafe { obs_win_crash_handler_host_sym_initialize_called() }
        }

        fn sym_initialize(&mut self, invade: bool) {
            // SAFETY: `self.data` is live.
            unsafe { obs_win_crash_handler_host_sym_initialize(self.data, invade) };
        }

        fn sym_refresh_module_list(&mut self) {
            // SAFETY: `self.data` is live.
            unsafe { obs_win_crash_handler_host_sym_refresh_module_list(self.data) };
        }

        fn alloc_sym_info(&mut self) {
            // SAFETY: `self.data` is live.
            unsafe { obs_win_crash_handler_host_alloc_sym_info(self.data) };
        }

        fn has_sym_info(&mut self) -> bool {
            // SAFETY: `self.data` is live.
            unsafe { obs_win_crash_handler_host_has_sym_info(self.data) }
        }

        fn win_version(&mut self) -> WinVersion {
            let mut major = 0;
            let mut minor = 0;
            let mut build = 0;
            let mut revision = 0;
            // SAFETY: `self.data` is live and every out pointer is valid.
            unsafe {
                obs_win_crash_handler_host_win_version(
                    self.data,
                    &mut major,
                    &mut minor,
                    &mut build,
                    &mut revision,
                )
            };
            WinVersion {
                major,
                minor,
                build,
                revision,
            }
        }

        fn open_processor_key(&mut self) -> bool {
            // SAFETY: `self.data` is live.
            unsafe { obs_win_crash_handler_host_open_processor_key(self.data) }
        }

        fn read_processor_name(&mut self, out: &mut [u8]) -> Option<usize> {
            let mut name: *const c_char = ptr::null();
            let mut len = 0usize;
            // SAFETY: `self.data` is live and both out pointers are valid.
            let ok = unsafe {
                obs_win_crash_handler_host_read_processor_name(self.data, &mut name, &mut len)
            };
            if !ok {
                return None;
            }
            if len == 0 {
                return Some(0);
            }
            if name.is_null() {
                return None;
            }
            let len = len.min(out.len());
            // SAFETY: the adapter returned `len` readable UTF-8 bytes and
            // `out` has room for the clamped length.
            unsafe { ptr::copy_nonoverlapping(name.cast::<u8>(), out.as_mut_ptr(), len) };
            Some(len)
        }

        fn close_processor_key(&mut self) {
            // SAFETY: `self.data` is live and has an open processor key.
            unsafe { obs_win_crash_handler_host_close_processor_key(self.data) };
        }

        fn main_trace(&self) -> Self::Trace {
            // SAFETY: `self.data` is live.
            unsafe { obs_win_crash_handler_host_main_trace(self.data) }
        }

        fn local_trace(&mut self) -> Self::Trace {
            // SAFETY: `self.data` is live; the adapter clears the local trace.
            unsafe { obs_win_crash_handler_host_local_trace(self.data) }
        }

        fn instruction_ptr(&self, trace: Self::Trace) -> u64 {
            // SAFETY: `trace` is a live stack trace from this host.
            unsafe { obs_win_crash_handler_host_instruction_ptr(trace) }
        }

        fn init_instruction_data(&mut self, trace: Self::Trace) {
            // SAFETY: `trace` is a live stack trace from this host.
            unsafe { obs_win_crash_handler_host_init_instruction_data(trace) };
        }

        fn frame_pc(&self, trace: Self::Trace) -> u64 {
            // SAFETY: `trace` is a live stack trace from this host.
            unsafe { obs_win_crash_handler_host_frame_pc(trace) }
        }

        fn frame_values(&self, trace: Self::Trace) -> MaskFrame {
            // SAFETY: `trace` is a live stack trace from this host.
            let frame = unsafe { obs_win_crash_handler_host_frame_values(trace) };
            MaskFrame {
                stack: frame.stack,
                pc: frame.pc,
                params: frame.params,
            }
        }

        fn set_frame_values(&mut self, trace: Self::Trace, frame: MaskFrame) {
            let frame = obs_win_crash_handler_frame {
                stack: frame.stack,
                pc: frame.pc,
                params: frame.params,
            };
            // SAFETY: `trace` is a live stack trace from this host.
            unsafe { obs_win_crash_handler_host_set_frame_values(trace, frame) };
        }

        fn stack_walk(&mut self, thread: Self::Thread, trace: Self::Trace) -> bool {
            // SAFETY: `self.data` is live and both handles come from it.
            unsafe { obs_win_crash_handler_host_stack_walk(self.data, thread, trace) }
        }

        fn module_name_for_address(&mut self, address: u64, out: &mut [u8]) -> usize {
            // SAFETY: `self.data` is live and `out` is a writable buffer of
            // `out.len()` bytes.
            unsafe {
                obs_win_crash_handler_host_module_name_for_address(
                    self.data,
                    address,
                    out.as_mut_ptr().cast(),
                    out.len(),
                )
            }
        }

        fn lowercase_name(&mut self, name: &mut [u8]) {
            if name.is_empty() {
                return;
            }
            // SAFETY: `self.data` is live and the core's buffer is
            // NUL-terminated.
            unsafe {
                obs_win_crash_handler_host_lowercase_name(self.data, name.as_mut_ptr().cast())
            };
        }

        fn symbol_name(&mut self, address: u64, out: &mut [u8]) -> Option<Symbol> {
            let mut offset = 0u64;
            let mut flags = 0u32;
            let mut name_len = 0usize;
            // SAFETY: `self.data` is live, `out` is writable and the three
            // scalar pointers are valid.
            let ok = unsafe {
                obs_win_crash_handler_host_symbol_name(
                    self.data,
                    address,
                    out.as_mut_ptr().cast(),
                    out.len(),
                    &mut offset,
                    &mut flags,
                    &mut name_len,
                )
            };
            ok.then_some(Symbol {
                offset,
                flags,
                name_len: name_len.min(out.len()),
            })
        }

        fn enumerate_modules<F>(&mut self, mut visit: F)
        where
            F: FnMut(&mut Self, &[u8], u64, u32) -> bool,
        {
            let mut state = Visit {
                host: *self,
                visit: &mut visit,
            };
            // SAFETY: `self.data` is live; `visit_module::<F>` plus `state`
            // are the adapter's callback and context for this call.
            unsafe {
                obs_win_crash_handler_host_enumerate_modules(
                    self.data,
                    visit_module::<F>,
                    (&raw mut state).cast(),
                )
            };
        }

        fn append_report(&mut self, text: &[u8]) {
            if text.is_empty() {
                return;
            }
            // SAFETY: `self.data` is live and `text` holds `text.len()` bytes.
            unsafe {
                obs_win_crash_handler_host_append_report(
                    self.data,
                    text.as_ptr().cast(),
                    text.len(),
                )
            };
        }

        fn append_module_list(&mut self, text: &[u8]) {
            if text.is_empty() {
                return;
            }
            // SAFETY: `self.data` is live and `text` holds `text.len()` bytes.
            unsafe {
                obs_win_crash_handler_host_append_module_list(
                    self.data,
                    text.as_ptr().cast(),
                    text.len(),
                )
            };
        }

        fn append_module_list_to_report(&mut self) {
            // SAFETY: `self.data` is live.
            unsafe { obs_win_crash_handler_host_append_module_list_to_report(self.data) };
        }

        fn bcrash(&mut self) {
            // SAFETY: `self.data` is live and its report was built.
            unsafe { obs_win_crash_handler_host_bcrash(self.data) };
        }

        fn current_thread_id(&self) -> u32 {
            // SAFETY: the adapter reads no state beyond the current thread.
            unsafe { obs_win_crash_handler_host_current_thread_id() }
        }

        fn current_process_id(&self) -> u32 {
            // SAFETY: the adapter reads no state beyond the current process.
            unsafe { obs_win_crash_handler_host_current_process_id() }
        }

        fn create_thread_snapshot(&mut self) -> Option<Self::Snapshot> {
            // SAFETY: the adapter opens a snapshot and returns null on
            // failure.
            let snapshot = unsafe { obs_win_crash_handler_host_create_thread_snapshot() };
            (!snapshot.is_null()).then_some(snapshot)
        }

        fn snapshot_first(&mut self, snapshot: Self::Snapshot) -> Option<ThreadEntry> {
            let mut thread_id = 0u32;
            let mut owner_process_id = 0u32;
            // SAFETY: `self.data` holds the snapshot state and `snapshot` is
            // live; every out pointer is valid.
            let ok = unsafe {
                obs_win_crash_handler_host_snapshot_first(
                    self.data,
                    snapshot,
                    &mut thread_id,
                    &mut owner_process_id,
                )
            };
            ok.then_some(ThreadEntry {
                thread_id,
                owner_process_id,
            })
        }

        fn snapshot_next(&mut self, snapshot: Self::Snapshot) -> Option<ThreadEntry> {
            let mut thread_id = 0u32;
            let mut owner_process_id = 0u32;
            // SAFETY: `self.data` holds the snapshot state and `snapshot` is
            // live; every out pointer is valid.
            let ok = unsafe {
                obs_win_crash_handler_host_snapshot_next(
                    self.data,
                    snapshot,
                    &mut thread_id,
                    &mut owner_process_id,
                )
            };
            ok.then_some(ThreadEntry {
                thread_id,
                owner_process_id,
            })
        }

        fn close_snapshot(&mut self, snapshot: Self::Snapshot) {
            // SAFETY: `snapshot` was opened by this host.
            unsafe { obs_win_crash_handler_host_close_snapshot(snapshot) };
        }

        fn open_thread(&mut self, thread_id: u32) -> Option<Self::Thread> {
            // SAFETY: the adapter opens the thread and returns null on
            // failure.
            let thread = unsafe { obs_win_crash_handler_host_open_thread(thread_id) };
            (!thread.is_null()).then_some(thread)
        }

        fn close_thread(&mut self, thread: Self::Thread) {
            // SAFETY: `thread` was opened by this host.
            unsafe { obs_win_crash_handler_host_close_thread(thread) };
        }

        fn read_thread_context(&mut self, thread: Self::Thread, trace: Self::Trace) {
            // SAFETY: `thread` is live and `trace` is the local trace.
            unsafe { obs_win_crash_handler_host_read_thread_context(thread, trace) };
        }

        fn thread_name(&mut self, thread: Self::Thread, out: &mut Vec<u8>) -> bool {
            let mut name: *const c_char = ptr::null();
            let mut len = 0usize;
            // SAFETY: `self.data` is live, `thread` is live, and both out
            // pointers are valid.
            let named = unsafe {
                obs_win_crash_handler_host_thread_name(self.data, thread, &mut name, &mut len)
            };
            if !named {
                return false;
            }
            out.clear();
            if len != 0 && !name.is_null() {
                // SAFETY: the adapter returned `len` readable UTF-8 bytes in
                // its thread-name dstr.
                let name = unsafe { slice::from_raw_parts(name.cast::<u8>(), len) };
                out.extend_from_slice(name);
            }
            true
        }

        fn release_thread_name(&mut self) {
            // SAFETY: `self.data` is live.
            unsafe { obs_win_crash_handler_host_release_thread_name(self.data) };
        }

        fn date_time(&mut self, out: &mut [u8]) -> usize {
            // SAFETY: `self.data` is live and `out` is writable for
            // `out.len()` bytes.
            let len = unsafe {
                obs_win_crash_handler_host_date_time(self.data, out.as_mut_ptr().cast(), out.len())
            };
            len.min(out.len())
        }

        fn is_64_bit(&mut self) -> bool {
            // SAFETY: the adapter reads only `sizeof(void *)`.
            unsafe { obs_win_crash_handler_host_is_64_bit() }
        }

        fn obs_version(&self) -> &'static [u8] {
            // SAFETY: the adapter returns the NUL-terminated OBS_VERSION
            // literal.
            unsafe { bytes(obs_win_crash_handler_host_obs_version()) }.unwrap_or(&[])
        }

        fn release_id(&self) -> &'static [u8] {
            // SAFETY: the adapter returns a static NUL-terminated release id.
            unsafe { bytes(obs_win_crash_handler_host_release_id()) }.unwrap_or(&[])
        }

        fn windows_is_64_bit(&mut self) -> bool {
            // SAFETY: the adapter queries the process bitness.
            unsafe { obs_win_crash_handler_host_windows_is_64_bit() }
        }

        fn is_debugger_present(&mut self) -> bool {
            // SAFETY: `self.data` is live even in the initialize entry.
            unsafe { obs_win_crash_handler_host_is_debugger_present(self.data) }
        }

        fn install_filter(&mut self) {
            // SAFETY: installs the C filter and touches no handler state.
            unsafe { obs_win_crash_handler_host_install_filter() };
        }
    }
}
