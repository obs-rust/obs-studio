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

pub fn log_system_info(_host: &mut impl Host) {
    todo!()
}
