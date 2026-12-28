//! Safe core of `libobs/obs-nix-system-log.c.h`: `log_system_info()`, the
//! system information `obs_startup()` logs on Linux and the BSDs.
//!
//! [`log_system_info`] decides which lines are logged, in what order and with
//! which values. The [`Host`] reads the files, the environment and the kernel
//! and writes each [`Line`]; the line rules are [`crate::nix_system_info`]'s.
//!
//! Characterized, not endorsed, and kept: a value the C prints from a `NULL`
//! string (a cpuinfo block with no speed, an all-blank model name) is
//! `None` here and logs `(null)`, as glibc's `printf` writes it; a
//! `dmesg.boot` without a speed logs `CPU Speed: (null)MHz`; the last byte of
//! a cpuinfo value is cut even when the file ends without a newline.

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

use obs_util::config_file::Config;
use obs_util::dstr::{Dstr, cstr, strlist_split};

use crate::nix_system_info::{self as info, OsReleaseKey, VersionFallback};

/// Where a host's processor lines come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Processor {
    /// Linux: the bytes of `/proc/cpuinfo`.
    Cpuinfo(Vec<u8>),
    /// FreeBSD: the `HW_MODEL` name and the bytes of `/var/run/dmesg.boot`,
    /// each `None` when it could not be read.
    Dmesg {
        model: Option<Vec<u8>>,
        dmesg: Option<Vec<u8>>,
    },
}

/// The memory a host reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Memory {
    /// Linux and FreeBSD: the `sysinfo()` fields, counted in `unit` bytes.
    Sysinfo {
        total: u64,
        free: u64,
        buffer: u64,
        unit: u32,
    },
    /// OpenBSD: `HW_PHYSMEM64`, in bytes.
    Physical(i64),
}

/// The `uname()` names that are logged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kernel {
    pub sysname: Vec<u8>,
    pub release: Vec<u8>,
}

/// A value of the Flatpak lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlatpakField {
    Branch,
    Arch,
    Commit,
    Runtime,
    FrameworkVersion,
}

/// One line of the log. Text is the bytes before the C string's NUL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    CpuName(Option<Vec<u8>>),
    /// The speed, without its `MHz`.
    CpuSpeed(Option<Vec<u8>>),
    MissingDmesg,
    Cores {
        physical: i32,
        logical: i32,
    },
    Memory {
        total_mb: u64,
        free_mb: u64,
    },
    PhysicalMemory {
        total_mb: i64,
    },
    Kernel(Kernel),
    MissingOsRelease,
    Distribution {
        name: Vec<u8>,
        version: Vec<u8>,
    },
    /// The only error line.
    UnreadableFlatpakInfo,
    Flatpak(FlatpakField, Vec<u8>),
    AppExtensions,
    RuntimeExtensions,
    Extension(Vec<u8>),
    Desktop {
        name: Vec<u8>,
        /// `XDG_SESSION_DESKTOP`, when both names are set.
        session: Option<Vec<u8>>,
    },
    SessionType(Vec<u8>),
}

/// What the log reads and where it goes.
pub trait Host {
    /// Whether this host logs the distribution or Flatpak, and the desktop
    /// session (not OpenBSD).
    const LOGS_SESSION: bool;

    /// The processor's sources, or `None` when this host logs no processor
    /// lines or has none to read.
    fn processor(&mut self) -> Option<Processor>;
    /// `os_get_physical_cores()` and `os_get_logical_cores()`.
    fn cores(&mut self) -> (i32, i32);
    fn memory(&mut self) -> Option<Memory>;
    fn kernel(&mut self) -> Option<Kernel>;
    /// Whether `/.flatpak-info` exists.
    fn in_flatpak(&mut self) -> bool;
    /// `/.flatpak-info`, or `None` when it cannot be opened.
    fn flatpak_info(&mut self) -> Option<Config>;
    /// `/etc/os-release`, or `None` when it cannot be opened.
    fn os_release(&mut self) -> Option<Vec<u8>>;
    /// An environment variable; an empty one is `Some`.
    fn env(&mut self, name: &str) -> Option<Vec<u8>>;
    /// Whether the platform is `OBS_NIX_PLATFORM_X11_EGL`.
    fn on_x11(&mut self) -> bool;
    /// `obs_nix_x11_log_info()`.
    fn log_x11_info(&mut self);
    fn log(&mut self, line: Line);
}

/// `log_system_info()`.
pub fn log_system_info<H: Host>(host: &mut H) {
    match host.processor() {
        Some(Processor::Cpuinfo(file)) => log_cpuinfo(host, &file),
        Some(Processor::Dmesg { model, dmesg }) => log_dmesg(host, model, dmesg.as_deref()),
        None => {}
    }
    let (physical, logical) = host.cores();
    host.log(Line::Cores { physical, logical });
    if let Some(memory) = host.memory() {
        host.log(memory_line(memory));
    }
    if let Some(kernel) = host.kernel() {
        host.log(Line::Kernel(kernel));
    }
    if H::LOGS_SESSION {
        if host.in_flatpak() {
            log_flatpak(host);
        } else {
            log_distribution(host);
        }
        log_desktop_session(host);
    }
    if host.on_x11() {
        host.log_x11_info();
    }
}

/// The lines of a file as `getline()` gives them to C string functions: each
/// with its newline, up to its first NUL.
fn lines(file: &[u8]) -> impl Iterator<Item = &[u8]> {
    file.split_inclusive(|&b| b == b'\n').map(cstr)
}

/// A `dstr`'s contents, or `None` for its `NULL` array.
fn text(value: &Dstr) -> Option<Vec<u8>> {
    (!value.as_bytes().is_empty()).then(|| value.as_bytes().to_vec())
}

/// The value of a cpuinfo line without its last byte (the newline) and the
/// padding around it, or `None` when the line has no value.
fn cpuinfo_value(line: &[u8]) -> Option<Dstr> {
    let start = line.get(info::value(line)?..)?;
    let mut value = Dstr::new();
    value.copy(start);
    value.resize(value.len().saturating_sub(1));
    value.depad();
    Some(value)
}

/// `log_processor_info()` on Linux: a pair of lines after each block whose
/// physical id is not the last one logged.
fn log_cpuinfo(host: &mut impl Host, file: &[u8]) {
    let mut physical_id = -1;
    let mut last_physical_id = -1;
    let mut name = Dstr::new();
    let mut speed = Dstr::new();
    for line in lines(file) {
        if info::is_name(line) {
            name = cpuinfo_value(line).unwrap_or(name);
        } else if info::is_speed(line) {
            speed = cpuinfo_value(line).unwrap_or(speed);
        } else if info::is_physical_id(line)
            && let Some(start) = info::value(line).and_then(|start| line.get(start..))
        {
            physical_id = info::physical_id(start);
        }
        if info::prints(line, physical_id, last_physical_id) {
            last_physical_id = physical_id;
            host.log(Line::CpuName(text(&name)));
            host.log(Line::CpuSpeed(text(&speed)));
        }
    }
}

/// `log_processor_info()` on FreeBSD: the model, then the speed of the last
/// `CPU: ` line that has one.
fn log_dmesg(host: &mut impl Host, model: Option<Vec<u8>>, dmesg: Option<&[u8]>) {
    if model.is_some() {
        host.log(Line::CpuName(model));
    }
    let Some(dmesg) = dmesg else {
        host.log(Line::MissingDmesg);
        return;
    };
    let mut speed = Dstr::new();
    for line in lines(dmesg).filter(|line| info::is_dmesg_cpu(line)) {
        if let Some(value) = info::dmesg_speed(line).and_then(|range| line.get(range)) {
            speed.ncopy(value);
        }
    }
    host.log(Line::CpuSpeed(text(&speed)));
}

/// `log_memory_info()`'s line.
fn memory_line(memory: Memory) -> Line {
    match memory {
        Memory::Sysinfo {
            total,
            free,
            buffer,
            unit,
        } => Line::Memory {
            total_mb: info::total_mb(total, unit),
            free_mb: info::free_mb(free, buffer, unit),
        },
        Memory::Physical(bytes) => Line::PhysicalMemory {
            total_mb: info::physmem_mb(bytes),
        },
    }
}

/// `log_distribution_info()`, with `read_distribution_info()`
/// (`obs-nix-os-release.h`): the last non-empty value of each key.
fn log_distribution(host: &mut impl Host) {
    let Some(file) = host.os_release() else {
        host.log(Line::MissingOsRelease);
        return;
    };
    let mut name = b"Unknown".to_vec();
    let mut version = Vec::new();
    let mut build_id = Vec::new();
    for line in lines(&file) {
        let Some((key, start)) = info::os_release_field(line) else {
            continue;
        };
        let start = line.get(start..).unwrap_or_default();
        let value = start.get(info::os_release_value(start)).unwrap_or_default();
        if value.is_empty() {
            continue;
        }
        let target = match key {
            OsReleaseKey::Name => &mut name,
            OsReleaseKey::VersionId => &mut version,
            OsReleaseKey::BuildId => &mut build_id,
        };
        *target = value.to_vec();
    }
    if version.is_empty() {
        version = match info::version_fallback(!build_id.is_empty(), || name.as_slice()) {
            VersionFallback::BuildId => build_id,
            VersionFallback::Rolling => b"rolling".to_vec(),
            VersionFallback::Unknown => b"Unknown".to_vec(),
        };
    }
    host.log(Line::Distribution { name, version });
}

/// `log_flatpak_info()`.
fn log_flatpak(host: &mut impl Host) {
    let Some(file) = host.flatpak_info() else {
        host.log(Line::UnreadableFlatpakInfo);
        return;
    };
    let instance = |name: &[u8]| file.get_string(b"Instance", name);
    let or = |value: Option<Vec<u8>>, default: &[u8]| value.unwrap_or_else(|| default.to_vec());
    for (field, value) in [
        (FlatpakField::Branch, or(instance(b"branch"), b"none")),
        (FlatpakField::Arch, or(instance(b"arch"), b"unknown")),
        (
            FlatpakField::Commit,
            or(instance(b"app-commit"), b"unknown"),
        ),
        (
            FlatpakField::Runtime,
            or(file.get_string(b"Application", b"runtime"), b"none"),
        ),
    ] {
        host.log(Line::Flatpak(field, value));
    }
    log_extensions(host, Line::AppExtensions, instance(b"app-extensions"));
    log_extensions(
        host,
        Line::RuntimeExtensions,
        instance(b"runtime-extensions"),
    );
    host.log(Line::Flatpak(
        FlatpakField::FrameworkVersion,
        or(instance(b"flatpak-version"), b"unknown"),
    ));
}

/// The heading and `log_flatpak_extensions()`: each name, without its commit
/// hash. Neither is logged when the key is missing.
fn log_extensions(host: &mut impl Host, heading: Line, extensions: Option<Vec<u8>>) {
    let Some(extensions) = extensions else {
        return;
    };
    host.log(heading);
    for entry in strlist_split(&extensions, b';', false) {
        if let Some(name) = info::extension_name(entry).and_then(|range| entry.get(range)) {
            host.log(Line::Extension(name.to_vec()));
        }
    }
}

/// `log_desktop_session_info()`.
fn log_desktop_session(host: &mut impl Host) {
    let current = host.env("XDG_CURRENT_DESKTOP");
    let session = host.env("XDG_SESSION_DESKTOP");
    let session_type = host.env("XDG_SESSION_TYPE");
    let (name, session) = match current {
        Some(current) => (Some(current), session),
        None => (session, None),
    };
    if let Some(name) = name {
        host.log(Line::Desktop { name, session });
    }
    if let Some(session_type) = session_type {
        host.log(Line::SessionType(session_type));
    }
}
