//! Windows startup log order and gaming settings from `obs-windows-system-log.c.h`.
//! The version and the five settings belong to one startup call.

use crate::win_system_info;

/// The fields of `win_version_info` used by the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: i32,
    pub minor: i32,
    pub build: i32,
    pub revision: i32,
}

/// One entry in the startup sequence. The four native probes can themselves
/// log zero or more lines, depending on the machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    Processor,
    Cores { physical: i32, logical: i32 },
    Memory { total_mb: u32, free_mb: u32 },
    Windows(Version),
    EmulationWarning,
    Administrator,
    GamingHeading,
    Setting(win_system_info::Line),
    SecurityProducts,
    ConflictingSoftware,
}

pub trait Host {
    fn version(&mut self) -> Version;
    fn cores(&mut self) -> (i32, i32);
    fn memory_bytes(&mut self) -> (u64, u64);
    fn emulated(&mut self) -> bool;
    /// `None` on any failed read. A zero value is a successful read.
    fn user_dword(&mut self, key: &str, name: &str) -> Option<u32>;
    fn emit(&mut self, entry: Entry);
}

/// Order matters: support tools read this sequence, and Windows consults
/// the old Game Mode value only if the first read failed.
pub fn log_system_info(host: &mut impl Host) {
    let version = host.version();
    host.emit(Entry::Processor);
    let (physical, logical) = host.cores();
    host.emit(Entry::Cores { physical, logical });
    let (total, free) = host.memory_bytes();
    host.emit(Entry::Memory {
        total_mb: win_system_info::mb(total),
        free_mb: win_system_info::mb(free),
    });
    let current = host.version();
    host.emit(Entry::Windows(current));
    if host.emulated() {
        host.emit(Entry::EmulationWarning);
    }
    host.emit(Entry::Administrator);
    let packed = win_system_info::version(version.major as u32, version.minor as u32);
    if win_system_info::gaming_logged(packed) {
        log_gaming_features(host, version.build as u32);
    }
    host.emit(Entry::SecurityProducts);
    host.emit(Entry::ConflictingSoftware);
}

fn log_gaming_features(host: &mut impl Host, build: u32) {
    use win_system_info::Feature;

    const BAR: &str = r"Software\Microsoft\Windows\CurrentVersion\GameDVR";
    const POLICY: &str = r"SOFTWARE\Policies\Microsoft\Windows\GameDVR";
    const DVR: &str = r"System\GameConfigStore";
    const MODE: &str = r"Software\Microsoft\GameBar";

    // Complete all the reads before logging, just as the original does.
    let values = [
        host.user_dword(BAR, "AppCaptureEnabled"),
        host.user_dword(POLICY, "AllowGameDVR"),
        host.user_dword(DVR, "GameDVR_Enabled"),
        host.user_dword(BAR, "HistoricalCaptureEnabled"),
        host.user_dword(MODE, "AutoGameModeEnabled")
            .or_else(|| host.user_dword(MODE, "AllowAutoGameMode")),
    ];
    host.emit(Entry::GamingHeading);
    for (feature, value) in Feature::ALL.into_iter().zip(values) {
        let line = match value {
            Some(value) => Some(win_system_info::value_line(feature, value)),
            None => win_system_info::fallback_line(feature, build),
        };
        if let Some(line) = line {
            host.emit(Entry::Setting(line));
        }
    }
}
