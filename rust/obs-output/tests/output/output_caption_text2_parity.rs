//! Tier 3 (#6910): the verbatim C `obs_output_output_caption_text2()`
//! against the Rust body, over the same real-layout output, real caption
//! tracks (some with captions already queued), real mutexes and nodes, and
//! the real page cutter. The Rust body runs the production adapter;
//! recording stand-ins for the NULL check, `active()`, `blog()`, the track
//! mutexes and `bzalloc()` log each step and whether it got the call's own
//! records. The logs and the dumped queues must match. Planted mutants of
//! the original run through the same fixture and must be caught.
//!
//! The one intentional difference (a NULL text on an active output, where
//! the C reads through NULL) is left out: the original would crash.
use core::ffi::{c_char, c_void};
use obs_output::ffi::output_caption_text2::caption_text2_bridge;
use proptest::prelude::*;
use std::ffi::CString;

type Text2Fn = unsafe extern "C" fn(*mut c_void, *const c_char, f64);

/// Entries past the first `LOG_MAX` are counted, not kept.
const LOG_MAX: usize = 256;
const TRACKS: usize = 10;
const DUMP_CAP: usize = 1 << 17;

/// `struct ct2_input` of `oracle/output_caption_text2.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Input {
    duration: f64,
    mask: u16,
    output: u8,
    active: u8,
    text_null: u8,
    seeded: u8,
    pad: [u8; 2],
}

/// `struct ct2_entry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Entry {
    op: u32,
    ok: u32,
    arg: u64,
}

/// `struct ct2_run`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    log_count: u32,
    pad: u32,
    log: [Entry; LOG_MAX],
}

impl Default for Run {
    fn default() -> Self {
        Self {
            log_count: 0,
            pad: 0,
            log: [Entry::default(); LOG_MAX],
        }
    }
}

unsafe extern "C" {
    fn oracle_output_caption_text2_layout(out: *mut usize);
    fn oracle_output_caption_text2_run(
        fun: Option<Text2Fn>,
        input: *const Input,
        text: *const c_char,
        run: *mut Run,
        dump: *mut u8,
        cap: usize,
        dump_len: *mut usize,
    );
    fn oracle_output_caption_text2_mutants() -> u32;
    fn oracle_output_caption_text2_mutant_run(
        index: u32,
        input: *const Input,
        text: *const c_char,
        run: *mut Run,
        dump: *mut u8,
        cap: usize,
        dump_len: *mut usize,
    );
}

/// The log and the queue dump of one call.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    run: Run,
    dump: Vec<u8>,
}

fn finish(run: Run, mut dump: Vec<u8>, len: usize) -> Outcome {
    assert!(len <= DUMP_CAP, "dump of {len} bytes overflows");
    dump.truncate(len);
    Outcome { run, dump }
}

fn run(fun: Option<Text2Fn>, input: &Input, text: &CString) -> Outcome {
    let mut out = Run::default();
    let mut dump = vec![0u8; DUMP_CAP];
    let mut len = 0usize;
    // SAFETY: the oracle builds the output and tracks itself and frees them;
    // the text is NUL-terminated and outlives the call.
    unsafe {
        oracle_output_caption_text2_run(
            fun,
            input,
            text.as_ptr(),
            &raw mut out,
            dump.as_mut_ptr(),
            DUMP_CAP,
            &raw mut len,
        );
    }
    finish(out, dump, len)
}

fn original(input: &Input, text: &CString) -> Outcome {
    run(None, input, text)
}

fn rust(input: &Input, text: &CString) -> Outcome {
    run(Some(caption_text2_bridge), input, text)
}

fn mutant(index: u32, input: &Input, text: &CString) -> Outcome {
    let mut out = Run::default();
    let mut dump = vec![0u8; DUMP_CAP];
    let mut len = 0usize;
    // SAFETY: as for `run`; the index is below the oracle's count.
    unsafe {
        oracle_output_caption_text2_mutant_run(
            index,
            input,
            text.as_ptr(),
            &raw mut out,
            dump.as_mut_ptr(),
            DUMP_CAP,
            &raw mut len,
        );
    }
    finish(out, dump, len)
}

/// Texts that reach every branch: empty, whitespace only, one page, several
/// pages, a page followed by whitespace only, UTF-8 and invalid bytes.
fn texts() -> Vec<CString> {
    let mut full_then_space = "x".repeat(32 * 15);
    full_then_space.push_str("\n\n\n   ");
    let raw: Vec<Vec<u8>> = vec![
        b"".to_vec(),
        b"   \t\n  ".to_vec(),
        b"hello caption".to_vec(),
        b"hello\tworld\nsecond line".to_vec(),
        "word ".repeat(900).into_bytes(),
        full_then_space.into_bytes(),
        "caf\u{e9} \u{20ac}5 \u{1f600}".as_bytes().to_vec(),
        vec![b'a', 0xff, 0xc3, b' ', 0xe2, 0x82, b'b'],
    ];
    raw.into_iter()
        .map(|t| CString::new(t).expect("no NUL in the texts"))
        .collect()
}

/// Every call shape the C can take without crashing.
fn grid() -> Vec<(Input, usize)> {
    let mut out = Vec::new();
    let durations = [
        2.0,
        -0.0,
        f64::NAN,
        f64::from_bits(0x7ff8_0000_dead_beef),
        3.5,
    ];
    let masks = [0u16, 1, 1 << 9, 0b10_0001_0010, 0x3ff];
    for text in 0..texts().len() {
        for (d, &duration) in durations.iter().enumerate() {
            for &mask in &masks {
                for seeded in 0..3u8 {
                    for (output, active, text_null) in
                        [(0u8, 1u8, 0u8), (0, 1, 1), (1, 0, 0), (1, 0, 1), (1, 1, 0)]
                    {
                        // Trim the grid: every text and duration on the
                        // full output, the rest only on the first text.
                        if output == 1 && active == 1 {
                            if d > 1 && mask != 0x3ff {
                                continue;
                            }
                        } else if text > 0 || d > 0 {
                            continue;
                        }
                        out.push((
                            Input {
                                duration,
                                mask,
                                output,
                                active,
                                text_null,
                                seeded,
                                pad: [0; 2],
                            },
                            text,
                        ));
                    }
                }
            }
        }
    }
    out
}

#[test]
fn layout_matches_the_oracle() {
    let mut sizes = [0usize; 2];
    // SAFETY: the oracle writes two sizes.
    unsafe { oracle_output_caption_text2_layout(sizes.as_mut_ptr()) };
    assert_eq!(
        sizes,
        [core::mem::size_of::<Input>(), core::mem::size_of::<Run>()]
    );
    assert_eq!(
        TRACKS,
        obs_output::output_caption_text2::MAX_OUTPUT_VIDEO_ENCODERS
    );
}

#[test]
fn rust_matches_the_original_over_the_grid() {
    let texts = texts();
    let cases = grid();
    assert!(cases.len() > 100);
    for (input, text) in &cases {
        let want = original(input, &texts[*text]);
        assert!(
            want.run
                .log
                .iter()
                .take(want.run.log_count.min(256) as usize)
                .all(|e| e.ok == 1),
            "the original got its own records: {input:?} text {text}"
        );
        assert_eq!(rust(input, &texts[*text]), want, "{input:?} text {text}");
    }
}

#[test]
fn every_mutant_is_caught() {
    let texts = texts();
    let cases = grid();
    // SAFETY: a count, no arguments.
    let count = unsafe { oracle_output_caption_text2_mutants() };
    assert_eq!(count, 9);
    for index in 0..count {
        let caught = cases.iter().any(|(input, text)| {
            mutant(index, input, &texts[*text]) != original(input, &texts[*text])
        });
        assert!(caught, "mutant {index} not caught");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn rust_matches_the_original_on_random_text(
        text in prop::collection::vec(
            prop_oneof![
                8 => prop::sample::select(b"abcdefghij".to_vec()),
                3 => Just(b' '),
                1 => Just(b'\n'),
                1 => Just(b'\t'),
                1 => prop::sample::select(vec![0xc3u8, 0xa9, 0xe2, 0x82, 0xac, 0xff]),
            ],
            0..2500,
        ),
        mask in 0u16..(1 << TRACKS),
        seeded in 0u8..3,
        duration in any::<f64>(),
    ) {
        let text = CString::new(text).expect("no NUL");
        let input = Input { duration, mask, output: 1, active: 1, text_null: 0, seeded, pad: [0; 2] };
        prop_assert_eq!(rust(&input, &text), original(&input, &text));
    }
}
