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
    clippy::unimplemented,
    clippy::unreachable
)]

use obs_util::config_file::Config;
use obs_util::dstr::{Dstr, cstr, strlist_split};

use crate::nix_system_info::{self as info, DesktopForm, OsReleaseKey, VersionFallback};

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
pub fn log_system_info(_host: &mut impl Host) {
    todo!()
}
