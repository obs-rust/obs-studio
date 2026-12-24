//! Tier 1: `obs_core::nix_system_log`, `log_system_info()` of Linux and the
//! BSDs, over fixture files.
//!
//! The `log_*` cases port `test/cmocka/test_nix_system_log.c` and the desktop,
//! session and distribution cases of `test_nix_startup_log.c`; those read this
//! machine's own files through libobs, these the same shapes as fixtures. The
//! others are edges no machine shows on its own: several sockets, missing
//! values, Flatpak, and the BSD sources.

use obs_core::nix_system_log::{FlatpakField, Kernel, Line, Memory, Processor, log_system_info};

use super::nix_system_log_fake::{Event, Fake, Fixture};

fn run(fixture: Fixture) -> Vec<Event> {
    let mut host = Fake::<true>::new(fixture);
    log_system_info(&mut host);
    host.events
}

fn lines(fixture: Fixture) -> Vec<Line> {
    run(fixture)
        .into_iter()
        .map(|event| match event {
            Event::Line(line) => line,
            Event::X11 => panic!("an X11 line"),
        })
        .collect()
}

fn text(s: &str) -> Vec<u8> {
    s.as_bytes().to_vec()
}

/// The processor lines of a cpuinfo file.
fn cpuinfo(file: &str) -> Vec<Line> {
    let mut lines = lines(Fixture {
        processor: Some(Processor::Cpuinfo(text(file))),
        ..Fixture::default()
    });
    let cores = lines
        .iter()
        .position(|line| matches!(line, Line::Cores { .. }))
        .expect("a cores line");
    lines.truncate(cores);
    lines
}

fn name(s: &str) -> Line {
    Line::CpuName(Some(text(s)))
}

fn speed(s: &str) -> Line {
    Line::CpuSpeed(Some(text(s)))
}

const CORES: Line = Line::Cores {
    physical: 4,
    logical: 8,
};

/// `processor_lines`.
#[test]
fn log_processor_lines() {
    // One socket with two logical processors: one pair of lines.
    let block =
        "processor\t: 0\nmodel name\t: AMD EPYC 7763\ncpu MHz\t\t: 2445.404\nphysical id\t: 0\n\n";
    assert_eq!(
        cpuinfo(&block.repeat(2)),
        [name("AMD EPYC 7763"), speed("2445.404")]
    );
    // arm64 has no physical id, so no lines.
    assert_eq!(cpuinfo("processor\t: 0\nCPU part\t: 0xd0c\n\n"), []);
}

/// `line_order`, `core_count_line`, `memory_line`, `kernel_line` and
/// `no_x11_line_on_wayland`.
#[test]
fn log_line_order() {
    let fixture = Fixture {
        processor: Some(Processor::Cpuinfo(text(
            "model name\t: A\ncpu MHz\t: 1.0\nphysical id\t: 0\n\n",
        ))),
        memory: Some(Memory::Sysinfo {
            total: 8 << 20,
            free: 3 << 20,
            buffer: 1 << 20,
            unit: 1024,
        }),
        kernel: Some(Kernel {
            sysname: text("Linux"),
            release: text("6.18.48"),
        }),
        os_release: Some(text("NAME=Fedora\nVERSION_ID=43\n")),
        current_desktop: Some(text("KDE")),
        session_type: Some(text("wayland")),
        ..Fixture::default()
    };
    let expected = [
        name("A"),
        speed("1.0"),
        CORES,
        Line::Memory {
            total_mb: 8192,
            free_mb: 4096,
        },
        Line::Kernel(Kernel {
            sysname: text("Linux"),
            release: text("6.18.48"),
        }),
        Line::Distribution {
            name: text("Fedora"),
            version: text("43"),
        },
        Line::Desktop {
            name: text("KDE"),
            session: None,
        },
        Line::SessionType(text("wayland")),
    ];
    assert_eq!(lines(fixture.clone()), expected);

    // On X11 its server line comes last.
    let mut events: Vec<Event> = expected.into_iter().map(Event::Line).collect();
    events.push(Event::X11);
    assert_eq!(
        run(Fixture {
            x11: true,
            ..fixture
        }),
        events
    );
}

/// `desktop_lines` of `test_nix_startup_log`.
#[test]
fn log_desktop_lines() {
    let desktop = |current: Option<&str>, session: Option<&str>| {
        lines(Fixture {
            current_desktop: current.map(text),
            session_desktop: session.map(text),
            ..Fixture::default()
        })
        .into_iter()
        .find(|line| matches!(line, Line::Desktop { .. }))
    };
    let line = |name: &str, session: Option<&str>| {
        Some(Line::Desktop {
            name: text(name),
            session: session.map(text),
        })
    };
    assert_eq!(
        desktop(Some("GNOME"), Some("gnome")),
        line("GNOME", Some("gnome"))
    );
    assert_eq!(desktop(Some("KDE"), None), line("KDE", None));
    assert_eq!(desktop(None, Some("plasma")), line("plasma", None));
    assert_eq!(desktop(None, None), None);
    // an empty name counts as set (characterized, not endorsed)
    assert_eq!(desktop(Some(""), Some("")), line("", Some("")));
    assert_eq!(desktop(Some(""), None), line("", None));
    assert_eq!(desktop(None, Some("")), line("", None));
    assert_eq!(desktop(Some("GNOME"), Some("")), line("GNOME", Some("")));
}

/// `session_type_line` of `test_nix_startup_log`.
#[test]
fn log_session_type_line() {
    let session = |value: Option<&str>| {
        lines(Fixture {
            session_type: value.map(text),
            ..Fixture::default()
        })
        .into_iter()
        .find(|line| matches!(line, Line::SessionType(_)))
    };
    assert_eq!(
        session(Some("wayland")),
        Some(Line::SessionType(text("wayland")))
    );
    assert_eq!(session(Some("")), Some(Line::SessionType(text(""))));
    assert_eq!(session(None), None);
}

/// `distribution_line` of `test_nix_startup_log`.
#[test]
fn log_distribution_line() {
    let distribution = |file: Option<&str>| {
        lines(Fixture {
            os_release: file.map(text),
            ..Fixture::default()
        })
        .pop()
        .expect("a last line")
    };
    let line = |name: &str, version: &str| Line::Distribution {
        name: text(name),
        version: text(version),
    };
    assert_eq!(distribution(None), Line::MissingOsRelease);
    assert_eq!(
        distribution(Some("NAME=\"Ubuntu\"\r\nVERSION_ID='24.04'\r\n")),
        line("Ubuntu", "24.04")
    );
    // The last line of a key wins, and an empty value leaves the earlier one.
    assert_eq!(
        distribution(Some(
            "NAME=A\nNAME=B\nNAME=\nVERSION_ID=1\nVERSION_ID=\"\"\n"
        )),
        line("B", "1")
    );
    assert_eq!(
        distribution(Some("NAME=NixOS\nBUILD_ID=\"26.05\"\n")),
        line("NixOS", "26.05")
    );
    assert_eq!(
        distribution(Some("NAME=\"Arch Linux\"")),
        line("Arch Linux", "rolling")
    );
    assert_eq!(distribution(Some("")), line("Unknown", "Unknown"));
}

/// Every read fails: only the core count and the missing file are logged.
#[test]
fn failed_reads_log_no_line() {
    assert_eq!(lines(Fixture::default()), [CORES, Line::MissingOsRelease]);
}

#[test]
fn each_new_physical_id_logs_a_pair() {
    let socket =
        |id: i32| format!("model name\t: CPU {id}\ncpu MHz\t\t: {id}00.5\nphysical id\t: {id}\n\n");
    assert_eq!(
        cpuinfo(&(socket(0) + &socket(0) + &socket(1) + &socket(0))),
        [
            name("CPU 0"),
            speed("000.5"),
            name("CPU 1"),
            speed("100.5"),
            name("CPU 0"),
            speed("000.5"),
        ]
    );
}

/// Characterized, not endorsed.
#[test]
fn missing_and_blank_cpu_values_are_null() {
    // Never read.
    assert_eq!(
        cpuinfo("physical id\t: 0\n\n"),
        [Line::CpuName(None), Line::CpuSpeed(None)]
    );
    // Nothing but padding, and nothing but the newline.
    assert_eq!(
        cpuinfo("model name\t: \ncpu MHz\t:\nphysical id\t: 0\n\n"),
        [Line::CpuName(None), Line::CpuSpeed(None)]
    );
    // No ':' keeps the earlier value.
    assert_eq!(
        cpuinfo("model name : A\nmodel name\ncpu MHz : 1\nphysical id : 0\n\n"),
        [name("A"), speed("1")]
    );
    // A NUL ends the line's text, and the last byte before it is the one cut.
    assert_eq!(
        cpuinfo("model name : AB\0C\ncpu MHz : 1\nphysical id : 0\n\n"),
        [name("A"), speed("1")]
    );
}

#[test]
fn a_file_without_a_last_blank_line_logs_nothing() {
    assert_eq!(cpuinfo("model name : A\nphysical id : 0\n"), []);
    assert_eq!(cpuinfo(""), []);
}

fn flatpak(file: Option<&str>) -> Vec<Line> {
    lines(Fixture {
        flatpak: Some(file.map(text)),
        os_release: Some(text("NAME=Host\n")),
        ..Fixture::default()
    })
}

fn field(field: FlatpakField, value: &str) -> Line {
    Line::Flatpak(field, text(value))
}

#[test]
fn flatpak_replaces_the_distribution() {
    let file = "[Application]\nname=com.obsproject.Studio\nruntime=runtime/org.kde.Platform/x86_64/6.8\n\
                [Instance]\nbranch=stable\narch=x86_64\napp-commit=0123abcd\n\
                app-extensions=com.obs.Plugin.A=aa11;com.obs.Plugin.B=bb22\n\
                runtime-extensions=org.freedesktop.Platform.GL.default=cc33\nflatpak-version=1.16.1\n";
    let extension = |name: &str| Line::Extension(text(name));
    assert_eq!(
        flatpak(Some(file)),
        [
            CORES,
            field(FlatpakField::Branch, "stable"),
            field(FlatpakField::Arch, "x86_64"),
            field(FlatpakField::Commit, "0123abcd"),
            field(FlatpakField::Runtime, "runtime/org.kde.Platform/x86_64/6.8"),
            Line::AppExtensions,
            extension("com.obs.Plugin.A"),
            extension("com.obs.Plugin.B"),
            Line::RuntimeExtensions,
            extension("org.freedesktop.Platform.GL.default"),
            field(FlatpakField::FrameworkVersion, "1.16.1"),
        ]
    );
}

#[test]
fn flatpak_defaults_and_an_unreadable_file() {
    assert_eq!(
        flatpak(Some("")),
        [
            CORES,
            field(FlatpakField::Branch, "none"),
            field(FlatpakField::Arch, "unknown"),
            field(FlatpakField::Commit, "unknown"),
            field(FlatpakField::Runtime, "none"),
            field(FlatpakField::FrameworkVersion, "unknown"),
        ]
    );
    assert_eq!(flatpak(None), [CORES, Line::UnreadableFlatpakInfo]);
}

/// The heading is logged for a list without a name; `=hash` logs no line
/// (#3473, the difference `nix_system_info::extension_name` documents).
#[test]
fn flatpak_extensions_without_a_name() {
    let lines = flatpak(Some("[Instance]\napp-extensions=;=dd44;;a=1;\n"));
    let heading = lines
        .iter()
        .position(|line| *line == Line::AppExtensions)
        .expect("a heading");
    assert_eq!(
        lines[heading..],
        [
            Line::AppExtensions,
            Line::Extension(text("a")),
            field(FlatpakField::FrameworkVersion, "unknown"),
        ]
    );
}

#[test]
fn freebsd_reads_the_model_and_dmesg() {
    let processor = |model: Option<&str>, dmesg: Option<&str>| {
        let mut lines = lines(Fixture {
            processor: Some(Processor::Dmesg {
                model: model.map(text),
                dmesg: dmesg.map(text),
            }),
            ..Fixture::default()
        });
        lines.truncate(lines.len() - 2);
        lines
    };
    assert_eq!(
        processor(
            Some("Intel(R) Xeon(R)"),
            Some("real memory = 1\nCPU: Intel(R) Xeon(R) (2400.10-MHz K8-class CPU)\n")
        ),
        [name("Intel(R) Xeon(R)"), speed("2400.10")]
    );
    // The last CPU line wins; one that ends at its '(' is passed over.
    assert_eq!(
        processor(None, Some("CPU: a (1-MHz)\nCPU: b (2-MHz)\nCPU: c (")),
        [speed("2")]
    );
    assert_eq!(
        processor(Some("A"), Some("")),
        [name("A"), Line::CpuSpeed(None)]
    );
    assert_eq!(processor(Some("A"), None), [name("A"), Line::MissingDmesg]);
}

/// OpenBSD logs neither the distribution nor the session, and its memory line
/// has no free memory.
#[test]
fn openbsd_logs_cores_memory_and_kernel() {
    let mut host = Fake::<false>::new(Fixture {
        memory: Some(Memory::Physical(17_163_091_968)),
        kernel: Some(Kernel {
            sysname: text("OpenBSD"),
            release: text("7.8"),
        }),
        flatpak: Some(Some(text(""))),
        os_release: Some(text("NAME=x\n")),
        current_desktop: Some(text("x")),
        session_type: Some(text("x")),
        x11: true,
        ..Fixture::default()
    });
    log_system_info(&mut host);
    assert_eq!(
        host.events,
        [
            Event::Line(CORES),
            Event::Line(Line::PhysicalMemory { total_mb: 16_368 }),
            Event::Line(Line::Kernel(Kernel {
                sysname: text("OpenBSD"),
                release: text("7.8"),
            })),
            Event::X11,
        ]
    );
}
