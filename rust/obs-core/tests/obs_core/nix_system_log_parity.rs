//! Tier 3: the Rust `log_system_info()` against the original C.
//!
//! `obs-c-oracle` compiles the unchanged `libobs/obs-nix-system-log.c.h` three
//! times over one fixture host: as Linux, FreeBSD and OpenBSD compile it. Each
//! case logs one fixture through the C and through the safe core with the
//! shim's `write_line()`, both into the same recording `blog()`, and compares
//! every line's level, format string and text, and their order.
//!
//! - fixed cases: the files of real machines and their edges;
//! - proptests: files built from the keys, their near misses, padding, NUL
//!   bytes and missing last newlines, and every value present or absent.
//!
//! The system calls themselves (`uname()`, `sysinfo()`, the paths) are Tier
//! 2's: `test_nix_system_log` and `test_nix_startup_log` run them in libobs.
//!
//! Intentional differences, and what is excluded:
//!
//! - a Flatpak extension without a name (`=hash`) logs no line, where the C
//!   logs its hash (#3473). [`nameless_extensions_log_no_line`] checks that
//!   the port logs what the C logs without those entries; the other tests
//!   name every extension;
//! - the format of an extension is `%s` for the C's `%.*s`, and of the memory
//!   sizes `%llu` for its `PRIu64` ([`Logged::format`] folds both). The text
//!   is the same;
//! - a FreeBSD `sysctl(HW_MODEL)` that fails: the C then allocates and prints
//!   an uninitialized size. The port logs no name (Tier 1).
#![cfg(target_os = "linux")]
#![allow(unsafe_code)]

use core::ffi::{CStr, c_char, c_int, c_void};
use std::ffi::CString;
use std::ptr;

use obs_c_oracle::nix_system_log::{
    OracleNslFile, OracleNslFixture, oracle_nsl_blog, oracle_nsl_log_freebsd, oracle_nsl_log_linux,
    oracle_nsl_log_openbsd, oracle_nsl_use,
};
use obs_core::ffi::nix_system_log::write_line;
use obs_core::nix_system_log::{Kernel, Memory, Processor, log_system_info};
use proptest::prelude::*;

use super::nix_system_log_fake::{Event, Fake, Fixture};

/// Which system's branches run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum System {
    Linux,
    FreeBsd,
    OpenBsd,
}

/// One `blog()` call; the X11 lines are level 0.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Logged {
    level: c_int,
    format: String,
    text: Vec<u8>,
}

unsafe extern "C" fn record(
    param: *mut c_void,
    level: c_int,
    format: *const c_char,
    text: *const c_char,
) {
    // SAFETY: `param` is the Vec `logged` passes, which nothing else uses
    // while a run logs, and both strings live for the call.
    let (lines, format, text) = unsafe {
        (
            &mut *param.cast::<Vec<Logged>>(),
            CStr::from_ptr(format),
            CStr::from_ptr(text),
        )
    };
    lines.push(Logged {
        level,
        format: format
            .to_str()
            .expect("an ASCII format")
            .replace("%.*s", "%s")
            .replace("%lu", "%llu")
            .replace("%li", "%lli"),
        text: text.to_bytes().to_vec(),
    });
}

/// A C string of `text`, kept alive by the caller.
fn c_text(text: Option<&Vec<u8>>) -> Option<CString> {
    text.map(|text| CString::new(text.clone()).expect("no NUL"))
}

fn c_ptr(text: &Option<CString>) -> *const c_char {
    text.as_ref().map_or(ptr::null(), |text| text.as_ptr())
}

fn c_file(file: Option<&Vec<u8>>) -> OracleNslFile {
    match file {
        // An empty Vec's pointer is dangling but not NULL, and no byte of it
        // is read.
        Some(bytes) => OracleNslFile {
            bytes: bytes.as_ptr().cast(),
            size: bytes.len(),
        },
        None => OracleNslFile {
            bytes: ptr::null(),
            size: 0,
        },
    }
}

/// Runs `log` with `fixture` as this thread's oracle host.
fn logged(fixture: &Fixture, log: impl FnOnce()) -> Vec<Logged> {
    let mut lines: Vec<Logged> = Vec::new();
    let (model, processor) = match &fixture.processor {
        None => (None, None),
        Some(Processor::Cpuinfo(file)) => (None, Some(file)),
        Some(Processor::Dmesg { model, dmesg }) => (model.as_ref(), dmesg.as_ref()),
    };
    let (total, available, buffer, unit, physmem) = match fixture.memory {
        None => (0, 0, 0, 0, 0),
        Some(Memory::Sysinfo {
            total,
            free,
            buffer,
            unit,
        }) => (total, free, buffer, unit, 0),
        Some(Memory::Physical(bytes)) => (0, 0, 0, 0, bytes),
    };
    let kernel = fixture.kernel.as_ref();
    let flatpak = c_text(fixture.flatpak.as_ref().and_then(Option::as_ref));
    let model = c_text(model);
    let current = c_text(fixture.current_desktop.as_ref());
    let session = c_text(fixture.session_desktop.as_ref());
    let session_type = c_text(fixture.session_type.as_ref());
    let sysname = c_text(kernel.map(|kernel| &kernel.sysname));
    let release = c_text(kernel.map(|kernel| &kernel.release));
    let host = OracleNslFixture {
        processor: c_file(processor),
        os_release: c_file(fixture.os_release.as_ref()),
        flatpak: c_ptr(&flatpak),
        model: c_ptr(&model),
        current_desktop: c_ptr(&current),
        session_desktop: c_ptr(&session),
        session_type: c_ptr(&session_type),
        sysname: c_ptr(&sysname),
        release: c_ptr(&release),
        total,
        available,
        buffer,
        physmem,
        unit,
        physical: fixture.cores.0,
        logical: fixture.cores.1,
        has_memory: fixture.memory.is_some(),
        flatpak_exists: fixture.flatpak.is_some(),
        x11: fixture.x11,
        line: record,
        param: (&raw mut lines).cast(),
    };
    // SAFETY: the fixture and everything it points to outlive the run, and
    // the oracle's slot is cleared before they go.
    unsafe {
        oracle_nsl_use(&host);
        log();
        oracle_nsl_use(ptr::null());
    }
    lines
}

fn c_lines(system: System, fixture: &Fixture) -> Vec<Logged> {
    // SAFETY: `logged` set this thread's fixture.
    logged(fixture, || unsafe {
        match system {
            System::Linux => oracle_nsl_log_linux(),
            System::FreeBsd => oracle_nsl_log_freebsd(),
            System::OpenBsd => oracle_nsl_log_openbsd(),
        }
    })
}

fn rust_events(system: System, fixture: &Fixture) -> Vec<Event> {
    if system == System::OpenBsd {
        let mut host = Fake::<false>::new(fixture.clone());
        log_system_info(&mut host);
        host.events
    } else {
        let mut host = Fake::<true>::new(fixture.clone());
        log_system_info(&mut host);
        host.events
    }
}

fn rust_lines(system: System, fixture: &Fixture) -> Vec<Logged> {
    let events = rust_events(system, fixture);
    logged(fixture, || {
        for event in &events {
            match event {
                // SAFETY: the oracle's blog() formats and records the line.
                Event::Line(line) => unsafe { write_line(oracle_nsl_blog, line) },
                // SAFETY: as above, with the level the X11 stand-in records.
                Event::X11 => unsafe { oracle_nsl_blog(0, c"".as_ptr()) },
            }
        }
    })
}

fn show(lines: &[Logged]) -> Vec<String> {
    lines
        .iter()
        .map(|line| {
            format!(
                "{} {:?} {}",
                line.level,
                line.format,
                line.text.escape_ascii()
            )
        })
        .collect()
}

#[track_caller]
fn check(system: System, fixture: &Fixture) -> Vec<Logged> {
    let c = c_lines(system, fixture);
    let rust = rust_lines(system, fixture);
    assert_eq!(show(&rust), show(&c), "{system:?} {fixture:?}");
    c
}

fn bytes(s: &str) -> Vec<u8> {
    s.as_bytes().to_vec()
}

fn cpuinfo(file: &[u8]) -> Fixture {
    Fixture {
        processor: Some(Processor::Cpuinfo(file.to_vec())),
        ..Fixture::default()
    }
}

fn texts(lines: &[Logged]) -> Vec<&str> {
    lines
        .iter()
        .map(|line| str::from_utf8(&line.text).expect("UTF-8"))
        .collect()
}

/// A whole Linux log, spelled out, so that a recorder that saw nothing could
/// not pass.
#[test]
fn linux_log_of_a_desktop() {
    let lines = check(
        System::Linux,
        &Fixture {
            processor: Some(Processor::Cpuinfo(bytes(
                "processor\t: 0\nmodel name\t: AMD Ryzen 9 9950X 16-Core Processor\n\
                 cpu MHz\t\t: 4300.000\nphysical id\t: 0\n\n",
            ))),
            cores: (16, 32),
            memory: Some(Memory::Sysinfo {
                total: 66_571_993_088,
                free: 1_073_741_824,
                buffer: 536_870_912,
                unit: 1,
            }),
            kernel: Some(Kernel {
                sysname: bytes("Linux"),
                release: bytes("6.18.48"),
            }),
            os_release: Some(bytes("NAME=\"Fedora Linux\"\nVERSION_ID=43\n")),
            current_desktop: Some(bytes("KDE")),
            session_desktop: Some(bytes("KDE")),
            session_type: Some(bytes("x11")),
            x11: true,
            ..Fixture::default()
        },
    );
    assert_eq!(
        texts(&lines),
        [
            "CPU Name: AMD Ryzen 9 9950X 16-Core Processor",
            "CPU Speed: 4300.000MHz",
            "Physical Cores: 16, Logical Cores: 32",
            "Physical Memory: 63488MB Total, 1536MB Free",
            "Kernel Version: Linux 6.18.48",
            "Distribution: Fedora Linux 43",
            "Desktop Environment: KDE (KDE)",
            "Session Type: x11",
            "",
        ]
    );
}

#[test]
fn missing_values_print_null() {
    for file in [
        &b"physical id : 0\n\n"[..],
        b"model name : \ncpu MHz :\nphysical id : 0\n\n",
        b"model name:\ncpu MHz\nphysical id : 0\n\n",
        b"model name : AB\0C\ncpu MHz : \0\nphysical id : 0\n\n",
    ] {
        let lines = check(System::Linux, &cpuinfo(file));
        assert!(texts(&lines).contains(&"CPU Speed: (null)MHz"));
    }
}

#[test]
fn bsd_logs() {
    let kernel = Some(Kernel {
        sysname: bytes("BSD"),
        release: bytes("15.0"),
    });
    let freebsd = check(
        System::FreeBsd,
        &Fixture {
            processor: Some(Processor::Dmesg {
                model: Some(bytes("Intel(R) Xeon(R)")),
                dmesg: Some(bytes("CPU: Intel(R) Xeon(R) (2400.10-MHz K8-class CPU)\n")),
            }),
            kernel: kernel.clone(),
            os_release: Some(bytes("NAME=FreeBSD\nVERSION_ID=15.0\n")),
            ..Fixture::default()
        },
    );
    assert_eq!(
        texts(&freebsd),
        [
            "CPU Name: Intel(R) Xeon(R)",
            "CPU Speed: 2400.10MHz",
            "Physical Cores: 4, Logical Cores: 8",
            "Kernel Version: BSD 15.0",
            "Distribution: FreeBSD 15.0",
        ]
    );
    let openbsd = check(
        System::OpenBsd,
        &Fixture {
            memory: Some(Memory::Physical(17_163_091_968)),
            kernel,
            os_release: Some(bytes("NAME=x\n")),
            session_type: Some(bytes("x11")),
            x11: true,
            ..Fixture::default()
        },
    );
    assert_eq!(
        texts(&openbsd),
        [
            "Physical Cores: 4, Logical Cores: 8",
            "Physical Memory: 16368MB Total",
            "Kernel Version: BSD 15.0",
            "",
        ]
    );
}

/// `[Instance]` with these extension lists.
fn with_extensions(app: &str, runtime: &str) -> Fixture {
    Fixture {
        flatpak: Some(Some(bytes(&format!(
            "[Instance]\napp-extensions={app}\nruntime-extensions={runtime}\n"
        )))),
        ..Fixture::default()
    }
}

/// #3473: the port logs what the C logs without the nameless entries.
#[test]
fn nameless_extensions_log_no_line() {
    let c = c_lines(System::Linux, &with_extensions("a=1;b=2", ";c=3;"));
    let nameless = with_extensions("a=1;=ff;b=2;=", "==ee;;c=3;");
    assert_eq!(show(&rust_lines(System::Linux, &nameless)), show(&c));
    let with_hashes = c_lines(System::Linux, &nameless);
    let hashes: Vec<&str> = texts(&with_hashes)
        .into_iter()
        .filter(|line| [" - ff", " - (null)", " - ee"].contains(line))
        .collect();
    assert_eq!(hashes, [" - ff", " - (null)", " - ee"]);
}

/// The pieces cpuinfo and dmesg.boot files are made of.
const PROCESSOR_PIECES: &[&[u8]] = &[
    b"\n",
    b"\n",
    b"\n\n",
    b"model name",
    b"cpu MHz",
    b"physical id",
    b"CPU: ",
    b"\t: ",
    b":",
    b" ",
    b"(",
    b"-",
    b"0",
    b"1",
    b"2400.10",
    b"X (3-MHz)",
    b"\0",
    b"\r",
    b"\xc3\xa9",
    b"\xff",
];

/// The pieces os-release files are made of.
const RELEASE_PIECES: &[&[u8]] = &[
    b"\n",
    b"\n",
    b"\r\n",
    b"NAME=",
    b"VERSION_ID=",
    b"BUILD_ID=",
    b"PRETTY_NAME=",
    b"Unknown",
    b"\"",
    b"'",
    b"43",
    b" ",
    b"\0",
    b"\xff",
];

fn file(pieces: &'static [&'static [u8]]) -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(prop::sample::select(pieces), 0..24).prop_map(|parts| parts.concat())
}

/// A string `getenv()`, `uname()` or `sysctl()` can give: no NUL.
fn word() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(1_u8..=255, 0..12)
}

fn kernel() -> impl Strategy<Value = Kernel> {
    (word(), word()).prop_map(|(sysname, release)| Kernel { sysname, release })
}

/// `/.flatpak-info`: each key present or not, each extension named.
fn flatpak() -> impl Strategy<Value = Vec<u8>> {
    let value = "[a-z0-9./ ]{0,8}";
    let extensions = prop::collection::vec("(|[a-z.]{1,8}(|=[a-f0-9]{0,4}(|=x)))", 0..4)
        .prop_map(|entries| entries.join(";"));
    let instance = (
        prop::option::of(value),
        prop::option::of(value),
        prop::option::of(value),
        prop::option::of(value),
        prop::option::of(extensions.clone()),
        prop::option::of(extensions),
    );
    (instance, prop::option::of(value)).prop_map(
        |((branch, arch, commit, version, app, runtime_ext), runtime)| {
            let mut text = String::from("[Instance]\n");
            for (key, value) in [
                ("branch", branch),
                ("arch", arch),
                ("app-commit", commit),
                ("flatpak-version", version),
                ("app-extensions", app),
                ("runtime-extensions", runtime_ext),
            ] {
                if let Some(value) = value {
                    text.push_str(&format!("{key}={value}\n"));
                }
            }
            if let Some(value) = runtime {
                text.push_str(&format!("[Application]\nruntime={value}\n"));
            }
            text.into_bytes()
        },
    )
}

/// The parts every system's fixture shares, without its processor or memory.
fn common() -> impl Strategy<Value = Fixture> {
    (
        (any::<i32>(), any::<i32>()),
        prop::option::of(kernel()),
        prop::option::weighted(0.4, prop::option::weighted(0.9, flatpak())),
        prop::option::weighted(0.9, file(RELEASE_PIECES)),
        (
            prop::option::of(word()),
            prop::option::of(word()),
            prop::option::of(word()),
        ),
        any::<bool>(),
    )
        .prop_map(
            |(cores, kernel, flatpak, os_release, (current, session, session_type), x11)| Fixture {
                cores,
                kernel,
                flatpak,
                os_release,
                current_desktop: current,
                session_desktop: session,
                session_type,
                x11,
                ..Fixture::default()
            },
        )
}

fn sysinfo() -> impl Strategy<Value = Option<Memory>> {
    prop::option::weighted(
        0.9,
        (any::<u64>(), any::<u64>(), any::<u64>(), any::<u32>()).prop_map(
            |(total, free, buffer, unit)| Memory::Sysinfo {
                total,
                free,
                buffer,
                unit,
            },
        ),
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(10_000)))]

    #[test]
    fn linux_matches(
        fixture in common(),
        memory in sysinfo(),
        processor in prop::option::weighted(0.9, file(PROCESSOR_PIECES)),
    ) {
        check(System::Linux, &Fixture {
            memory,
            processor: processor.map(Processor::Cpuinfo),
            ..fixture
        });
    }

    #[test]
    fn freebsd_matches(
        fixture in common(),
        memory in sysinfo(),
        model in word(),
        dmesg in prop::option::weighted(0.9, file(PROCESSOR_PIECES)),
    ) {
        check(System::FreeBsd, &Fixture {
            memory,
            processor: Some(Processor::Dmesg { model: Some(model), dmesg }),
            ..fixture
        });
    }

    #[test]
    fn openbsd_matches(
        fixture in common(),
        memory in prop::option::of(any::<i64>().prop_map(Memory::Physical)),
    ) {
        check(System::OpenBsd, &Fixture { memory, ..fixture });
    }
}
