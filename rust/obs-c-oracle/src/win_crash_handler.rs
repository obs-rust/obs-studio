//! `oracle_*` build of `libobs/obs-win-crash-handler-text.c.h`
//! (oracle/win_crash_handler_text.c), the crash report's text, renamed, on
//! the C dstr oracle. Every function appends to the `OracleDstr` and returns
//! nothing, so a parity test compares the dstr it leaves.

use core::ffi::{c_char, c_int, c_uint};

use crate::dstr::OracleDstr;

unsafe extern "C" {
    /// `void obs_win_crash_handler_header(struct dstr *str, unsigned int
    /// exception_code, const char *date_time, uint64_t fault_address, const
    /// char *module_name, const char *obs_version, const char *obs_bitness,
    /// int win_major, int win_minor, int win_build, const char *release_id,
    /// int win_revision, const char *windows_bitness, const char *cpu_info)`.
    pub fn oracle_obs_win_crash_handler_header(
        str: *mut OracleDstr,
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
    );
    /// `void obs_win_crash_handler_thread_banner(struct dstr *str, uint32_t
    /// thread_id, const char *thread_name, bool crashed, bool is_64_bit)`.
    pub fn oracle_obs_win_crash_handler_thread_banner(
        str: *mut OracleDstr,
        thread_id: u32,
        thread_name: *const c_char,
        crashed: bool,
        is_64_bit: bool,
    );
    /// `void obs_win_crash_handler_frame(struct dstr *str, bool is_64_bit,
    /// uint64_t stack, uint64_t pc, uint64_t arg0, uint64_t arg1, uint64_t
    /// arg2, uint64_t arg3, const char *module, const char *symbol, uint64_t
    /// symbol_offset)`.
    #[allow(clippy::too_many_arguments)]
    pub fn oracle_obs_win_crash_handler_frame(
        str: *mut OracleDstr,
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
    );
    /// `void obs_win_crash_handler_module_line(struct dstr *str, bool
    /// is_64_bit, uint64_t base, uint32_t size, const char *name)`.
    pub fn oracle_obs_win_crash_handler_module_line(
        str: *mut OracleDstr,
        is_64_bit: bool,
        base: u64,
        size: u32,
        name: *const c_char,
    );
    /// `void obs_win_crash_handler_module_list_header(struct dstr *str, bool
    /// is_64_bit)`.
    pub fn oracle_obs_win_crash_handler_module_list_header(str: *mut OracleDstr, is_64_bit: bool);
}
