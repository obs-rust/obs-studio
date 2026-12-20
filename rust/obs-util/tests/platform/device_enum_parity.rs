//! Tier 3: `obs_util::device_enum` against the original
//! `util/windows/device-enum.c.h` (oracle/device_enum_windows.c), both over
//! the same fake DXGI factory and adapters.
//!
//! Tier 2 (`test/cmocka`) cannot reach this file: `enum_graphics_device_luids()`
//! creates a real `IDXGIFactory1` and asks a real GPU driver for its adapters,
//! so the failure and skip branches stay untaken there. This file drives the
//! unchanged C unit through the oracle's fake factory and fake adapters --
//! `CreateDXGIFactory1()` failing, a factory with no adapters, an adapter whose
//! `GetDesc()` fails, and a callback that refuses an adapter -- and the safe
//! core through [`Fake`] with the same table, and compares the two exactly:
//! the ordered step trace (the vocabulary is the one `device_enum_fake.rs`
//! records) and whether the factory was created.
//!
//! The adapters' LUIDs come from the same table on both sides, so the trace
//! also pins how the C reads `DXGI_ADAPTER_DESC::AdapterLuid` into one 64-bit
//! value.

#![cfg(windows)]

use obs_c_oracle::device_enum::{
    ALL_DESCS_FAIL, EVERY_ADAPTER, FACTORY_FAILS, NO_ADAPTERS, ONE_ADAPTER, SCENARIO_COUNT,
    SKIPS_FAILED_DESC, SKIPS_THEN_STOPS, STOPS_AT_SECOND, oracle_device_enum_result,
    oracle_device_enum_run, oracle_device_enum_trace_at, oracle_device_enum_trace_len,
};

use super::device_enum_fake::{Fake, luid, run};

/// The oracle keeps its host in statics, so its tests take turns even though
/// the test binary runs them in parallel.
static ORACLE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn oracle() -> std::sync::MutexGuard<'static, ()> {
    ORACLE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// One scenario's comparable outcome.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    trace: Vec<String>,
    factory_created: bool,
}

/// The scenario's adapters, as the oracle's `oracle_device_enum_arm()`
/// configures its own: `Some(luid)` when `GetDesc()` succeeds, `None` when it
/// fails.
fn adapters(scenario: i32) -> Vec<Option<u64>> {
    match scenario {
        ONE_ADAPTER => vec![Some(luid(0))],
        STOPS_AT_SECOND | EVERY_ADAPTER => vec![Some(luid(0)), Some(luid(1)), Some(luid(2))],
        SKIPS_FAILED_DESC => vec![None, Some(luid(1))],
        SKIPS_THEN_STOPS => vec![Some(luid(0)), None, Some(luid(2)), Some(luid(3))],
        ALL_DESCS_FAIL => vec![None, None],
        FACTORY_FAILS | NO_ADAPTERS => Vec::new(),
        _ => Vec::new(),
    }
}

/// The index the scenario's callback refuses, if any.
fn stop_index(scenario: i32) -> Option<u32> {
    match scenario {
        STOPS_AT_SECOND => Some(1),
        SKIPS_THEN_STOPS => Some(3),
        _ => None,
    }
}

/// Run one scenario through the Rust core, configuring the fake the way the
/// oracle's `oracle_device_enum_arm()` configures its own.
fn run_ours(scenario: i32) -> Outcome {
    let mut host = Fake::with_adapters(adapters(scenario));
    host.factory_fails = scenario == FACTORY_FAILS;

    let factory_created = run(&mut host, stop_index(scenario));
    Outcome {
        trace: host.events(),
        factory_created,
    }
}

/// Read the oracle's outcome for the scenario it just ran.
fn run_theirs(scenario: i32) -> Outcome {
    // SAFETY: the oracle owns its statics and the test binary takes turns;
    // every pointer is valid until the next run.
    unsafe {
        oracle_device_enum_run(scenario);
        let trace = (0..oracle_device_enum_trace_len())
            .map(|index| {
                core::ffi::CStr::from_ptr(oracle_device_enum_trace_at(index))
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        Outcome {
            trace,
            factory_created: oracle_device_enum_result() != 0,
        }
    }
}

#[test]
fn every_scenario_matches_the_original_c() {
    let _oracle = oracle();
    let mut last_scenario = -1;
    for scenario in 0..SCENARIO_COUNT {
        last_scenario = scenario;
        let ours = run_ours(scenario);
        let theirs = run_theirs(scenario);
        assert_eq!(ours, theirs, "scenario {scenario} differs");
    }
    assert_eq!(last_scenario, SCENARIO_COUNT - 1);
}

#[test]
fn the_c_reads_the_adapter_luid_the_way_the_fake_writes_it() {
    let _oracle = oracle();
    let theirs = run_theirs(EVERY_ADAPTER);

    // The fake's own definition, `LowPart` 0x1000 + i and `HighPart`
    // 0x2000 + i, as one 64-bit value.
    assert_eq!(luid(0), 0x2000_0000_1000);
    assert_eq!(
        theirs.trace,
        [
            "factory:ok".to_string(),
            "enum:0:ok".to_string(),
            "desc:0:ok".to_string(),
            "release-adapter:0".to_string(),
            format!("offer:0:{}", luid(0)),
            "enum:1:ok".to_string(),
            "desc:1:ok".to_string(),
            "release-adapter:1".to_string(),
            format!("offer:1:{}", luid(1)),
            "enum:2:ok".to_string(),
            "desc:2:ok".to_string(),
            "release-adapter:2".to_string(),
            format!("offer:2:{}", luid(2)),
            "enum:3:end".to_string(),
            "release-factory".to_string(),
        ]
    );
    assert!(theirs.factory_created);
}

#[test]
fn a_failed_factory_creation_makes_no_other_call_on_either_side() {
    let _oracle = oracle();
    let theirs = run_theirs(FACTORY_FAILS);
    let ours = run_ours(FACTORY_FAILS);

    assert_eq!(theirs.trace, ["factory:failed"]);
    assert!(!theirs.factory_created);
    assert_eq!(ours, theirs);
}
