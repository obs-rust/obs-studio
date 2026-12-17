#![cfg(windows)]
//! Tier 3: the C Windows core module loader (`oracle/core_module_loader_win_windows.c`)
//! against the Rust core over the fake host (`fake::Fake`), for every
//! scenario: the ordered trace of absolute-path lookups, finds and logs,
//! the find count and the log count.

use core::ffi::CStr;

use obs_c_oracle::core_module_loader_win as oracle;

use super::module_load_core_win::fake::Fake;

const SCENARIOS: [(i32, &[&str], Option<usize>); 5] = [
    (oracle::CORE_MODULE_LOADER_ONE, &["obs"], None),
    (oracle::CORE_MODULE_LOADER_TWO, &["obs", "obs-ffmpeg"], None),
    (
        oracle::CORE_MODULE_LOADER_STOPS_FIRST,
        &["obs", "obs-ffmpeg"],
        Some(0),
    ),
    (
        oracle::CORE_MODULE_LOADER_STOPS_SECOND,
        &["obs", "obs-ffmpeg"],
        Some(1),
    ),
    (oracle::CORE_MODULE_LOADER_EMPTY, &[], None),
];

#[test]
fn parity_every_scenario() {
    for (scenario, modules, fail_at) in SCENARIOS {
        // SAFETY: the driver resets its host and runs one scenario; the trace
        // strings stay valid until the next run, and every one is copied out
        // before the Rust side runs.
        let (trace, find_count, log_count) = unsafe {
            oracle::oracle_core_module_loader_run(scenario);
            let trace = (0..oracle::oracle_core_module_loader_trace_len())
                .map(|index| {
                    CStr::from_ptr(oracle::oracle_core_module_loader_trace_at(index))
                        .to_string_lossy()
                        .into_owned()
                })
                .collect::<Vec<_>>();
            (
                trace,
                oracle::oracle_core_module_loader_find_count(),
                oracle::oracle_core_module_loader_log_count(),
            )
        };

        let fake = Fake::run(modules, fail_at);

        assert_eq!(trace, fake.trace, "trace, scenario {scenario}");
        assert_eq!(
            find_count,
            fake.finds.len(),
            "find count, scenario {scenario}"
        );
        assert_eq!(log_count, fake.logs.len(), "log count, scenario {scenario}");
    }
}
