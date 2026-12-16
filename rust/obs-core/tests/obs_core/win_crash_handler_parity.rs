//! Tier 3: `obs_core::win_crash_handler` against the original C.
//!
//! `obs-c-oracle` compiles the unchanged `libobs/obs-win-crash-handler-text.c.h`
//! with its five functions renamed `oracle_*` (it takes no Windows type, so
//! every host builds it), on the original `util/dstr.c` and `util/dstr-libc.c`.
//! Every case runs the Rust shim, the C and the safe core on the same input
//! and compares the results exactly: each `struct dstr` as its array's
//! null-ness, `len`, `capacity` and the `len` bytes of its array.
//!
//! - the 13 unchanged C cases, both widths, NULL module/CPU/thread name,
//!   symbol present and absent, and the 2^64 module wrap;
//! - module-list prefixes at and past the lengths where the C's two appends
//!   grow the array differently from one, so a shim that appended once fails;
//! - proptests over arbitrary integers and non-NUL byte strings, each into a
//!   fresh dstr and into one that already holds a prefix;
//! - a NULL `str` for every shim, which must do nothing.
//!
//! The C's `dstr_catf()` and the shim's `dstr_ncat()` ensure the same
//! capacity for the same bytes, so the compared capacity pins the original
//! allocation point.

use std::ffi::{CString, c_char};
use std::ptr;

use obs_c_oracle::dstr::{OracleDstr, oracle_dstr_copy};
use obs_c_oracle::win_crash_handler as oracle;
use obs_core::ffi::win_crash_handler as shim;
use obs_core::win_crash_handler::{self as text, Frame, Header, WinVersion};
use obs_util::ffi::bmem::bfree;
use obs_util::ffi::dstr::{dstr, dstr_copy};
use proptest::prelude::*;

const CAP: usize = 12 * 1024;

#[derive(Debug, PartialEq, Eq)]
struct State {
    null: bool,
    len: usize,
    capacity: usize,
    bytes: Vec<u8>,
}

fn state(array: *const c_char, len: usize, capacity: usize) -> State {
    let null = array.is_null();
    let bytes = if null || len == 0 {
        Vec::new()
    } else {
        // SAFETY: a non-null dstr array holds `len` bytes.
        unsafe { std::slice::from_raw_parts(array.cast::<u8>(), len) }.to_vec()
    };
    State {
        null,
        len,
        capacity,
        bytes,
    }
}

fn c_string(bytes: &[u8]) -> CString {
    CString::new(bytes).expect("no NUL")
}

fn shim_dstr(prefix: Option<&[u8]>) -> dstr {
    let mut d = dstr {
        array: ptr::null_mut(),
        len: 0,
        capacity: 0,
    };
    if let Some(prefix) = prefix {
        let p = c_string(prefix);
        // SAFETY: `d` is a valid dstr and `p` is NUL-terminated.
        unsafe { dstr_copy(&raw mut d, p.as_ptr()) };
    }
    d
}

fn oracle_dstr(prefix: Option<&[u8]>) -> OracleDstr {
    let mut d = OracleDstr {
        array: ptr::null_mut(),
        len: 0,
        capacity: 0,
    };
    if let Some(prefix) = prefix {
        let p = c_string(prefix);
        // SAFETY: `d` is a valid dstr and `p` is NUL-terminated.
        unsafe { oracle_dstr_copy(&raw mut d, p.as_ptr()) };
    }
    d
}

fn take_shim(d: dstr) -> State {
    let s = state(d.array, d.len, d.capacity);
    // SAFETY: the array is null or bmalloc'd by dstr_copy()/dstr_ncat().
    unsafe { bfree(d.array.cast()) };
    s
}

fn take_oracle(d: OracleDstr) -> State {
    let s = state(d.array, d.len, d.capacity);
    // SAFETY: the C dstr oracle allocates with the same bmalloc.
    unsafe { bfree(d.array.cast()) };
    s
}

fn prefix_ptr(s: &Option<CString>) -> *const c_char {
    s.as_ref().map_or(ptr::null(), |s| s.as_ptr())
}

fn check_header(case: &HeaderCase<'_>, prefix: Option<&[u8]>) {
    let date_time = c_string(case.date_time);
    let module = case.module_name.map(c_string);
    let version = c_string(case.obs_version);
    let obs_bitness = c_string(case.obs_bitness);
    let release = case.release_id.map(c_string);
    let windows_bitness = c_string(case.windows_bitness);
    let cpu = case.cpu_info.map(c_string);
    let (major, minor, build, revision) = (
        case.win_version.major,
        case.win_version.minor,
        case.win_version.build,
        case.win_version.revision,
    );

    let mut c = oracle_dstr(prefix);
    // SAFETY: every pointer is null or NUL-terminated and `c` is valid.
    unsafe {
        oracle::oracle_obs_win_crash_handler_header(
            &raw mut c,
            case.exception_code,
            date_time.as_ptr(),
            case.fault_address,
            prefix_ptr(&module),
            version.as_ptr(),
            obs_bitness.as_ptr(),
            major,
            minor,
            build,
            prefix_ptr(&release),
            revision,
            windows_bitness.as_ptr(),
            prefix_ptr(&cpu),
        )
    };
    let c_state = take_oracle(c);

    let mut r = shim_dstr(prefix);
    // SAFETY: the same pointers, valid for the call.
    unsafe {
        shim::obs_win_crash_handler_header(
            &raw mut r,
            case.exception_code,
            date_time.as_ptr(),
            case.fault_address,
            prefix_ptr(&module),
            version.as_ptr(),
            obs_bitness.as_ptr(),
            major,
            minor,
            build,
            prefix_ptr(&release),
            revision,
            windows_bitness.as_ptr(),
            prefix_ptr(&cpu),
        )
    };
    let r_state = take_shim(r);
    assert_eq!(
        r_state, c_state,
        "header {:?} after {prefix:?}",
        case.date_time
    );

    let header = Header {
        exception_code: case.exception_code,
        date_time: case.date_time,
        fault_address: case.fault_address,
        module_name: case.module_name,
        obs_version: case.obs_version,
        obs_bitness: case.obs_bitness,
        win_version: case.win_version,
        release_id: case.release_id.unwrap_or(b"(null)"),
        windows_bitness: case.windows_bitness,
        cpu_info: case.cpu_info,
    };
    let mut out = [0u8; CAP];
    let len = text::header(&mut out, &header).expect("fits");
    let start = prefix.map_or(0, <[u8]>::len);
    assert_eq!(&out[..len], &c_state.bytes[start..], "core header");
}

fn check_thread_banner(
    thread_id: u32,
    name: Option<&[u8]>,
    crashed: bool,
    is_64_bit: bool,
    prefix: Option<&[u8]>,
) {
    let name_c = name.map(c_string);
    let mut c = oracle_dstr(prefix);
    // SAFETY: `name_c` is null or NUL-terminated and `c` is valid.
    unsafe {
        oracle::oracle_obs_win_crash_handler_thread_banner(
            &raw mut c,
            thread_id,
            prefix_ptr(&name_c),
            crashed,
            is_64_bit,
        )
    };
    let c_state = take_oracle(c);

    let mut r = shim_dstr(prefix);
    // SAFETY: the same pointers, valid for the call.
    unsafe {
        shim::obs_win_crash_handler_thread_banner(
            &raw mut r,
            thread_id,
            prefix_ptr(&name_c),
            crashed,
            is_64_bit,
        )
    };
    let r_state = take_shim(r);
    assert_eq!(
        r_state, c_state,
        "thread {thread_id:X} {name:?} {crashed} {is_64_bit} after {prefix:?}"
    );

    let mut out = [0u8; CAP];
    let len = text::thread_banner(&mut out, thread_id, name, crashed, is_64_bit).expect("fits");
    let start = prefix.map_or(0, <[u8]>::len);
    assert_eq!(&out[..len], &c_state.bytes[start..], "core thread banner");
}

fn check_frame(frame: &Frame<'_>, is_64_bit: bool, prefix: Option<&[u8]>) {
    let module = c_string(frame.module);
    let symbol = frame.symbol.map(c_string);
    let mut c = oracle_dstr(prefix);
    // SAFETY: the pointers are null or NUL-terminated and `c` is valid.
    unsafe {
        oracle::oracle_obs_win_crash_handler_frame(
            &raw mut c,
            is_64_bit,
            frame.stack,
            frame.pc,
            frame.args[0],
            frame.args[1],
            frame.args[2],
            frame.args[3],
            module.as_ptr(),
            prefix_ptr(&symbol),
            frame.symbol_offset,
        )
    };
    let c_state = take_oracle(c);

    let mut r = shim_dstr(prefix);
    // SAFETY: the same pointers, valid for the call.
    unsafe {
        shim::obs_win_crash_handler_frame(
            &raw mut r,
            is_64_bit,
            frame.stack,
            frame.pc,
            frame.args[0],
            frame.args[1],
            frame.args[2],
            frame.args[3],
            module.as_ptr(),
            prefix_ptr(&symbol),
            frame.symbol_offset,
        )
    };
    let r_state = take_shim(r);
    assert_eq!(
        r_state, c_state,
        "frame {:X} {:?} after {prefix:?}",
        frame.pc, frame.module
    );

    let mut out = [0u8; CAP];
    let len = text::frame(&mut out, frame, is_64_bit).expect("fits");
    let start = prefix.map_or(0, <[u8]>::len);
    assert_eq!(&out[..len], &c_state.bytes[start..], "core frame");
}

fn check_module_line(base: u64, size: u32, name: &[u8], is_64_bit: bool, prefix: Option<&[u8]>) {
    let name_c = c_string(name);
    let mut c = oracle_dstr(prefix);
    // SAFETY: `name_c` is NUL-terminated and `c` is valid.
    unsafe {
        oracle::oracle_obs_win_crash_handler_module_line(
            &raw mut c,
            is_64_bit,
            base,
            size,
            name_c.as_ptr(),
        )
    };
    let c_state = take_oracle(c);

    let mut r = shim_dstr(prefix);
    // SAFETY: the same pointer, valid for the call.
    unsafe {
        shim::obs_win_crash_handler_module_line(&raw mut r, is_64_bit, base, size, name_c.as_ptr())
    };
    let r_state = take_shim(r);
    assert_eq!(
        r_state, c_state,
        "module {base:X} {size:X} after {prefix:?}"
    );

    let mut out = [0u8; CAP];
    let len = text::module_line(&mut out, base, size, name, is_64_bit).expect("fits");
    let start = prefix.map_or(0, <[u8]>::len);
    assert_eq!(&out[..len], &c_state.bytes[start..], "core module line");
}

fn check_module_list_header(is_64_bit: bool, prefix: Option<&[u8]>) {
    let mut c = oracle_dstr(prefix);
    // SAFETY: `c` is a valid dstr.
    unsafe {
        oracle::oracle_obs_win_crash_handler_module_list_header(&raw mut c, is_64_bit);
    }
    let c_state = take_oracle(c);

    let mut r = shim_dstr(prefix);
    // SAFETY: `r` is a valid dstr.
    unsafe { shim::obs_win_crash_handler_module_list_header(&raw mut r, is_64_bit) };
    let r_state = take_shim(r);
    assert_eq!(r_state, c_state, "module list {is_64_bit} after {prefix:?}");

    let [first, second] = text::module_list_header(is_64_bit);
    let start = prefix.map_or(0, <[u8]>::len);
    assert_eq!(&c_state.bytes[start..], [first, second].concat());
}

struct HeaderCase<'a> {
    exception_code: u32,
    date_time: &'a [u8],
    fault_address: u64,
    module_name: Option<&'a [u8]>,
    obs_version: &'a [u8],
    obs_bitness: &'a [u8],
    win_version: WinVersion,
    release_id: Option<&'a [u8]>,
    windows_bitness: &'a [u8],
    cpu_info: Option<&'a [u8]>,
}

fn header_x64() -> HeaderCase<'static> {
    HeaderCase {
        exception_code: 0xC000_0005,
        date_time: b"2026-12-14, 23:44:45",
        fault_address: 0x7FF6_1234_0000,
        module_name: Some(b"c:\\obs\\obs64.exe"),
        obs_version: b"31.0.0",
        obs_bitness: b"64",
        win_version: WinVersion {
            major: 10,
            minor: 0,
            build: 26100,
            revision: 1742,
        },
        release_id: Some(b"24H2"),
        windows_bitness: b"64",
        cpu_info: Some(b"Intel(R) Core(TM) i9-13900K"),
    }
}

fn header_x86() -> HeaderCase<'static> {
    HeaderCase {
        exception_code: 0x8000_0003,
        date_time: b"2026-12-14, 23:44:45",
        fault_address: 0x0040_1000,
        module_name: None,
        obs_version: b"31.0.0",
        obs_bitness: b"32",
        win_version: WinVersion {
            major: 6,
            minor: 1,
            build: 7601,
            revision: 0,
        },
        release_id: Some(b""),
        windows_bitness: b"32",
        cpu_info: None,
    }
}

fn frame_x64() -> Frame<'static> {
    Frame {
        stack: 0x401000,
        pc: 0x7FF6_1234_0000,
        args: [1, 2, 3, u64::MAX],
        module: b"obs64.exe",
        symbol: Some(b"main"),
        symbol_offset: 0x1A,
    }
}

#[test]
fn exact_cases() {
    check_header(&header_x64(), None);
    check_header(&header_x86(), None);
    check_header(&header_x64(), Some(b"prefix"));
    check_header(&header_x86(), Some(b"a longer prefix"));

    check_thread_banner(0x1A2C, Some(b" render thread"), true, true, None);
    check_thread_banner(0xFFFF_FFFF, None, false, false, None);
    check_thread_banner(0x1A2C, Some(b" render thread"), true, true, Some(b"p"));

    check_frame(&frame_x64(), true, None);
    let without_symbol = Frame {
        pc: 0x7FF6_1234_0ABC,
        module: b"<unknown>",
        symbol: None,
        symbol_offset: 0x99,
        ..frame_x64()
    };
    check_frame(&without_symbol, true, None);
    let x86 = Frame {
        stack: 0x401000,
        pc: 0x7FF6_1234,
        args: [1, 2, 3, u64::from(u32::MAX)],
        module: b"obs.exe",
        symbol: Some(b"frame"),
        symbol_offset: 0x10,
    };
    check_frame(&x86, false, None);
    let x86_without = Frame {
        pc: 0x401234,
        symbol: None,
        symbol_offset: 0x99,
        ..x86
    };
    check_frame(&x86_without, false, None);
    check_frame(&frame_x64(), true, Some(b"prefix"));

    check_module_line(0x7FF6_1234_0000, 0x2000, b"c:\\obs\\obs64.exe", true, None);
    check_module_line(0x0040_0000, 0x10000, b"obs.exe", false, None);
    check_module_line(u64::MAX - 0xFFF, 0x2000, b"wrap.dll", true, None);
    check_module_line(u64::MAX - 0xFFF, 0x2000, b"wrap.dll", true, Some(b"p"));

    check_module_list_header(true, None);
    check_module_list_header(false, None);
    check_module_list_header(true, Some(b"prefix"));
    check_module_list_header(false, Some(b"prefix"));
}

#[test]
fn module_list_prefix_growth() {
    // Two appends grow the array differently from one past these lengths:
    // 32-bit at 7, 64-bit at 21.
    for n in [6, 7, 8, 20, 21, 22, 25, 40] {
        let prefix = vec![b'p'; n];
        check_module_list_header(true, Some(&prefix));
        check_module_list_header(false, Some(&prefix));
    }
}

#[test]
fn shims_ignore_null_dstr() {
    // SAFETY: a null `str` is each shim's documented no-op, so it
    // dereferences no other pointer.
    unsafe {
        shim::obs_win_crash_handler_header(
            ptr::null_mut(),
            0,
            ptr::null(),
            0,
            ptr::null(),
            ptr::null(),
            ptr::null(),
            0,
            0,
            0,
            ptr::null(),
            0,
            ptr::null(),
            ptr::null(),
        );
        shim::obs_win_crash_handler_thread_banner(ptr::null_mut(), 0, ptr::null(), false, true);
        shim::obs_win_crash_handler_frame(
            ptr::null_mut(),
            true,
            0,
            0,
            0,
            0,
            0,
            0,
            ptr::null(),
            ptr::null(),
            0,
        );
        shim::obs_win_crash_handler_module_line(ptr::null_mut(), true, 0, 0, ptr::null());
        shim::obs_win_crash_handler_module_list_header(ptr::null_mut(), true);
    }
}

fn text_strategy(max: usize) -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(1u8..=255, 0..=max)
}

fn optional_text(max: usize) -> impl Strategy<Value = Option<Vec<u8>>> {
    prop_oneof![Just(None), text_strategy(max).prop_map(Some)]
}

fn prefix_strategy() -> impl Strategy<Value = Option<Vec<u8>>> {
    prop_oneof![Just(None), text_strategy(64).prop_map(Some)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(4096)))]

    #[test]
    fn prop_header(
        exception_code: u32,
        fault_address: u64,
        date_time in text_strategy(40),
        module_name in optional_text(80),
        obs_version in text_strategy(40),
        obs_bitness in text_strategy(8),
        (major, minor, build, revision) in any::<(i32, i32, i32, i32)>(),
        release_id in optional_text(40),
        windows_bitness in text_strategy(8),
        cpu_info in optional_text(256),
        prefix in prefix_strategy(),
    ) {
        let case = HeaderCase {
            exception_code,
            date_time: &date_time,
            fault_address,
            module_name: module_name.as_deref(),
            obs_version: &obs_version,
            obs_bitness: &obs_bitness,
            win_version: WinVersion { major, minor, build, revision },
            release_id: release_id.as_deref(),
            windows_bitness: &windows_bitness,
            cpu_info: cpu_info.as_deref(),
        };
        check_header(&case, prefix.as_deref());
    }

    #[test]
    fn prop_thread_banner(
        thread_id: u32,
        name in optional_text(80),
        crashed: bool,
        is_64_bit: bool,
        prefix in prefix_strategy(),
    ) {
        check_thread_banner(thread_id, name.as_deref(), crashed, is_64_bit, prefix.as_deref());
    }

    #[test]
    fn prop_frame(
        is_64_bit: bool,
        stack: u64,
        pc: u64,
        args in any::<[u64; 4]>(),
        module in text_strategy(80),
        symbol in optional_text(80),
        symbol_offset: u64,
        prefix in prefix_strategy(),
    ) {
        let frame = Frame {
            stack,
            pc,
            args,
            module: &module,
            symbol: symbol.as_deref(),
            symbol_offset,
        };
        check_frame(&frame, is_64_bit, prefix.as_deref());
    }

    #[test]
    fn prop_module_line(
        base: u64,
        size: u32,
        name in text_strategy(80),
        is_64_bit: bool,
        prefix in prefix_strategy(),
    ) {
        check_module_line(base, size, &name, is_64_bit, prefix.as_deref());
    }

    #[test]
    fn prop_module_list_header(is_64_bit: bool, prefix in prefix_strategy()) {
        check_module_list_header(is_64_bit, prefix.as_deref());
    }
}
