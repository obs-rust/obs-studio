//! Tier 3. Compare the Windows version, both architecture flags, physical
//! memory, core counts, gaming entries and the positions of native probes.
//! Both loggers write their actual level, printf format and formatted bytes
//! into the same recorder. No intentional differences for defined inputs.
//! GlobalMemoryStatusEx failure leaves C's fields uninitialized, so the
//! fixture models success only. The live Rust host uses zeroes on failure.
#![cfg(windows)]

use std::ffi::CStr;
use std::sync::Mutex;

use obs_c_oracle::win_system_log::{
    Fixture, oracle_wsl_blog, oracle_wsl_reset, oracle_wsl_run, oracle_wsl_trace,
};
use obs_core::ffi::win_system_log::Log;
use obs_core::win_system_log::{Version, log_system_info};
use proptest::prelude::*;

use super::win_system_log::Machine;

// The Windows test executable links obs-core without libobs. Supply its
// four private probes here and record exactly where the logger calls them.
#[unsafe(no_mangle)]
extern "C" fn obs_windows_log_processor_info() {
    // SAFETY: static format, no arguments.
    unsafe { oracle_wsl_blog(0, c"processor".as_ptr()) }
}

#[unsafe(no_mangle)]
extern "C" fn obs_windows_log_admin_status() {
    // SAFETY: static format, no arguments.
    unsafe { oracle_wsl_blog(0, c"admin".as_ptr()) }
}

#[unsafe(no_mangle)]
extern "C" fn obs_windows_log_security_products() {
    // SAFETY: static format, no arguments.
    unsafe { oracle_wsl_blog(0, c"security".as_ptr()) }
}

#[unsafe(no_mangle)]
extern "C" fn obs_windows_log_conflicting_software() {
    // SAFETY: static format, no arguments.
    unsafe { oracle_wsl_blog(0, c"conflicts".as_ptr()) }
}

fn trace() -> String {
    // SAFETY: the recorder's thread-local string lives until the next log.
    unsafe {
        CStr::from_ptr(oracle_wsl_trace())
            .to_str()
            .unwrap()
            .to_owned()
    }
}

fn compare(f: Fixture) {
    // The original C uses file statics for win_ver and win_build.
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap();
    // SAFETY: the fixture lives through the synchronous call.
    unsafe { oracle_wsl_run(&f) };
    let expected = trace();
    // SAFETY: the trace has been copied and this resets only our thread.
    unsafe { oracle_wsl_reset() };
    let mut host = Machine::new();
    host.version = Version {
        major: f.major,
        minor: f.minor,
        build: f.build,
        revision: f.revision,
    };
    host.cores = (f.physical, f.logical);
    host.memory = (f.total, f.available);
    host.emulated = f.emulated;
    host.values = std::array::from_fn(|i| (f.status[i] == 0).then_some(f.values[i]));
    log_system_info(&mut host);
    let log = Log {
        blog: oracle_wsl_blog,
        processor: obs_windows_log_processor_info,
        administrator: obs_windows_log_admin_status,
        security: obs_windows_log_security_products,
        conflicts: obs_windows_log_conflicting_software,
    };
    for entry in host.entries {
        // SAFETY: the oracle formats printf arguments like blog. Every
        // callback records on this thread and the release string is static.
        unsafe { log.write(entry, || (c"fixture".as_ptr(), f.b64, f.arm64)) }
    }
    assert_eq!(trace(), expected, "{f:?}");
}

#[test]
fn version_gate_and_missing_values_match_c() {
    for (major, build) in [(6, 9600), (10, 19041), (10, 19042), (10, 26100)] {
        for mask in 0..64 {
            compare(Fixture {
                major,
                build,
                status: std::array::from_fn(|i| mask & (1 << i)),
                values: [0, 1, 2, 0, 0, 1],
                total: 8 << 30,
                available: (1 << 30) - 1,
                b64: true,
                ..Fixture::default()
            });
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(128)))]

    #[test]
    fn startup_log_matches_c(
        major in 6..=11i32,
        minor in 0..=3i32,
        build in 7600..=30000i32,
        revision in 0..=9999i32,
        cores in (1..=128i32, 1..=256i32),
        memory in any::<(u64, u64)>(),
        flags in any::<(bool, bool, bool)>(),
        missing in any::<[bool; 6]>(),
        values in prop::array::uniform6(prop_oneof![Just(0), any::<u32>()]),
    ) {
        compare(Fixture {
            major, minor, build, revision,
            physical: cores.0, logical: cores.1,
            total: memory.0, available: memory.1,
            emulated: flags.0, arm64: flags.1, b64: flags.2,
            status: missing.map(i32::from), values,
        });
    }
}
