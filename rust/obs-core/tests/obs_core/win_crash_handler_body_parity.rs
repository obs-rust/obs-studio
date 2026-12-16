#![cfg(windows)]
//! Tier 3: the C crash handler body (`oracle/win_crash_handler_body_windows.c`)
//! against the Rust core over the fake host (`fake::FakeHost`), for every
//! scenario: report bytes, call trace, return value, `bcrash()` and the two
//! gates.

use std::ffi::c_char;

use obs_c_oracle::win_crash_handler_body as oracle;

use super::win_crash_handler_body::fake::{ALL_SCENARIOS, FakeHost};

fn bytes_at(ptr: *const c_char, len: usize) -> Vec<u8> {
    if len == 0 {
        return Vec::new();
    }
    assert!(!ptr.is_null());
    // SAFETY: the driver returns its static NUL-terminated buffers with
    // their lengths; they stay valid until the next run, and each is read
    // before the next `run` call.
    unsafe { core::slice::from_raw_parts(ptr.cast::<u8>(), len).to_vec() }
}

#[test]
fn parity_all_scenarios() {
    for scenario in ALL_SCENARIOS {
        // SAFETY: the C driver resets its state and runs one scenario.
        unsafe {
            oracle::oracle_win_crash_handler_body_run(scenario.code());
        }
        // SAFETY: the getters return the static buffers and flags of the
        // scenario just run.
        let (c_report, c_trace, c_return, c_bcrash, c_inside, c_install) = unsafe {
            (
                bytes_at(
                    oracle::oracle_win_crash_handler_body_report(),
                    oracle::oracle_win_crash_handler_body_report_len(),
                ),
                bytes_at(
                    oracle::oracle_win_crash_handler_body_trace(),
                    oracle::oracle_win_crash_handler_body_trace_len(),
                ),
                oracle::oracle_win_crash_handler_body_return_value(),
                oracle::oracle_win_crash_handler_body_bcrash_called(),
                oracle::oracle_win_crash_handler_body_inside(),
                oracle::oracle_win_crash_handler_body_install_count(),
            )
        };

        let run = FakeHost::execute(scenario);
        assert_eq!(run.report, c_report, "report differs for {scenario:?}");
        assert_eq!(
            run.trace.as_bytes(),
            c_trace.as_slice(),
            "trace differs for {scenario:?}"
        );
        assert_eq!(
            i32::try_from(run.install_count).unwrap_or(-1),
            c_install,
            "install count differs for {scenario:?}"
        );
        assert_eq!(
            run.return_value, c_return,
            "return value differs for {scenario:?}"
        );
        assert_eq!(
            i32::from(run.bcrash_called),
            c_bcrash,
            "bcrash called differs for {scenario:?}"
        );
        assert_eq!(
            i32::from(run.inside),
            c_inside,
            "inside differs for {scenario:?}"
        );
    }
}
