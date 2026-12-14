//! Tier 3 (#6812): the verbatim C `start_raw_audio()` and `stop_raw_audio()`
//! against the Rust exports `obs_output_start_raw_audio()` and
//! `obs_output_stop_raw_audio()`, over the same real-layout output and a
//! real-layout core whose monitoring mix is set or NULL. The exports run the
//! production adapter; recording stand-ins for `audio_output_connect()`,
//! `audio_output_disconnect()` and the monitoring mix's connect and
//! disconnect log each call, its mix, and whether it got the output's own
//! audio, conversion and callback, or the core's monitoring mix. The logs
//! must match. Planted mutants of the originals run through the same
//! fixture and must be caught. No intentional differences.
use core::ffi::c_void;
use obs_output::ffi::output_start_stop_raw_audio::{
    obs_output_start_raw_audio, obs_output_stop_raw_audio,
};
use proptest::prelude::*;

type LinkFn = unsafe extern "C" fn(*mut c_void);

const LOG_MAX: usize = 16;
const CONNECT: u32 = 1;
const DISCONNECT: u32 = 2;
const MONITORING_CONNECT: u32 = 3;
const MONITORING_DISCONNECT: u32 = 4;

/// `struct ssr_input` of `oracle/output_start_stop_raw_audio.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Input {
    mixer_mask: u64,
    raw_audio2: u8,
    raw_audio: u8,
    raw_audio_monitoring: u8,
    monitoring_mix: u8,
    conversion_set: u8,
    stop: u8,
    pad: [u8; 2],
}

/// `struct ssr_entry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Entry {
    op: u32,
    ok: u32,
    arg: u64,
}

/// `struct ssr_run`, compared field by field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Run {
    log_count: u32,
    pad: u32,
    log: [Entry; LOG_MAX],
}

impl Run {
    fn entries(&self) -> &[Entry] {
        let n = usize::try_from(self.log_count).unwrap().min(LOG_MAX);
        &self.log[..n]
    }
}

unsafe extern "C" {
    fn oracle_output_start_stop_raw_audio_layout(out: *mut usize);
    fn oracle_output_start_stop_raw_audio_run(
        start: Option<LinkFn>,
        stop: Option<LinkFn>,
        input: *const Input,
        run: *mut Run,
    );
    fn oracle_output_start_stop_raw_audio_mutants() -> u32;
    fn oracle_output_start_stop_raw_audio_mutant_run(
        index: u32,
        input: *const Input,
        run: *mut Run,
    );
}

fn run(start: Option<LinkFn>, stop: Option<LinkFn>, input: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: the oracle builds the output and core itself; the function
    // runs on this thread over its stand-ins.
    unsafe { oracle_output_start_stop_raw_audio_run(start, stop, input, &raw mut out) };
    out
}

fn original(input: &Input) -> Run {
    run(None, None, input)
}

fn rust(input: &Input) -> Run {
    run(
        Some(obs_output_start_raw_audio),
        Some(obs_output_stop_raw_audio),
        input,
    )
}

fn mutant(index: u32, input: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: as for `run`; the index is below the oracle's count.
    unsafe { oracle_output_start_stop_raw_audio_mutant_run(index, input, &raw mut out) };
    out
}

#[allow(clippy::fn_params_excessive_bools)]
fn input(
    stop: bool,
    raw_audio2: bool,
    raw_audio: bool,
    mixer_mask: u64,
    raw_audio_monitoring: bool,
    monitoring_mix: bool,
    conversion_set: bool,
) -> Input {
    Input {
        mixer_mask,
        raw_audio2: u8::from(raw_audio2),
        raw_audio: u8::from(raw_audio),
        raw_audio_monitoring: u8::from(raw_audio_monitoring),
        monitoring_mix: u8::from(monitoring_mix),
        conversion_set: u8::from(conversion_set),
        stop: u8::from(stop),
        pad: [0; 2],
    }
}

const MASKS: [u64; 9] = [
    0,
    0b1,
    0b10,
    0b10_0101,
    0b11_1111,
    0b10_0000,
    1 << 6,
    0b1100_0000,
    u64::MAX,
];

/// Every plugin, mask, monitoring mix and conversion combination.
fn grid() -> Vec<Input> {
    let mut out = Vec::new();
    for stop in [false, true] {
        for raw_audio2 in [false, true] {
            for raw_audio in [false, true] {
                for mask in MASKS {
                    for raw_audio_monitoring in [false, true] {
                        for monitoring_mix in [false, true] {
                            for conversion_set in [false, true] {
                                out.push(input(
                                    stop,
                                    raw_audio2,
                                    raw_audio,
                                    mask,
                                    raw_audio_monitoring,
                                    monitoring_mix,
                                    conversion_set,
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

#[test]
fn layout_matches_c() {
    let mut out = [0usize; 2];
    // SAFETY: two slots.
    unsafe { oracle_output_start_stop_raw_audio_layout(out.as_mut_ptr()) };
    assert_eq!(out[0], size_of::<Input>());
    assert_eq!(out[1], size_of::<Run>());
}

#[test]
fn rust_matches_the_original_over_the_grid() {
    for case in grid() {
        let c = original(&case);
        assert!(c.entries().iter().all(|e| e.ok == 1), "{case:?}");
        assert_eq!(rust(&case), c, "{case:?}");
    }
}

#[test]
fn the_original_steps_are_what_tier_1_expects() {
    // raw_audio2 over mixes 0, 2 and 5, then the monitoring mix.
    let c = original(&input(false, true, true, 0b10_0101, true, true, true));
    let got: Vec<(u32, u64)> = c.entries().iter().map(|e| (e.op, e.arg)).collect();
    assert_eq!(
        got,
        [
            (CONNECT, 0),
            (CONNECT, 2),
            (CONNECT, 5),
            (MONITORING_CONNECT, 0)
        ]
    );
    // raw_audio alone: the first mixer only.
    let c = original(&input(true, false, true, 0b11_0100, false, true, false));
    let got: Vec<(u32, u64)> = c.entries().iter().map(|e| (e.op, e.arg)).collect();
    assert_eq!(got, [(DISCONNECT, 2)]);
    // The monitoring mix needs both the callback and the core's mix.
    assert_eq!(
        original(&input(true, false, false, 0, true, false, false)).log_count,
        0
    );
    let c = original(&input(true, false, false, 0, true, true, false));
    assert_eq!(c.entries()[0].op, MONITORING_DISCONNECT);
}

#[test]
fn every_planted_mutant_is_caught() {
    // SAFETY: no arguments.
    let count = unsafe { oracle_output_start_stop_raw_audio_mutants() };
    assert_eq!(count, 10);
    let cases = grid();
    for index in 0..count {
        assert!(
            cases
                .iter()
                .any(|case| mutant(index, case) != original(case)),
            "mutant {index} not caught"
        );
    }
}

proptest! {
    #[test]
    #[allow(clippy::fn_params_excessive_bools)]
    fn rust_matches_the_original_on_any_input(
        stop in any::<bool>(),
        raw_audio2 in any::<bool>(),
        raw_audio in any::<bool>(),
        mask in prop_oneof![0u64..256, any::<u64>()],
        raw_audio_monitoring in any::<bool>(),
        monitoring_mix in any::<bool>(),
        conversion_set in any::<bool>(),
    ) {
        let case = input(stop, raw_audio2, raw_audio, mask, raw_audio_monitoring, monitoring_mix, conversion_set);
        prop_assert_eq!(rust(&case), original(&case));
    }
}
