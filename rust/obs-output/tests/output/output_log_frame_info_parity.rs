//! Tier 3 (#6716): the verbatim C `log_frame_info()`, on the C stop
//! statistics, against the Rust export `obs_output_log_frame_info()`,
//! through the production adapter, over the same real-layout output. The
//! oracle records the counter read, the dropped-frames call and every
//! logged line (level and full text, compared byte for byte). The output's
//! starting counts and `total_frames` hold decoys until the counters are
//! read, so a read out of the C's order shows.
use core::ffi::{c_char, c_int, c_void};
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_log_frame_info::obs_output_log_frame_info;
use proptest::prelude::*;

type BodyFn = unsafe extern "C" fn(*mut c_void);

/// `struct lf_script` of `oracle/output_log_frame_info.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    drawn_now: u32,
    lagged_now: u32,
    starting_drawn: u32,
    starting_lagged: u32,
    dropped: i32,
    total: i32,
}

const TEXT: usize = 256;
const OP_COUNTS: u32 = 1;
const OP_DROPPED: u32 = 2;
const OP_LINE: u32 = 3;
/// `LOG_INFO` of `util/base.h`.
const LOG_INFO: c_int = 300;

unsafe extern "C" {
    fn oracle_output_log_frame_info_script_size() -> usize;
    fn oracle_output_log_frame_info_probe(actual: BodyFn, script: *const Script) -> u32;
    fn oracle_output_log_frame_info_mutants() -> u32;
    fn oracle_output_log_frame_info_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_output_log_frame_info_log(
        actual: Option<BodyFn>,
        script: *const Script,
        index: u32,
        op: *mut u32,
        level: *mut c_int,
        text: *mut [c_char; TEXT],
    ) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle builds the output itself; the export runs through
    // the adapter on this thread, on recording stand-ins.
    unsafe { oracle_output_log_frame_info_probe(obs_output_log_frame_info, script) }
}

/// One run's log: (op, level, text).
fn log(actual: Option<BodyFn>, script: &Script) -> Vec<(u32, c_int, String)> {
    let mut out = Vec::new();
    let mut index = 0;
    loop {
        let mut op = 0;
        let mut level = 0;
        let mut text = [0 as c_char; TEXT];
        // SAFETY: as for `probe`; `text` holds TEXT bytes.
        let count = unsafe {
            oracle_output_log_frame_info_log(
                actual,
                script,
                index,
                &raw mut op,
                &raw mut level,
                &raw mut text,
            )
        };
        if index >= count {
            break;
        }
        // SAFETY: the oracle's vsnprintf terminates the text.
        let s = unsafe { core::ffi::CStr::from_ptr(text.as_ptr()) };
        out.push((op, level, s.to_string_lossy().into_owned()));
        index += 1;
    }
    out
}

fn script(drawn: (u32, u32), lagged: (u32, u32), dropped: i32, total: i32) -> Script {
    Script {
        starting_drawn: drawn.0,
        drawn_now: drawn.1,
        starting_lagged: lagged.0,
        lagged_now: lagged.1,
        dropped,
        total,
    }
}

const U32S: [u32; 7] = [0, 1, 2, 7, 1000, u32::MAX - 1, u32::MAX];
const I32S: [i32; 9] = [i32::MIN, -7, -1, 0, 1, 3, 1000, i32::MAX - 1, i32::MAX];

/// Every pair of the edge values for each counter pair, the plugin's
/// dropped count and `total_frames` (the C's `total - dropped` is
/// undefined where it overflows, so those pairs are left out).
fn grid() -> impl Iterator<Item = Script> {
    let pairs = || U32S.iter().flat_map(|&a| U32S.iter().map(move |&b| (a, b)));
    pairs().flat_map(move |drawn| {
        pairs().flat_map(move |lagged| {
            I32S.iter().flat_map(move |&dropped| {
                I32S.iter()
                    .filter(move |&&total| total.checked_sub(dropped).is_some())
                    .map(move |&total| script(drawn, lagged, dropped, total))
            })
        })
    })
}

#[test]
fn script_layout_matches_c() {
    // SAFETY: a size query.
    let size = unsafe { oracle_output_log_frame_info_script_size() };
    assert_eq!(size, size_of::<Script>());
}

#[test]
fn export_matches_the_original_on_every_grid_case() {
    let mut n = 0u32;
    for s in grid() {
        assert_eq!(probe(&s), 0, "{s:?}");
        n += 1;
    }
    assert!(n > 100_000, "{n} grid cases");
}

#[test]
fn every_line_is_what_users_paste() {
    let s = script((100, 1100), (10, 20), 25, 500);
    let original = log(None, &s);
    let line = |t: &str| (OP_LINE, LOG_INFO, t.to_owned());
    let expected = vec![
        (OP_COUNTS, 0, "1".to_owned()),
        (OP_DROPPED, 0, "1".to_owned()),
        line("Output 'rec %s 'x'': stopping"),
        line("Output 'rec %s 'x'': Total frames output: 475 (500 attempted)"),
        line("Output 'rec %s 'x'': Total drawn frames: 990 (1000 attempted)"),
        line("Output 'rec %s 'x'': Number of lagged frames due to rendering lag/stalls: 10 (1.0%)"),
        line(
            "Output 'rec %s 'x'': Number of dropped frames due to insufficient \
             bandwidth/connection stalls: 25 (5.0%)",
        ),
    ];
    assert_eq!(original, expected);
    assert_eq!(log(Some(obs_output_log_frame_info), &s), original);
}

#[test]
fn every_planted_mutant_is_caught() {
    let witnesses = [
        script((0, 1000), (0, 10), 5, 900),
        script((0, 1000), (0, 0), -5, 900),
    ];
    // SAFETY: a count query.
    let mutants = unsafe { oracle_output_log_frame_info_mutants() };
    assert!(mutants >= 7);
    for index in 0..mutants {
        let caught = witnesses.iter().any(|w| {
            // SAFETY: as for `probe`.
            let result = unsafe { oracle_output_log_frame_info_mutant_probe(index, w) };
            result & 1 != 0
        });
        assert!(caught, "mutant {index} not caught");
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: cases(1024), failure_persistence: None, ..ProptestConfig::default()
    })]

    #[test]
    fn export_matches_the_original(
        drawn in any::<(u32, u32)>(),
        lagged in any::<(u32, u32)>(),
        dropped in any::<i32>(),
        total in any::<i32>(),
    ) {
        prop_assume!(total.checked_sub(dropped).is_some());
        prop_assert_eq!(probe(&script(drawn, lagged, dropped, total)), 0);
    }
}
