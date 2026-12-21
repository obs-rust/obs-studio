//! Tier 3: the original extracted `obs_video_start_ready_encoder_groups()`
//! versus the shim on one recording fixture
//! (oracle/video_start_ready_encoder_groups.c), through the real-named list,
//! group and mutex adapters, the real encoder reference exports, the real
//! `obs_video_pacing_group_starts()` and the oracle's alignment recorder
//! (#7407). Compared: the trace of every lock, unlock and alignment, each
//! with the summed strong and weak count changes at that point (so the
//! order of every upgrade, reference and release relative to the locks is
//! visible) and with marks for an alignment under a group mutex or with a
//! timestamp other than the group's start; each encoder's final strong and
//! weak counts; each group's start timestamp; the emptied list with its
//! storage kept; and the untouched bytes of the core, encoders, controls
//! and groups. Lists: empty, NULL, dead, group-less, grouped (starting, not
//! fully started, already started), duplicates and mixes.
//!
//! Excluded: a NULL core, a dead group member (a group holds a strong
//! reference to every member), and a NULL member (both outside the C's
//! domain). No intentional differences. Mutants show the probe catches each
//! broken step.
use core::ffi::{CStr, c_void};
use obs_c_oracle::video_start_ready_encoder_groups::{
    DrainFn, ENCODERS, GROUPS, LIST, NONE, SrCase, SrResult,
    oracle_video_start_ready_encoder_groups_adapters,
    oracle_video_start_ready_encoder_groups_original,
    oracle_video_start_ready_encoder_groups_probe,
};
use obs_core::ffi::start_ready_encoder_groups::obs_video_start_ready_encoder_groups;
use obs_core::video_pacing::group_starts;
use proptest::prelude::*;

unsafe extern "C" {
    fn obs_video_start_ready_encoder_groups_lock(video: *mut c_void);
    fn obs_video_start_ready_encoder_groups_unlock(video: *mut c_void);
    fn obs_video_start_ready_encoder_groups_count(video: *const c_void) -> usize;
    fn obs_video_start_ready_encoder_groups_at(video: *const c_void, index: usize) -> *mut c_void;
    fn obs_video_start_ready_encoder_groups_clear(video: *mut c_void);
    fn obs_video_start_ready_encoder_groups_group(encoder: *const c_void) -> *mut c_void;
    fn obs_video_start_ready_encoder_groups_group_lock(group: *mut c_void);
    fn obs_video_start_ready_encoder_groups_group_unlock(group: *mut c_void);
    fn obs_video_start_ready_encoder_groups_group_started(group: *const c_void) -> u32;
    fn obs_video_start_ready_encoder_groups_group_count(group: *const c_void) -> usize;
    fn obs_video_start_ready_encoder_groups_group_member(
        group: *const c_void,
        index: usize,
    ) -> *mut c_void;
    fn obs_video_start_ready_encoder_groups_group_start(group: *const c_void) -> u64;
    fn obs_video_start_ready_encoder_groups_set_group_start(group: *mut c_void, start: u64);
    fn obs_weak_encoder_get_encoder(weak: *mut c_void) -> *mut c_void;
    fn obs_weak_encoder_release(weak: *mut c_void);
    fn obs_encoder_get_ref(encoder: *mut c_void) -> *mut c_void;
    fn obs_encoder_release(encoder: *mut c_void);
    fn obs_encoder_align_frame_rate_divisor(encoder: *mut c_void, timestamp: u64);
}

/// A case: the ready list, each encoder's group, the dead mask, each
/// group's started count and start.
fn case(
    list: &[u8],
    group_of: [u8; ENCODERS],
    dead: u8,
    started: [u32; GROUPS],
    start: [u64; GROUPS],
) -> SrCase {
    let mut case = SrCase {
        count: u8::try_from(list.len()).unwrap(),
        spare: 1,
        dead,
        group_of,
        started,
        start,
        frame_time: 4242,
        ..SrCase::default()
    };
    case.list[..list.len()].copy_from_slice(list);
    case
}

fn probe(candidate: DrainFn, case: &SrCase) -> u32 {
    // SAFETY: the oracle owns the fixture every adapter and export reach;
    // the case outlives the call.
    unsafe { oracle_video_start_ready_encoder_groups_probe(candidate, case) }
}

/// The original's trace, strong and weak count changes and group starts.
fn original(case: &SrCase) -> (String, [i32; ENCODERS], [i32; ENCODERS], [u64; GROUPS]) {
    let mut out = SrResult::default();
    // SAFETY: the oracle writes one result for the case.
    unsafe { oracle_video_start_ready_encoder_groups_original(case, &mut out) };
    assert!(out.emptied && out.untouched);
    // SAFETY: NUL-terminated by the oracle.
    let trace = unsafe { CStr::from_ptr(out.trace.as_ptr()) }
        .to_str()
        .unwrap()
        .to_owned();
    (trace, out.strong, out.weak, out.start)
}

const NO_GROUPS: [u8; ENCODERS] = [NONE; ENCODERS];
/// Encoders 1 and 2 in group 0.
const PAIR: [u8; ENCODERS] = [NONE, 0, 0, NONE];

#[test]
fn real_header_adapters() {
    // SAFETY: the oracle checks the adapters on its own fixture.
    assert!(unsafe { oracle_video_start_ready_encoder_groups_adapters() });
}

#[test]
fn original_matches_the_characterization() {
    // Empty list.
    assert_eq!(
        original(&case(&[], NO_GROUPS, 0, [0; 2], [0; 2])).0,
        "L[s0w0]U[s0w0]"
    );
    // A NULL entry: nothing to upgrade or release.
    assert_eq!(
        original(&case(&[NONE], NO_GROUPS, 0, [0; 2], [0; 2])).0,
        "L[s0w0]U[s0w0]"
    );
    // A dead entry: its weak reference is released, nothing else.
    let (trace, strong, weak, _) = original(&case(&[0], NO_GROUPS, 1, [0; 2], [0; 2]));
    assert_eq!(trace, "L[s0w0]U[s0w-1]");
    assert_eq!((strong, weak), ([0; 4], [-1, 0, 0, 0]));
    // A group-less encoder: upgraded and released.
    assert_eq!(
        original(&case(&[1], NO_GROUPS, 0, [0; 2], [0; 2])).0,
        "L[s0w0]U[s0w-1]"
    );
    // A group that starts: references under its mutex, alignment and
    // releases after it, with the frame time.
    let (trace, strong, weak, start) = original(&case(&[2], PAIR, 0, [2, 0], [0; 2]));
    assert_eq!(trace, "L[s0w0]l0[s1w-1]u0[s3w-1]a1[s3w-1]a2[s2w-1]U[s0w-1]");
    assert_eq!((strong, weak, start), ([0; 4], [0, 0, -1, 0], [4242, 0]));
    // Not fully started, then already started: no start, no alignment.
    for (started, start) in [([1, 0], [0, 0]), ([2, 0], [77, 0])] {
        let (trace, _, _, after) = original(&case(&[1], PAIR, 0, started, start));
        assert_eq!(trace, "L[s0w0]l0[s1w-1]u0[s1w-1]U[s0w-1]");
        assert_eq!(after, start);
    }
    // Two entries of one group: only the first starts it.
    assert_eq!(
        original(&case(&[1, 2], PAIR, 0, [2, 0], [0; 2])).0,
        "L[s0w0]l0[s1w-1]u0[s3w-1]a1[s3w-1]a2[s2w-1]l0[s1w-2]u0[s1w-2]U[s0w-2]"
    );
}

const ALPHABET: [u8; 5] = [0, 1, 2, 3, NONE];

fn lists(max: usize) -> Vec<Vec<u8>> {
    let mut all = vec![Vec::new()];
    let mut layer = vec![Vec::new()];
    for _ in 0..max {
        layer = layer
            .iter()
            .flat_map(|list: &Vec<u8>| {
                ALPHABET.iter().map(move |&value| {
                    let mut next = list.clone();
                    next.push(value);
                    next
                })
            })
            .collect();
        all.extend(layer.iter().cloned());
    }
    all
}

/// Memberships, dead masks and group states the sweeps cover.
fn shapes() -> Vec<SrCase> {
    let mut shapes = Vec::new();
    for group_of in [NO_GROUPS, PAIR, [1, 0, 0, 1], [0, 0, 0, 0]] {
        for dead in [0u8, 0b1001] {
            for (started, start) in [
                ([0, 0], [0, 0]),
                ([2, 2], [0, 0]),
                ([4, 1], [0, 9]),
                ([1, 2], [0, 0]),
            ] {
                shapes.push(case(&[], group_of, dead, started, start));
            }
        }
    }
    shapes
}

#[test]
fn characterized_edges() {
    for list in lists(3) {
        for shape in shapes() {
            let mut case = shape;
            case.count = u8::try_from(list.len()).unwrap();
            case.list[..list.len()].copy_from_slice(&list);
            assert_eq!(
                probe(obs_video_start_ready_encoder_groups, &case),
                0,
                "{case:?}"
            );
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn any_case_matches_c(
        list in prop::collection::vec(prop_oneof![4 => 0..4u8, 1 => Just(NONE)], 0..=LIST),
        group_of in prop::array::uniform4(prop_oneof![Just(NONE), 0..2u8]),
        dead in 0..16u8,
        started in prop::array::uniform2(0..5u32),
        start in prop::array::uniform2(prop_oneof![Just(0u64), 1..100u64]),
        spare in 0..3u8,
        frame_time in 1..u64::MAX,
    ) {
        let mut case = case(&list, group_of, dead, started, start);
        case.spare = spare;
        case.frame_time = frame_time;
        prop_assert_eq!(probe(obs_video_start_ready_encoder_groups, &case), 0);
    }
}

// ---------------------------------------------------------------------------
// mutants, over the same adapters and exports

/// The original's steps, with switches for each broken contract.
#[derive(Clone, Copy, Default)]
struct Breaks {
    align_locked: bool,
    keep_weak: bool,
    no_start_write: bool,
    no_member_ref: bool,
    zero_timestamp: bool,
    no_clear: bool,
    early_release: bool,
    always_start: bool,
}

/// # Safety
/// The probe's live fixture core.
unsafe fn run(video: *mut c_void, frame_time: u64, b: Breaks) {
    // SAFETY: the caller's fixture; each adapter and export is used as the
    // shim does.
    unsafe {
        obs_video_start_ready_encoder_groups_lock(video);
        let mut i = 0;
        while i < obs_video_start_ready_encoder_groups_count(video) {
            let weak = obs_video_start_ready_encoder_groups_at(video, i);
            i += 1;
            let encoder = obs_weak_encoder_get_encoder(weak);
            if !b.keep_weak {
                obs_weak_encoder_release(weak);
            }
            if encoder.is_null() {
                continue;
            }
            if b.early_release {
                obs_encoder_release(encoder);
            }
            let group = obs_video_start_ready_encoder_groups_group(encoder);
            if !group.is_null() {
                let mut align = Vec::new();
                let mut start = 0;
                obs_video_start_ready_encoder_groups_group_lock(group);
                if b.always_start
                    || group_starts(
                        obs_video_start_ready_encoder_groups_group_started(group),
                        obs_video_start_ready_encoder_groups_group_count(group),
                        obs_video_start_ready_encoder_groups_group_start(group),
                    )
                {
                    if !b.no_start_write {
                        obs_video_start_ready_encoder_groups_set_group_start(group, frame_time);
                    }
                    start = if b.zero_timestamp { 0 } else { frame_time };
                    let mut j = 0;
                    while j < obs_video_start_ready_encoder_groups_group_count(group) {
                        let member = obs_video_start_ready_encoder_groups_group_member(group, j);
                        if !b.no_member_ref {
                            obs_encoder_get_ref(member);
                        }
                        align.push(member);
                        j += 1;
                    }
                }
                if !b.align_locked {
                    obs_video_start_ready_encoder_groups_group_unlock(group);
                }
                for member in align {
                    obs_encoder_align_frame_rate_divisor(member, start);
                    obs_encoder_release(member);
                }
                if b.align_locked {
                    obs_video_start_ready_encoder_groups_group_unlock(group);
                }
            }
            if !b.early_release {
                obs_encoder_release(encoder);
            }
        }
        if !b.no_clear {
            obs_video_start_ready_encoder_groups_clear(video);
        }
        obs_video_start_ready_encoder_groups_unlock(video);
    }
}

macro_rules! mutant {
    ($name:ident, $field:ident) => {
        unsafe extern "C" fn $name(video: *mut c_void, frame_time: u64) {
            // SAFETY: called only by the probe with its live fixture.
            unsafe {
                run(
                    video,
                    frame_time,
                    Breaks {
                        $field: true,
                        ..Breaks::default()
                    },
                )
            }
        }
    };
}

unsafe extern "C" fn unbroken(video: *mut c_void, frame_time: u64) {
    // SAFETY: called only by the probe with its live fixture.
    unsafe { run(video, frame_time, Breaks::default()) }
}
mutant!(align_locked, align_locked);
mutant!(keep_weak, keep_weak);
mutant!(no_start_write, no_start_write);
mutant!(no_member_ref, no_member_ref);
mutant!(zero_timestamp, zero_timestamp);
mutant!(no_clear, no_clear);
mutant!(early_release, early_release);
mutant!(always_start, always_start);

#[test]
fn mutants_are_caught() {
    let sweep = |candidate: DrainFn| {
        let mut diff = 0;
        for list in lists(2) {
            for shape in shapes() {
                let mut case = shape;
                case.count = u8::try_from(list.len()).unwrap();
                case.list[..list.len()].copy_from_slice(&list);
                diff |= probe(candidate, &case);
            }
        }
        diff
    };
    // The unbroken model of the steps passes the same sweep.
    assert_eq!(sweep(unbroken), 0);
    for (name, mutant) in [
        ("align_locked", align_locked as DrainFn),
        ("keep_weak", keep_weak),
        ("no_start_write", no_start_write),
        ("no_member_ref", no_member_ref),
        ("zero_timestamp", zero_timestamp),
        ("no_clear", no_clear),
        ("early_release", early_release),
        ("always_start", always_start),
    ] {
        assert_ne!(sweep(mutant), 0, "{name} survived");
    }
}
