//! Tier 1: `obs_core::win_crash_handler`, the crash report's text.
//!
//! Exact cases for both widths, NULL module/CPU and named/unnamed threads,
//! with and without a symbol; proptests against a `format!`/`write!` model
//! over arbitrary integers and non-NUL byte strings.

use std::io::Write;

use obs_core::win_crash_handler::{
    Frame, Header, WinVersion, frame, header, module_line, module_list_header, thread_banner,
};
use proptest::prelude::*;

const CAP: usize = 12 * 1024;
const TRACE_TOP_64: &[u8] = b"Stack            EIP              Arg0             Arg1             Arg2             Arg3             Address\r\n";
const TRACE_TOP_32: &[u8] = b"Stack    EIP      Arg0     Arg1     Arg2     Arg3     Address\r\n";

fn render(dst: &mut [u8], f: impl FnOnce(&mut [u8]) -> Option<usize>) -> Vec<u8> {
    let len = f(dst).expect("the output fits");
    dst[..len].to_vec()
}

fn header_fixture<'a>(module_name: Option<&'a [u8]>, cpu_info: Option<&'a [u8]>) -> Header<'a> {
    Header {
        exception_code: 0xC000_0005,
        date_time: b"2026-12-14, 23:44:45",
        fault_address: 0x7FF6_1234_0000,
        module_name,
        obs_version: b"31.0.0",
        obs_bitness: b"64",
        win_version: WinVersion {
            major: 10,
            minor: 0,
            build: 26100,
            revision: 1742,
        },
        release_id: b"24H2",
        windows_bitness: b"64",
        cpu_info,
    }
}

fn header_model(h: &Header<'_>) -> Vec<u8> {
    let mut out = Vec::new();
    write!(
        out,
        "Unhandled exception: {:x}\r\nDate/Time: ",
        h.exception_code
    )
    .unwrap();
    out.extend_from_slice(h.date_time);
    write!(out, "\r\nFault address: {:X} (", h.fault_address).unwrap();
    out.extend_from_slice(h.module_name.unwrap_or(b"(null)"));
    out.extend_from_slice(b")\r\nlibobs version: ");
    out.extend_from_slice(h.obs_version);
    out.extend_from_slice(b" (");
    out.extend_from_slice(h.obs_bitness);
    write!(
        out,
        "-bit)\r\nWindows version: {}.{} build {} (release: ",
        h.win_version.major, h.win_version.minor, h.win_version.build
    )
    .unwrap();
    out.extend_from_slice(h.release_id);
    write!(out, "; revision: {}; ", h.win_version.revision).unwrap();
    out.extend_from_slice(h.windows_bitness);
    out.extend_from_slice(b"-bit)\r\nCPU: ");
    out.extend_from_slice(h.cpu_info.unwrap_or(b"(null)"));
    out.extend_from_slice(b"\r\n\r\n");
    out
}

#[test]
fn header_x64() {
    let mut out = [0u8; CAP];
    let bytes = render(&mut out, |out| {
        header(
            out,
            &header_fixture(
                Some(b"c:\\obs\\obs64.exe"),
                Some(b"Intel(R) Core(TM) i9-13900K"),
            ),
        )
    });
    assert_eq!(
        bytes,
        b"Unhandled exception: c0000005\r\n\
Date/Time: 2026-12-14, 23:44:45\r\n\
Fault address: 7FF612340000 (c:\\obs\\obs64.exe)\r\n\
libobs version: 31.0.0 (64-bit)\r\n\
Windows version: 10.0 build 26100 (release: 24H2; revision: 1742; 64-bit)\r\n\
CPU: Intel(R) Core(TM) i9-13900K\r\n\r\n"
    );
}

#[test]
fn header_x86_unknown_module_and_cpu() {
    let mut out = [0u8; CAP];
    let mut h = header_fixture(None, None);
    h.exception_code = 0x8000_0003;
    h.fault_address = 0x0040_1000;
    h.obs_bitness = b"32";
    h.win_version = WinVersion {
        major: 6,
        minor: 1,
        build: 7601,
        revision: 0,
    };
    h.release_id = b"";
    h.windows_bitness = b"32";
    let bytes = render(&mut out, |out| header(out, &h));
    assert_eq!(
        bytes,
        b"Unhandled exception: 80000003\r\n\
Date/Time: 2026-12-14, 23:44:45\r\n\
Fault address: 401000 ((null))\r\n\
libobs version: 31.0.0 (32-bit)\r\n\
Windows version: 6.1 build 7601 (release: ; revision: 0; 32-bit)\r\n\
CPU: (null)\r\n\r\n"
    );
}

#[test]
fn thread_banners() {
    let mut out = [0u8; CAP];
    let bytes = render(&mut out, |out| {
        thread_banner(out, 0x1A2C, Some(b" render thread"), true, true)
    });
    let mut expected = b"\r\nThread 1A2C: render thread (Crashed)\r\n".to_vec();
    expected.extend_from_slice(TRACE_TOP_64);
    assert_eq!(bytes, expected);

    let bytes = render(&mut out, |out| {
        thread_banner(out, 0xFFFF_FFFF, None, false, false)
    });
    let mut expected = b"\r\nThread FFFFFFFF:\r\n".to_vec();
    expected.extend_from_slice(TRACE_TOP_32);
    assert_eq!(bytes, expected);
}

#[test]
fn frames() {
    let mut out = [0u8; CAP];
    let f = Frame {
        stack: 0x401000,
        pc: 0x7FF6_1234_0000,
        args: [1, 2, 3, u64::MAX],
        module: b"obs64.exe",
        symbol: Some(b"main"),
        symbol_offset: 0x1A,
    };
    let bytes = render(&mut out, |out| frame(out, &f, true));
    assert_eq!(
        bytes,
        b"0000000000401000 00007FF612340000 0000000000000001 0000000000000002 \
0000000000000003 FFFFFFFFFFFFFFFF obs64.exe!main+0x1a\r\n"
    );

    // characterized, not endorsed: without a symbol the line repeats the
    // PC as the offset and ignores the passed one.
    let f = Frame {
        pc: 0x7FF6_1234_0ABC,
        module: b"<unknown>",
        symbol: None,
        symbol_offset: 0x99,
        ..f
    };
    let bytes = render(&mut out, |out| frame(out, &f, true));
    assert_eq!(
        bytes,
        b"0000000000401000 00007FF612340ABC 0000000000000001 0000000000000002 \
0000000000000003 FFFFFFFFFFFFFFFF <unknown>!0x7ff612340abc\r\n"
    );

    let f = Frame {
        stack: 0x401000,
        pc: 0x7FF6_1234,
        args: [1, 2, 3, u64::from(u32::MAX)],
        module: b"obs.exe",
        symbol: Some(b"frame"),
        symbol_offset: 0x10,
    };
    let bytes = render(&mut out, |out| frame(out, &f, false));
    assert_eq!(
        bytes,
        b"00401000 7FF61234 00000001 00000002 00000003 FFFFFFFF obs.exe!frame+0x10\r\n"
    );

    let f = Frame {
        pc: 0x401234,
        args: [1, 2, 3, 4],
        symbol: None,
        ..f
    };
    let bytes = render(&mut out, |out| frame(out, &f, false));
    assert_eq!(
        bytes,
        b"00401000 00401234 00000001 00000002 00000003 00000004 obs.exe!0x401234\r\n"
    );
}

#[test]
fn frame_x86_without_symbol() {
    let mut out = [0u8; CAP];
    let f = Frame {
        stack: 0x401000,
        pc: 0x401234,
        args: [1, 2, 3, 4],
        module: b"obs.exe",
        symbol: None,
        symbol_offset: 0x99,
    };
    let bytes = render(&mut out, |out| frame(out, &f, false));
    assert_eq!(
        bytes,
        b"00401000 00401234 00000001 00000002 00000003 00000004 obs.exe!0x401234\r\n"
    );
}

#[test]
fn module_lines() {
    let mut out = [0u8; CAP];
    let bytes = render(&mut out, |out| {
        module_line(out, 0x7FF6_1234_0000, 0x2000, b"c:\\obs\\obs64.exe", true)
    });
    assert_eq!(
        bytes,
        b"00007FF612340000-00007FF612342000 c:\\obs\\obs64.exe\r\n"
    );

    let bytes = render(&mut out, |out| {
        module_line(out, 0x0040_0000, 0x10000, b"obs.exe", false)
    });
    assert_eq!(bytes, b"00400000-00410000 obs.exe\r\n");

    // characterized, not endorsed: base + size wraps in uint64_t.
    let bytes = render(&mut out, |out| {
        module_line(out, u64::MAX - 0xFFF, 0x2000, b"wrap.dll", true)
    });
    assert_eq!(bytes, b"FFFFFFFFFFFFF000-0000000000001000 wrap.dll\r\n");
}

#[test]
fn module_list_headers() {
    let [prefix, table] = module_list_header(true);
    assert_eq!(prefix, b"\r\nLoaded modules:\r\n");
    assert_eq!(table, b"Base Address                      Module\r\n");

    let [prefix, table] = module_list_header(false);
    assert_eq!(prefix, b"\r\nLoaded modules:\r\n");
    assert_eq!(table, b"Base Address      Module\r\n");
}

fn strings(max: usize) -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(any::<u8>().prop_filter("no NUL", |b| *b != 0), 0..=max)
}

fn optional_strings(max: usize) -> impl Strategy<Value = Option<Vec<u8>>> {
    prop_oneof![Just(None), strings(max).prop_map(Some)]
}

proptest! {
    #[test]
    fn prop_header(
        exception_code: u32,
        fault_address: u64,
        date_time in strings(40),
        module_name in optional_strings(80),
        obs_version in strings(40),
        obs_bitness in strings(8),
        (major, minor, build, revision) in any::<(i32, i32, i32, i32)>(),
        release_id in strings(40),
        windows_bitness in strings(8),
        cpu_info in optional_strings(4092),
    ) {
        let h = Header {
            exception_code,
            date_time: &date_time,
            fault_address,
            module_name: module_name.as_deref(),
            obs_version: &obs_version,
            obs_bitness: &obs_bitness,
            win_version: WinVersion { major, minor, build, revision },
            release_id: &release_id,
            windows_bitness: &windows_bitness,
            cpu_info: cpu_info.as_deref(),
        };
        let mut out = [0u8; CAP];
        let got = render(&mut out, |out| header(out, &h));
        prop_assert_eq!(got, header_model(&h));
    }

    #[test]
    fn prop_thread_banner(
        thread_id: u32,
        name in optional_strings(200),
        crashed: bool,
        is_64_bit: bool,
    ) {
        let mut out = [0u8; CAP];
        let got = render(&mut out, |out| {
            thread_banner(out, thread_id, name.as_deref(), crashed, is_64_bit)
        });
        let mut expected = Vec::new();
        write!(expected, "\r\nThread {thread_id:X}:").unwrap();
        if let Some(name) = name.as_deref() {
            expected.extend_from_slice(name);
        }
        if crashed {
            expected.extend_from_slice(b" (Crashed)");
        }
        expected.extend_from_slice(b"\r\n");
        expected.extend_from_slice(if is_64_bit { TRACE_TOP_64 } else { TRACE_TOP_32 });
        prop_assert_eq!(got, expected);
    }

    #[test]
    fn prop_frame(
        stack: u64,
        pc: u64,
        args: [u64; 4],
        module in strings(80),
        symbol in optional_strings(80),
        symbol_offset: u64,
        is_64_bit: bool,
    ) {
        let f = Frame {
            stack,
            pc,
            args,
            module: &module,
            symbol: symbol.as_deref(),
            symbol_offset,
        };
        let mut out = [0u8; CAP];
        let got = render(&mut out, |out| frame(out, &f, is_64_bit));
        let width = if is_64_bit { 16 } else { 8 };
        let mut expected = Vec::new();
        for value in [stack, pc, args[0], args[1], args[2], args[3]] {
            write!(expected, "{value:0width$X} ").unwrap();
        }
        expected.extend_from_slice(&module);
        expected.push(b'!');
        match symbol.as_deref() {
            Some(symbol) => {
                expected.extend_from_slice(symbol);
                write!(expected, "+0x{symbol_offset:x}\r\n").unwrap();
            }
            None => write!(expected, "0x{pc:x}\r\n").unwrap(),
        }
        prop_assert_eq!(got, expected);
    }

    #[test]
    fn prop_module_line(base: u64, size: u32, name in strings(80), is_64_bit: bool) {
        let mut out = [0u8; CAP];
        let got = render(&mut out, |out| module_line(out, base, size, &name, is_64_bit));
        let width = if is_64_bit { 16 } else { 8 };
        let end = base.wrapping_add(u64::from(size));
        let mut expected = Vec::new();
        write!(expected, "{base:0width$X}-{end:0width$X} ").unwrap();
        expected.extend_from_slice(&name);
        expected.extend_from_slice(b"\r\n");
        prop_assert_eq!(got, expected);
    }
}
