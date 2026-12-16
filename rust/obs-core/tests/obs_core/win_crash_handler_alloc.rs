//! The crash report text formatter allocates nothing.
//!
//! `obs-win-crash-handler.c` writes the report inside the unhandled exception
//! filter, maybe with a damaged heap, so a Rust heap allocation there could
//! fail or recurse into the crash. Every safe-core entry point runs over edge
//! inputs, including a 4092-byte CPU string, under the counting allocator of
//! this binary (`alloc_count.rs`), which must see no allocation on this
//! thread.

use std::hint::black_box;

use obs_core::win_crash_handler::{
    Frame, Header, WinVersion, frame, header, module_line, module_list_header, thread_banner,
};

use super::alloc_count::allocs_during;

const CAP: usize = 12 * 1024;

#[test]
fn formatter_allocates_nothing() {
    let cpu = vec![b'x'; 4092];
    let h = Header {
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
        release_id: b"24H2",
        windows_bitness: b"64",
        cpu_info: Some(&cpu),
    };
    let f = Frame {
        stack: 0x401000,
        pc: 0x7FF6_1234_0000,
        args: [1, 2, 3, u64::MAX],
        module: b"obs64.exe",
        symbol: Some(b"main"),
        symbol_offset: 0x1A,
    };
    let mut out = [0u8; CAP];

    assert_eq!(
        allocs_during(|| {
            black_box(header(&mut out, &h));
        }),
        0,
        "header"
    );
    assert_eq!(
        allocs_during(|| {
            black_box(thread_banner(
                &mut out,
                0x1A2C,
                Some(b" render thread"),
                true,
                true,
            ));
        }),
        0,
        "thread_banner"
    );
    assert_eq!(
        allocs_during(|| {
            black_box(frame(&mut out, &f, true));
            black_box(frame(&mut out, &f, false));
        }),
        0,
        "frame"
    );
    assert_eq!(
        allocs_during(|| {
            black_box(module_line(
                &mut out,
                0x7FF6_1234_0000,
                0x2000,
                b"c:\\obs\\obs64.exe",
                true,
            ));
            black_box(module_line(
                &mut out,
                0x0040_0000,
                0x10000,
                b"obs.exe",
                false,
            ));
        }),
        0,
        "module_line"
    );
    assert_eq!(
        allocs_during(|| {
            black_box(module_list_header(true));
            black_box(module_list_header(false));
        }),
        0,
        "module_list_header"
    );
}
