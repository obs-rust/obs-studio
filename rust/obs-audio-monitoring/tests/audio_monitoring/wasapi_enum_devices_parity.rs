//! Tier 3 parity for the Windows WASAPI monitor's device enumeration (#7051):
//! the safe Rust core against the unchanged
//! `libobs/audio-monitoring/win32/wasapi-enum-devices.c.h` over the same fake
//! COM host (oracle/wasapi_enum_devices_windows.c), whose adapter the hybrid
//! keeps is compiled from the same header
//! (oracle/wasapi_enum_devices_adapter_windows.c).
//!
//! Every scenario of the C's branches runs on both sides: the trace of the
//! calls it made must be identical call for call, and so must the number of
//! callbacks and the one answer (`devices_match()`, the availability check, or
//! 0 for an enumeration).
//!
//! One test runs every scenario in order: the oracle keeps its state in
//! file-scope statics that the other WASAPI parity tests drive too, so this
//! one holds [`lock_oracle()`] first, and no two scenarios then run at once.

#![cfg(windows)]

use std::ffi::CStr;

use obs_audio_monitoring::wasapi_enum_devices;
use obs_c_oracle::wasapi_enum_devices as oracle;

use super::wasapi_enum_fake::Fake;
use super::wasapi_monitor_parity::lock_oracle;

/// What one scenario did, as either side sees it.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    /// The calls the scenario made, in order.
    trace: Vec<String>,
    /// How many times the device callback ran.
    callbacks: usize,
    /// `devices_match()`, the availability answer, or `false` for an
    /// enumeration.
    result: bool,
}

/// The scenarios that walk the endpoints, in the oracle's numbering.
const ENUMERATION_SCENARIOS: [i32; 10] = [
    oracle::ENUM_TWO_DEVICES,
    oracle::ENUM_CALLBACK_STOPS,
    oracle::ENUM_CREATE_FAILS,
    oracle::ENUM_ENDPOINTS_FAIL,
    oracle::ENUM_COUNT_FAILS,
    oracle::ENUM_ITEM_FAILS,
    oracle::ENUM_GET_ID_FAILS,
    oracle::ENUM_OPEN_STORE_FAILS,
    oracle::ENUM_GET_VALUE_FAILS,
    oracle::ENUM_NO_DEVICES,
];

/// The scenarios that call `devices_match()` and the availability check, in
/// the oracle's numbering.
const MATCH_SCENARIOS: [i32; 12] = [
    oracle::ENUM_MATCH_NULL_LEFT,
    oracle::ENUM_MATCH_NULL_RIGHT,
    oracle::ENUM_MATCH_EQUAL,
    oracle::ENUM_MATCH_DIFFERENT,
    oracle::ENUM_MATCH_DEFAULT_LEFT,
    oracle::ENUM_MATCH_DEFAULT_RIGHT,
    oracle::ENUM_MATCH_DEFAULT_BOTH,
    oracle::ENUM_MATCH_DEFAULT_MISMATCH,
    oracle::ENUM_MATCH_DEFAULT_ENDPOINT_FAILS,
    oracle::ENUM_MATCH_DEFAULT_GET_ID_FAILS,
    oracle::ENUM_MATCH_DEFAULT_CREATE_FAILS,
    oracle::ENUM_AVAILABLE,
];

/// One scenario, run on the unchanged C.
fn c_scenario(scenario: i32) -> Outcome {
    unsafe { oracle::oracle_wasapi_enum_run(scenario) };
    let len = unsafe { oracle::oracle_wasapi_enum_trace_len() };
    let trace = (0..len)
        .map(|index| {
            // SAFETY: the oracle returns a NUL-terminated event for every
            // index below the length it just reported.
            unsafe { CStr::from_ptr(oracle::oracle_wasapi_enum_trace_at(index)) }
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    Outcome {
        trace,
        callbacks: unsafe { oracle::oracle_wasapi_enum_callbacks() },
        result: unsafe { oracle::oracle_wasapi_enum_result() } != 0,
    }
}

/// One enumeration scenario, run on the Rust core.
fn rust_enumeration(scenario: i32) -> Outcome {
    let mut fake = Fake::new();
    match scenario {
        oracle::ENUM_TWO_DEVICES => {}
        oracle::ENUM_CALLBACK_STOPS => fake.callback_continue = false,
        oracle::ENUM_CREATE_FAILS => fake.create_fails = true,
        oracle::ENUM_ENDPOINTS_FAIL => fake.enum_fails = true,
        oracle::ENUM_COUNT_FAILS => fake.count_fails = true,
        oracle::ENUM_ITEM_FAILS => fake.item_fails[0] = true,
        oracle::ENUM_GET_ID_FAILS => fake.get_id_fails[0] = true,
        oracle::ENUM_OPEN_STORE_FAILS => fake.open_store_fails[0] = true,
        oracle::ENUM_GET_VALUE_FAILS => fake.get_value_fails[0] = true,
        oracle::ENUM_NO_DEVICES => fake.devices.clear(),
        other => unreachable!("not an enumeration scenario: {other}"),
    }

    wasapi_enum_devices::enumerate_devices(&mut fake);

    Outcome {
        trace: fake.trace,
        callbacks: fake.callbacks.len(),
        result: false,
    }
}

/// One `devices_match()` or availability scenario, run on the Rust core.
fn rust_match(scenario: i32) -> Outcome {
    let mut fake = Fake::new();
    let result = match scenario {
        oracle::ENUM_MATCH_NULL_LEFT => {
            wasapi_enum_devices::devices_match(&mut fake, None, Some(b"id-0"))
        }
        oracle::ENUM_MATCH_NULL_RIGHT => {
            wasapi_enum_devices::devices_match(&mut fake, Some(b"id-0"), None)
        }
        oracle::ENUM_MATCH_EQUAL => {
            wasapi_enum_devices::devices_match(&mut fake, Some(b"id-0"), Some(b"id-0"))
        }
        oracle::ENUM_MATCH_DIFFERENT => {
            wasapi_enum_devices::devices_match(&mut fake, Some(b"id-0"), Some(b"id-1"))
        }
        oracle::ENUM_MATCH_DEFAULT_LEFT => {
            wasapi_enum_devices::devices_match(&mut fake, Some(b"default"), Some(b"id-0"))
        }
        oracle::ENUM_MATCH_DEFAULT_RIGHT => {
            wasapi_enum_devices::devices_match(&mut fake, Some(b"id-0"), Some(b"default"))
        }
        oracle::ENUM_MATCH_DEFAULT_BOTH => {
            wasapi_enum_devices::devices_match(&mut fake, Some(b"default"), Some(b"default"))
        }
        oracle::ENUM_MATCH_DEFAULT_MISMATCH => {
            wasapi_enum_devices::devices_match(&mut fake, Some(b"default"), Some(b"id-1"))
        }
        oracle::ENUM_MATCH_DEFAULT_ENDPOINT_FAILS => {
            fake.default_endpoint_fails = true;
            wasapi_enum_devices::devices_match(&mut fake, Some(b"default"), Some(b""))
        }
        oracle::ENUM_MATCH_DEFAULT_GET_ID_FAILS => {
            fake.default_get_id_fails = true;
            wasapi_enum_devices::devices_match(&mut fake, Some(b"default"), Some(b""))
        }
        oracle::ENUM_MATCH_DEFAULT_CREATE_FAILS => {
            fake.create_fails = true;
            wasapi_enum_devices::devices_match(&mut fake, Some(b"default"), Some(b""))
        }
        oracle::ENUM_AVAILABLE => wasapi_enum_devices::available(),
        other => unreachable!("not a match scenario: {other}"),
    };

    Outcome {
        trace: fake.trace,
        callbacks: fake.callbacks.len(),
        result,
    }
}

#[test]
fn the_core_matches_the_c_reference() {
    let _oracle = lock_oracle();

    for scenario in ENUMERATION_SCENARIOS {
        assert_eq!(
            rust_enumeration(scenario),
            c_scenario(scenario),
            "enumeration scenario {scenario}"
        );
    }
    for scenario in MATCH_SCENARIOS {
        assert_eq!(
            rust_match(scenario),
            c_scenario(scenario),
            "match scenario {scenario}"
        );
    }
}
