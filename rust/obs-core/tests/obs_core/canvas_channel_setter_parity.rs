//! Tier 3: the original `obs_canvas_set_channel` (#7080; renamed `oracle_*`)
//! against the Rust bridge over the production adapters, on real
//! `struct obs_canvas` / `struct obs_view` / `struct obs_source` layouts. The
//! view lock and channel table, the references and the activation, and signal
//! delivery are recording stand-ins shared by both sides, so the traces hold
//! every call, its arguments and each signal's payload in order. The oracle is
//! built with NDEBUG, as shipped libobs is, so the out-of-range path is the
//! rule refusal both sides must agree on.
use core::ffi::{c_char, c_void};
use std::ffi::CStr;

use obs_core::ffi::canvas_channel_setter::set_channel_bridge;
use proptest::prelude::*;

unsafe extern "C" {
    fn oracle_obs_canvas_set_channel(canvas: *mut c_void, channel: u32, source: *mut c_void);
    fn oracle_ccs_new(
        flags: u32,
        view_type: u32,
        prev_selector: u32,
        mutate: u32,
        refuse: u32,
    ) -> *mut c_void;
    fn oracle_ccs_select(fixture: *mut c_void);
    fn oracle_ccs_canvas(fixture: *mut c_void) -> *mut c_void;
    fn oracle_ccs_source(fixture: *mut c_void, selector: u32) -> *mut c_void;
    fn oracle_ccs_trace(fixture: *mut c_void) -> *const c_char;
    fn oracle_ccs_free(fixture: *mut c_void);
}

const MAIN: u32 = 1;

#[derive(Clone, Copy, Debug)]
struct Case {
    flags: u32,
    view_type: u32,
    prev: u32,
    mutate: u32,
    refuse: u32,
    channel: u32,
    source: u32,
}

fn run(rust: bool, case: Case) -> String {
    // SAFETY: the fixture owns real C layouts, keeps the selected stand-ins
    // thread-local and lives until freed; both calls take the same pointers.
    unsafe {
        let fixture = oracle_ccs_new(
            case.flags,
            case.view_type,
            case.prev,
            case.mutate,
            case.refuse,
        );
        assert!(!fixture.is_null());
        oracle_ccs_select(fixture);
        let canvas = oracle_ccs_canvas(fixture);
        let source = oracle_ccs_source(fixture, case.source);
        if rust {
            set_channel_bridge(canvas, case.channel, source);
        } else {
            oracle_obs_canvas_set_channel(canvas, case.channel, source);
        }
        let trace = CStr::from_ptr(oracle_ccs_trace(fixture))
            .to_string_lossy()
            .into_owned();
        oracle_ccs_free(fixture);
        trace
    }
}

fn compare(case: Case) -> String {
    let c = run(false, case);
    let rust = run(true, case);
    assert_eq!(rust, c, "{case:?}");
    c
}

fn case(channel: u32, source: u32) -> Case {
    Case {
        flags: MAIN,
        view_type: 1,
        prev: 1,
        mutate: 0,
        refuse: 0,
        channel,
        source,
    }
}

#[test]
fn main_canvas_replacement_matches_the_original() {
    let trace = compare(case(2, 2));
    assert_eq!(
        trace,
        "lock ok\n\
         get_ref second refuse=0 -> second\n\
         channel 2 -> first\n\
         signal local channel_change canvas=ok channel=2 prev=first source=second\n\
         signal core channel_change canvas=ok channel=2 prev=first source=second\n\
         set_channel 2 source=second\n\
         unlock ok\n\
         get_type 1\n\
         activate second type=1\n\
         get_type 1\n\
         deactivate first type=1\n\
         release first\n\
         flags=1 channel2=second channel5=first\n"
    );
}

#[test]
fn same_source_and_public_canvas_match_the_original() {
    let same = compare(case(2, 1));
    assert_eq!(
        same,
        "lock ok\n\
         get_ref first refuse=0 -> first\n\
         channel 2 -> first\n\
         release first\n\
         unlock ok\n\
         flags=1 channel2=first channel5=first\n"
    );

    let mut public = case(5, 2);
    public.flags = 0;
    let trace = compare(public);
    assert!(!trace.contains("signal core"));
    assert!(
        trace.contains("signal local channel_change canvas=ok channel=5 prev=first source=second")
    );
    assert!(trace.contains("set_channel 5 source=second"));
}

#[test]
fn out_of_range_and_empty_channels_match_the_original() {
    for channel in [0, 63, 64, 65, u32::MAX] {
        for source in 0..4 {
            compare(case(channel, source));
        }
    }
    assert_eq!(
        compare(case(64, 1)),
        "flags=1 channel2=first channel5=first\n"
    );
}

#[test]
fn callback_mutations_and_refusals_match_the_original() {
    for mutate in 0..4 {
        for refuse in 0..2 {
            for flags in [0, MAIN, MAIN | 2] {
                for source in 0..4 {
                    let mut case = case(2, source);
                    case.mutate = mutate;
                    case.refuse = refuse;
                    case.flags = flags;
                    compare(case);
                }
            }
        }
    }
}

#[test]
fn clearing_a_channel_matches_the_original() {
    let trace = compare(case(5, 0));
    assert!(
        trace.contains("signal local channel_change canvas=ok channel=5 prev=first source=null")
    );
    assert!(trace.contains("set_channel 5 source=null"));
    assert!(!trace.contains("\nactivate "));
    assert!(trace.contains("deactivate first type=1"));
    assert!(trace.contains("flags=1 channel2=first channel5=null"));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(512), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn channel_replacement_matches_c(
        flags in 0u32..8,
        view_type in 0u32..3,
        prev in 0u32..3,
        mutate in 0u32..4,
        refuse in 0u32..2,
        channel in prop_oneof![Just(0u32), Just(2), Just(5), Just(63), Just(64), any::<u32>()],
        source in 0u32..4
    ) {
        compare(Case { flags, view_type, prev, mutate, refuse, channel, source });
    }
}
