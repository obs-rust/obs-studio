//! Tier 3 parity for the CoreAudio monitor's device enumeration (#7068):
//! the safe Rust core against the unchanged
//! `libobs/audio-monitoring/osx/coreaudio-enum-devices.c.h` and
//! `coreaudio-monitoring-available.c.h` over the same fake property store
//! (`oracle/coreaudio_enum_devices.c`), whose adapter the hybrid keeps is
//! compiled from the same header
//! (`oracle/coreaudio_enum_devices_adapter.c`).
//!
//! Every scenario of the C's branches runs on both sides: the trace of the
//! calls it made must be identical call for call, and so must the number of
//! callbacks and the one result (`devices_match()`, the availability answer,
//! the id `get_desktop_default_id()` produced, or empty for an enumeration).
use std::ffi::CStr;

use obs_audio_monitoring::coreaudio_enum_devices::{
    self, Host, devices_match, enumerate_devices, get_desktop_default_id,
};
use obs_c_oracle::coreaudio_enum_devices as oracle;

use super::coreaudio_enum_fake::Fake;

/// What one scenario did, as either side sees it.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    /// The calls the scenario made, in order.
    trace: Vec<String>,
    /// How many times the caller's callback ran.
    callbacks: usize,
    /// `devices_match()` or the availability answer; false for the other
    /// scenarios.
    result: bool,
    /// `get_desktop_default_id()`'s id; empty for the other scenarios.
    id: String,
}

fn oracle_outcome(scenario: i32) -> Outcome {
    unsafe { oracle::oracle_coreaudio_enum_run(scenario) };
    let len = unsafe { oracle::oracle_coreaudio_enum_trace_len() };
    let mut trace = Vec::with_capacity(len);
    for index in 0..len {
        let ptr = unsafe { oracle::oracle_coreaudio_enum_trace_at(index) };
        trace.push(
            unsafe { CStr::from_ptr(ptr) }
                .to_string_lossy()
                .into_owned(),
        );
    }
    let callbacks = unsafe { oracle::oracle_coreaudio_enum_callbacks() };
    let result = unsafe { oracle::oracle_coreaudio_enum_result() } != 0;
    let id_ptr = unsafe { oracle::oracle_coreaudio_enum_id() };
    let id = unsafe { CStr::from_ptr(id_ptr) }
        .to_string_lossy()
        .into_owned();
    Outcome {
        trace,
        callbacks,
        result,
        id,
    }
}

fn run_desktop(fake: &mut Fake) -> String {
    let mut id = None;
    get_desktop_default_id(fake, &mut id);
    match id {
        Some(s) => String::from_utf8_lossy(fake.cstr_bytes(s)).into_owned(),
        None => "(null)".to_owned(),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one arm per oracle scenario, each on its own fake world"
)]
fn rust_outcome(scenario: i32) -> Outcome {
    let mut fake = Fake::new();
    let mut result = false;
    let mut id = String::new();

    match scenario {
        oracle::ENUM_TWO_DEVICES => enumerate_devices(&mut fake),
        oracle::ENUM_CALLBACK_STOPS => {
            fake.callback_continue = false;
            enumerate_devices(&mut fake);
        }
        oracle::ENUM_STREAMS_ZERO_SKIPPED => {
            fake.world[0].stream_bytes = 0;
            enumerate_devices(&mut fake);
        }
        oracle::ENUM_LIST_SIZE_FAILS => {
            fake.list_size_fails = true;
            enumerate_devices(&mut fake);
        }
        oracle::ENUM_LIST_DATA_FAILS => {
            fake.list_data_fails = true;
            enumerate_devices(&mut fake);
        }
        oracle::ENUM_UID_FAILS => {
            fake.world[0].uid_fails = true;
            enumerate_devices(&mut fake);
        }
        oracle::ENUM_NAME_FAILS => {
            fake.world[0].name_fails = true;
            enumerate_devices(&mut fake);
        }
        oracle::ENUM_NAME_CONVERSION_FAILS => {
            fake.world[0].name_convert_fails = true;
            enumerate_devices(&mut fake);
        }
        oracle::ENUM_UID_CONVERSION_FAILS => {
            fake.world[0].uid_convert_fails = true;
            enumerate_devices(&mut fake);
        }
        oracle::ENUM_NO_DEVICES => {
            fake.listed.clear();
            enumerate_devices(&mut fake);
        }

        oracle::MATCH_NULL_LEFT => result = devices_match(&mut fake, None, Some(b"uid-0")),
        oracle::MATCH_NULL_RIGHT => result = devices_match(&mut fake, Some(b"uid-0"), None),
        oracle::MATCH_EQUAL => result = devices_match(&mut fake, Some(b"uid-0"), Some(b"uid-0")),
        oracle::MATCH_DIFFERENT => {
            result = devices_match(&mut fake, Some(b"uid-0"), Some(b"uid-1"))
        }
        oracle::MATCH_DEFAULT_LEFT => {
            result = devices_match(&mut fake, Some(b"default"), Some(b"uid-0"));
        }
        oracle::MATCH_DEFAULT_RIGHT => {
            result = devices_match(&mut fake, Some(b"uid-1"), Some(b"default"));
        }
        oracle::MATCH_DEFAULT_BOTH => {
            result = devices_match(&mut fake, Some(b"default"), Some(b"default"));
        }
        oracle::MATCH_DEFAULT_MISMATCH => {
            result = devices_match(&mut fake, Some(b"default"), Some(b"uid-1"));
        }
        oracle::MATCH_DEFAULT_OUTPUT_FAILS => {
            fake.default_output_fails = true;
            result = devices_match(&mut fake, Some(b"default"), Some(b"uid-0"));
        }
        oracle::MATCH_DEFAULT_UID_FAILS => {
            fake.world[0].uid_fails = true;
            result = devices_match(&mut fake, Some(b"default"), Some(b"uid-0"));
        }
        oracle::MATCH_DEFAULT_STREAMS_ZERO => {
            fake.world[0].stream_bytes = 0;
            result = devices_match(&mut fake, Some(b"default"), Some(b"uid-0"));
        }
        oracle::MATCH_SAME_NAME_DIFFERENT_UID => {
            fake.world[1].name = "Speakers";
            result = devices_match(&mut fake, Some(b"uid-0"), Some(b"uid-1"));
        }

        oracle::DESKTOP_ALREADY_SET => {
            let initial = fake.alloc_untraced(b"existing");
            let mut slot = Some(initial);
            get_desktop_default_id(&mut fake, &mut slot);
            id = match slot {
                Some(s) => String::from_utf8_lossy(fake.cstr_bytes(s)).into_owned(),
                None => "(null)".to_owned(),
            };
        }
        oracle::DESKTOP_VIRTUAL_SYSTEM_OUTPUT => {
            fake.system_output_id = 12;
            id = run_desktop(&mut fake);
        }
        oracle::DESKTOP_NONVIRTUAL_FALLS_BACK => {
            fake.listed.push(12);
            fake.system_output_id = 10;
            id = run_desktop(&mut fake);
        }
        oracle::DESKTOP_NO_VIRTUAL_EMPTY => {
            fake.system_output_id = 10;
            id = run_desktop(&mut fake);
        }
        oracle::DESKTOP_SYSTEM_FAILS => {
            fake.system_output_fails = true;
            id = run_desktop(&mut fake);
        }
        oracle::DESKTOP_SYSTEM_STREAMS_ZERO => {
            fake.world[0].stream_bytes = 0;
            fake.system_output_id = 10;
            id = run_desktop(&mut fake);
        }
        oracle::DESKTOP_SYSTEM_UID_FAILS => {
            fake.world[0].uid_fails = true;
            fake.system_output_id = 10;
            id = run_desktop(&mut fake);
        }

        oracle::AVAILABLE => result = coreaudio_enum_devices::available(),

        other => panic!("unknown scenario {other}"),
    }

    Outcome {
        trace: fake.trace.clone(),
        callbacks: fake.callbacks.len(),
        result,
        id,
    }
}

#[test]
fn every_scenario_matches_the_c_oracle() {
    let scenarios = [
        oracle::ENUM_TWO_DEVICES,
        oracle::ENUM_CALLBACK_STOPS,
        oracle::ENUM_STREAMS_ZERO_SKIPPED,
        oracle::ENUM_LIST_SIZE_FAILS,
        oracle::ENUM_LIST_DATA_FAILS,
        oracle::ENUM_UID_FAILS,
        oracle::ENUM_NAME_FAILS,
        oracle::ENUM_NAME_CONVERSION_FAILS,
        oracle::ENUM_UID_CONVERSION_FAILS,
        oracle::ENUM_NO_DEVICES,
        oracle::MATCH_NULL_LEFT,
        oracle::MATCH_NULL_RIGHT,
        oracle::MATCH_EQUAL,
        oracle::MATCH_DIFFERENT,
        oracle::MATCH_DEFAULT_LEFT,
        oracle::MATCH_DEFAULT_RIGHT,
        oracle::MATCH_DEFAULT_BOTH,
        oracle::MATCH_DEFAULT_MISMATCH,
        oracle::MATCH_DEFAULT_OUTPUT_FAILS,
        oracle::MATCH_DEFAULT_UID_FAILS,
        oracle::MATCH_DEFAULT_STREAMS_ZERO,
        oracle::MATCH_SAME_NAME_DIFFERENT_UID,
        oracle::DESKTOP_ALREADY_SET,
        oracle::DESKTOP_VIRTUAL_SYSTEM_OUTPUT,
        oracle::DESKTOP_NONVIRTUAL_FALLS_BACK,
        oracle::DESKTOP_NO_VIRTUAL_EMPTY,
        oracle::DESKTOP_SYSTEM_FAILS,
        oracle::DESKTOP_SYSTEM_STREAMS_ZERO,
        oracle::DESKTOP_SYSTEM_UID_FAILS,
        oracle::AVAILABLE,
    ];

    for scenario in scenarios {
        let expected = oracle_outcome(scenario);
        let actual = rust_outcome(scenario);
        assert_eq!(actual, expected, "scenario {scenario}");
    }
}
