//! Tier 3 (#6612): the verbatim C `obs_video_encoder_create()`,
//! `obs_audio_encoder_create()` and `create_encoder()` against the Rust
//! exports, through the production adapter, over the same stand-ins. Every
//! call that leaves the unit is recorded in order with what it was given:
//! the type lookup, the allocation, the id copy, the shared init (with every
//! argument and the encoder's info, original info, owned flag and mixer at
//! that moment), the failure path's destroy, the module lookup, the serial,
//! the control block, the list insertion and every log line (level and
//! text); then the returned pointer and the encoder's fields. No intentional
//! differences.
use core::ffi::{c_char, c_void};
use obs_c_oracle::parity::cases;
use obs_output::ffi::encoder_create::{obs_audio_encoder_create, obs_video_encoder_create};
use proptest::prelude::*;

type VideoFn =
    unsafe extern "C" fn(*const c_char, *const c_char, *mut c_void, *mut c_void) -> *mut c_void;
type AudioFn = unsafe extern "C" fn(
    *const c_char,
    *const c_char,
    *mut c_void,
    usize,
    *mut c_void,
) -> *mut c_void;

/// `struct ec_script` of `oracle/encoder_create.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    registered: u8,
    /// The registered type: 0 audio, 1 video.
    info_type: u8,
    /// Bit 0: deprecated; bit 1: other caps.
    caps: u8,
    init_fails: u8,
    /// 0: the video constructor; 1: the audio one.
    audio: u8,
    settings: u8,
    hotkey: u8,
    /// Bit 0: a NULL id; bit 1: a NULL name.
    nulls: u8,
    mixer_idx: u64,
}

unsafe extern "C" {
    fn oracle_encoder_create_probe(video: VideoFn, audio: AudioFn, script: *const Script) -> u32;
    fn oracle_encoder_create_mutants() -> u32;
    fn oracle_encoder_create_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_encoder_create_script_size() -> usize;
}

// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle passes its own id, name and stand-in settings, and
    // its stand-ins allocate, record and free.
    unsafe {
        oracle_encoder_create_probe(obs_video_encoder_create, obs_audio_encoder_create, script)
    }
}

/// Mixer indexes: the first, a middle one, the last and first past
/// `MAX_AUDIO_MIXES`, and the top of the range.
const MIXERS: [u64; 5] = [0, 3, 5, 6, u64::MAX];

/// Every combination of the switches, the NULL arguments and each mixer
/// index.
fn grid() -> impl Iterator<Item = Script> {
    (0..=255u8).flat_map(|bits| {
        (0..4u8).flat_map(move |nulls| {
            MIXERS
                .into_iter()
                .map(move |mixer_idx| script(bits, nulls, mixer_idx))
        })
    })
}

fn script(bits: u8, nulls: u8, mixer_idx: u64) -> Script {
    Script {
        registered: bits & 1,
        info_type: (bits >> 1) & 1,
        caps: (bits >> 2) & 3,
        init_fails: (bits >> 4) & 1,
        audio: (bits >> 5) & 1,
        settings: (bits >> 6) & 1,
        hotkey: (bits >> 7) & 1,
        nulls,
        mixer_idx,
    }
}

#[test]
fn script_layout_matches_c() {
    // SAFETY: reads a constant.
    let size = unsafe { oracle_encoder_create_script_size() };
    assert_eq!(size, size_of::<Script>());
}

#[test]
fn every_call_matches_c() {
    if !super::isolated(concat!(module_path!(), "::every_call_matches_c")) {
        return;
    }
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
    }
}

/// Each planted mutant of the original differs from it on some call of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    if !super::isolated(concat!(module_path!(), "::planted_mutants_are_caught")) {
        return;
    }
    // SAFETY: reads a constant.
    let count = unsafe { oracle_encoder_create_mutants() };
    assert_eq!(count, 17);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_encoder_create_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}

#[test]
fn random_calls_match_c() {
    if !super::isolated(concat!(module_path!(), "::random_calls_match_c")) {
        return;
    }
    proptest!(ProptestConfig {
        cases: cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    }, |(
        bits in 0u8..=255,
        nulls in 0u8..4,
        mixer_idx in any::<u64>(),
    )| {
        let script = script(bits, nulls, mixer_idx);
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
