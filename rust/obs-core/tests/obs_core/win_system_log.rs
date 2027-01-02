//! Tier 1. Mirror test_windows_system_log with a fixed host, including
//! registry combinations that a real startup cannot exercise all at once.

use obs_core::win_system_info::{Feature, fallback_line, value_line};
use obs_core::win_system_log::{Entry, Host, Version, log_system_info};

pub(super) struct Machine {
    pub version: Version,
    pub cores: (i32, i32),
    pub memory: (u64, u64),
    pub emulated: bool,
    pub values: [Option<u32>; 6],
    pub reads: Vec<usize>,
    pub entries: Vec<Entry>,
}

impl Machine {
    pub fn new() -> Self {
        Self {
            version: Version {
                major: 10,
                minor: 0,
                build: 19042,
                revision: 7,
            },
            cores: (4, 8),
            memory: ((8192 << 20) + 5, (3072 << 20) - 1),
            emulated: false,
            values: [None; 6],
            reads: vec![],
            entries: vec![],
        }
    }
}

impl Host for Machine {
    fn version(&mut self) -> Version {
        self.version
    }

    fn cores(&mut self) -> (i32, i32) {
        self.cores
    }

    fn memory_bytes(&mut self) -> (u64, u64) {
        self.memory
    }

    fn emulated(&mut self) -> bool {
        self.emulated
    }

    fn user_dword(&mut self, key: &str, name: &str) -> Option<u32> {
        let index = match (key, name) {
            (r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "AppCaptureEnabled") => 0,
            (r"SOFTWARE\Policies\Microsoft\Windows\GameDVR", "AllowGameDVR") => 1,
            (r"System\GameConfigStore", "GameDVR_Enabled") => 2,
            (r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "HistoricalCaptureEnabled") => 3,
            (r"Software\Microsoft\GameBar", "AutoGameModeEnabled") => 4,
            (r"Software\Microsoft\GameBar", "AllowAutoGameMode") => 5,
            other => panic!("unexpected registry read {other:?}"),
        };
        self.reads.push(index);
        self.values[index]
    }

    fn emit(&mut self, entry: Entry) {
        self.entries.push(entry);
    }
}

#[test]
fn startup_log() {
    let mut host = Machine::new();
    host.emulated = true;
    host.values = [Some(1), Some(0), Some(2), Some(0), Some(0), Some(1)];
    log_system_info(&mut host);
    assert_eq!(host.reads, [0, 1, 2, 3, 4]);
    assert_eq!(
        host.entries,
        [
            Entry::Processor,
            Entry::Cores {
                physical: 4,
                logical: 8,
            },
            Entry::Memory {
                total_mb: 8192,
                free_mb: 3071,
            },
            Entry::Windows(host.version),
            Entry::EmulationWarning,
            Entry::Administrator,
            Entry::GamingHeading,
            Entry::Setting(value_line(Feature::GameBar, 1)),
            Entry::Setting(value_line(Feature::GameDvrAllowed, 0)),
            Entry::Setting(value_line(Feature::GameDvr, 2)),
            Entry::Setting(value_line(Feature::GameDvrBgRecording, 0)),
            Entry::Setting(value_line(Feature::GameMode, 0)),
            Entry::SecurityProducts,
            Entry::ConflictingSoftware,
        ]
    );
}

#[test]
fn pre_windows_10_skips_registry_and_heading() {
    let mut host = Machine::new();
    host.version.major = 6;
    host.version.minor = 3;
    log_system_info(&mut host);
    assert!(host.reads.is_empty());
    assert!(!host.entries.contains(&Entry::EmulationWarning));
    assert_eq!(
        &host.entries[4..],
        [
            Entry::Administrator,
            Entry::SecurityProducts,
            Entry::ConflictingSoftware
        ]
    );
}

#[test]
fn missing_game_mode_retries_then_checks_build() {
    for (build, legacy, expected) in [
        (19041, None, None),
        (19042, None, fallback_line(Feature::GameMode, 19042)),
        (19042, Some(0), Some(value_line(Feature::GameMode, 0))),
        (19041, Some(3), Some(value_line(Feature::GameMode, 3))),
    ] {
        let mut host = Machine::new();
        host.version.build = build;
        host.values[5] = legacy;
        log_system_info(&mut host);
        assert_eq!(host.reads, [0, 1, 2, 3, 4, 5]);
        assert_eq!(host.entries[5], Entry::GamingHeading);
        assert_eq!(
            &host.entries[6..host.entries.len() - 2],
            expected.map(Entry::Setting).as_slice()
        );
    }
}
