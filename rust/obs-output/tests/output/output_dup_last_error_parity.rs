//! Tier 3 (#6725): the verbatim C `dup_last_error()` against the Rust
//! export `obs_output_dup_last_error()`, over the same real-layout output
//! and encoders. The export reads through the production adapters; a
//! recording stand-in for `obs_encoder_dup_last_error()` notes which slots
//! were asked for a copy, in order. The returned text, whether it is NULL,
//! whether it is a fresh copy and the slots asked must all match. Planted
//! mutants of the original run through the same probe and must be caught.
//! No intentional differences; no input exclusions.
use core::ffi::{c_char, c_void};
use obs_output::ffi::output_dup_last_error::obs_output_dup_last_error;
use obs_output::output_slots::{MAX_OUTPUT_AUDIO_ENCODERS, MAX_OUTPUT_VIDEO_ENCODERS};
use proptest::prelude::*;

const V: usize = MAX_OUTPUT_VIDEO_ENCODERS;
const A: usize = MAX_OUTPUT_AUDIO_ENCODERS;
const FIELDS: usize = 1 + V + A;
const ASKS: usize = 32;
const TEXT: usize = 24;

type DupFn = unsafe extern "C" fn(*mut c_void) -> *mut c_char;

/// `struct odle_input` of `oracle/output_dup_last_error.c`: bit i of
/// `present` gives field i (own, video slots, audio slots) an error, empty
/// where bit i of `empty` is set; bit i of `video`/`audio` attaches that
/// slot's encoder.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Input {
    present: u32,
    empty: u32,
    video: u32,
    audio: u32,
}

unsafe extern "C" {
    fn oracle_output_dup_last_error_layout(out: *mut usize);
    fn oracle_output_dup_last_error_probe(actual: DupFn, input: *const Input) -> u32;
    fn oracle_output_dup_last_error_mutants() -> u32;
    fn oracle_output_dup_last_error_mutant_probe(index: u32, input: *const Input) -> u32;
    fn oracle_output_dup_last_error_asked(
        actual: Option<DupFn>,
        input: *const Input,
        asked: *mut [u8; ASKS],
        text: *mut [c_char; TEXT],
        null: *mut bool,
    ) -> u32;
}

fn probe(input: &Input) -> u32 {
    // SAFETY: the oracle builds the output and encoders itself and frees
    // the copies; the export runs on this thread over its stand-in.
    unsafe { oracle_output_dup_last_error_probe(obs_output_dup_last_error, input) }
}

/// One run: the slots asked, the text, or `None` for NULL.
fn run(actual: Option<DupFn>, input: &Input) -> (Vec<u8>, Option<String>) {
    let mut asked = [0u8; ASKS];
    let mut text = [0 as c_char; TEXT];
    let mut null = false;
    // SAFETY: as for `probe`; the out-buffers have the oracle's sizes.
    let asks = unsafe {
        oracle_output_dup_last_error_asked(
            actual,
            input,
            &raw mut asked,
            &raw mut text,
            &raw mut null,
        )
    };
    let asks = usize::try_from(asks).unwrap().min(ASKS);
    // SAFETY: the oracle copies a NUL-terminated, truncated text.
    let s = unsafe { core::ffi::CStr::from_ptr(text.as_ptr()) };
    (
        asked[..asks].to_vec(),
        (!null).then(|| s.to_string_lossy().into_owned()),
    )
}

#[test]
fn layout_matches_c() {
    let mut out = [0usize; 4];
    // SAFETY: four slots.
    unsafe { oracle_output_dup_last_error_layout(out.as_mut_ptr()) };
    assert_eq!(out, [V, A, FIELDS, size_of::<Input>()]);
}

#[test]
fn named_cases_match_c() {
    let all_fields = (1u32 << FIELDS) - 1;
    let all_video = (1u32 << V) - 1;
    let all_audio = (1u32 << A) - 1;
    let cases = [
        // Nothing set; encoders attached without errors.
        Input::default(),
        Input {
            video: all_video,
            audio: all_audio,
            ..Input::default()
        },
        // The own error wins, even empty.
        Input {
            present: all_fields,
            video: all_video,
            audio: all_audio,
            ..Input::default()
        },
        Input {
            present: 1,
            empty: 1,
            ..Input::default()
        },
        // Errors on detached encoders are never reached.
        Input {
            present: all_fields & !1,
            ..Input::default()
        },
        // The last audio slot is the only error.
        Input {
            present: 1 << (FIELDS - 1),
            video: all_video,
            audio: all_audio,
            ..Input::default()
        },
        // An empty encoder error is an error.
        Input {
            present: 1 << 3,
            empty: 1 << 3,
            video: all_video,
            ..Input::default()
        },
    ];
    for input in cases {
        assert_eq!(probe(&input), 0, "{input:?}");
        assert_eq!(
            run(Some(obs_output_dup_last_error), &input),
            run(None, &input)
        );
    }
    // The text names the field it came from: video slot 2 here.
    let input = Input {
        present: (1 << 3) | (1 << (1 + V)),
        video: all_video,
        audio: all_audio,
        ..Input::default()
    };
    let (asked, text) = run(Some(obs_output_dup_last_error), &input);
    assert_eq!(asked, [1, 2, 3]);
    assert_eq!(text.as_deref(), Some("error 03"));
}

#[test]
fn every_single_error_matches_c() {
    let all_video = (1u32 << V) - 1;
    let all_audio = (1u32 << A) - 1;
    for field in 0..FIELDS {
        for (video, audio) in [(all_video, all_audio), (0, 0), (0x155, 0x15)] {
            for empty in [0, 1 << field] {
                let input = Input {
                    present: 1 << field,
                    empty,
                    video,
                    audio,
                };
                assert_eq!(probe(&input), 0, "{input:?}");
            }
        }
    }
}

#[test]
fn every_mutant_is_caught() {
    // SAFETY: a count.
    let mutants = unsafe { oracle_output_dup_last_error_mutants() };
    assert!(mutants >= 6);
    let all_video = (1u32 << V) - 1;
    let all_audio = (1u32 << A) - 1;
    let witnesses = [
        // own, video 0 and audio 0 all have errors.
        Input {
            present: 1 | (1 << 1) | (1 << (1 + V)),
            video: all_video,
            audio: all_audio,
            ..Input::default()
        },
        // Two video errors and one audio error.
        Input {
            present: (1 << 1) | (1 << 2) | (1 << (1 + V)),
            video: all_video,
            audio: all_audio,
            ..Input::default()
        },
        // Only audio errors.
        Input {
            present: (1 << (1 + V)) | (1 << (2 + V)),
            video: all_video,
            audio: all_audio,
            ..Input::default()
        },
    ];
    for index in 0..mutants {
        let caught = witnesses.iter().any(|input| {
            // SAFETY: as for `probe`.
            let result = unsafe { oracle_output_dup_last_error_mutant_probe(index, input) };
            result & 1 != 0
        });
        assert!(caught, "mutant {index} survived");
    }
}

proptest! {
    #[test]
    fn any_layout_matches_c(
        present in 0u32..(1 << FIELDS),
        empty in 0u32..(1 << FIELDS),
        video in 0u32..(1 << V),
        audio in 0u32..(1 << A),
    ) {
        let input = Input { present, empty, video, audio };
        prop_assert_eq!(probe(&input), 0, "{:?}", input);
    }
}
