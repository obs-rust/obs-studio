//! Tier 3: the original C `obs_source_push_to_enable_signal_changed()`
//! (with the `source_signal_push_to_changed()` builder it wraps, compiled
//! unchanged from `libobs/obs-source-push-to-enable-signal.c.h`) against the
//! Rust shim, on one real source with its own signal handler. A global
//! callback records every emission: the name, the calldata's bytes, size,
//! capacity and fixed flag, the thread, the source and the value, and the
//! per-signal callbacks run before it. Neither run may change the source.
//! No intentional differences or exclusions.
use core::ffi::{CStr, c_char, c_uint, c_void};
use obs_source::ffi::source_push_to_enable_signal::obs_source_push_to_enable_signal_changed as rust_signal;
use proptest::prelude::*;
use std::ffi::CString;

type Signal = unsafe extern "C" fn(*mut c_void, *const c_char, bool);

unsafe extern "C" {
    fn oracle_push_signal_compare(
        rust: Signal,
        signal: *const c_char,
        enabled: bool,
        handler: c_uint,
        extra: *const c_char,
        count: *mut c_uint,
    ) -> bool;
}

/// Runs both and returns the number of emissions of one run.
fn check(signal: Option<&CStr>, enabled: bool, handler: c_uint, extra: Option<&CStr>) -> c_uint {
    let mut count = 0;
    // SAFETY: the oracle owns its fixture; the names are NUL-terminated or
    // NULL and outlive the call.
    let same = unsafe {
        oracle_push_signal_compare(
            rust_signal,
            signal.map_or(core::ptr::null(), CStr::as_ptr),
            enabled,
            handler,
            extra.map_or(core::ptr::null(), CStr::as_ptr),
            &mut count,
        )
    };
    assert!(same, "{signal:?} {enabled} {handler} {extra:?}");
    count
}

#[test]
fn both_signals_both_values() {
    for signal in [c"push_to_mute_changed", c"push_to_talk_changed"] {
        for enabled in [false, true] {
            assert_eq!(check(Some(signal), enabled, 1, None), 1);
        }
    }
}

#[test]
fn unregistered_name_or_no_handler_emits_nothing() {
    for enabled in [false, true] {
        assert_eq!(check(Some(c"not_a_push_signal"), enabled, 1, None), 0);
        assert_eq!(check(Some(c""), enabled, 1, None), 0);
        assert_eq!(check(Some(c"push_to_mute_changed"), enabled, 0, None), 0);
        assert_eq!(check(Some(c"push_to_talk_changed"), enabled, 0, None), 0);
    }
}

#[test]
fn any_declared_name_is_emitted() {
    // The step passes the caller's name through: a signal the handler
    // declares is emitted with the same calldata.
    for enabled in [false, true] {
        assert_eq!(
            check(Some(c"other_signal"), enabled, 2, Some(c"other_signal")),
            1
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn names_and_values(
        name in "[a-z_]{1,40}",
        pick in 0u8..4,
        enabled in any::<bool>(),
        handler in 0u32..3,
    ) {
        let name = match pick {
            0 => "push_to_mute_changed".to_owned(),
            1 => "push_to_talk_changed".to_owned(),
            _ => name,
        };
        let name = CString::new(name).unwrap();
        // A random name is also declared when the handler takes extras.
        let extra = (pick >= 2).then_some(name.as_c_str());
        check(Some(&name), enabled, handler, extra);
    }
}
