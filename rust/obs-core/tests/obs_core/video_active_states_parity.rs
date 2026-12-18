//! Tier 3: the original extracted `update_active_states()` versus the Rust
//! safe core of `obs_core::video_active_states` on one recording fixture
//! (oracle/video_active_states.c), through the real-named field adapters of
//! `libobs/obs-video-active-states-fields.c.h`. Compared: every byte of the
//! final mix state, the full trace of core reads, lock/unlock, atomic
//! reads/stores, `textures_copied` memset and the two frame-info deque frees,
//! and the checks that the count and clears run only under the lock and that
//! the list and every mix's untouched fields survive. Cases: the full
//! was-flag/counter matrix, empty and duplicate lists, every pool handle in
//! list order, and proptest lists/counts with full-range counters and flags.
//! Mutants are observable through the probe's difference bits. Excluded: an
//! uninitialized core, a NULL or dead listed mix, a concurrent list change and
//! overflowing counts, outside the original's contract.
use core::ffi::{CStr, c_char, c_long, c_void};
use obs_c_oracle::video_active_states::{
    oracle_vats_adapters, oracle_vats_original, oracle_vats_probe,
};
use obs_core::video_active_states::{Host, update_active_states};
use proptest::prelude::*;
use std::panic::{AssertUnwindSafe, catch_unwind};

const POOL: usize = 8;
const LIST: usize = 16;
const TRACE: usize = 512;

/// `struct vats_case` of the oracle, mirrored field for field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct VatsCase {
    list: [u8; LIST],
    count: usize,
    raw: [c_long; POOL],
    gpu: [c_long; POOL],
    raw_was: [u8; POOL],
    gpu_was: [u8; POOL],
    was: [u8; POOL],
    rendered: [u8; POOL],
    converted: [u8; POOL],
    copied: [u8; POOL],
    cur_texture: [i32; POOL],
}

/// `struct vats_state` of the oracle: the mix flags and counters, the two
/// deques freed or not, and the fixture's untouched/overflow checks.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct VatsState {
    raw_was: [u8; POOL],
    gpu_was: [u8; POOL],
    was: [u8; POOL],
    rendered: [u8; POOL],
    converted: [u8; POOL],
    copied: [[u8; 2]; POOL],
    cur_texture: [i32; POOL],
    buffer_freed: [u8; POOL],
    gpu_freed: [u8; POOL],
    locked: u8,
    untouched: u8,
    list_ok: u8,
    overflow: u8,
}

unsafe extern "C" {
    fn oracle_vats_lock_mixes();
    fn oracle_vats_unlock_mixes();
    fn oracle_vats_mix_count() -> usize;
    fn oracle_vats_mix_at(index: usize) -> *mut c_void;
    fn oracle_vats_raw_was_active(mix: *mut c_void) -> bool;
    fn oracle_vats_gpu_was_active(mix: *mut c_void) -> bool;
    fn oracle_vats_was_active(mix: *mut c_void) -> bool;
    fn oracle_vats_raw_active(mix: *mut c_void) -> c_long;
    fn oracle_vats_gpu_encoder_active(mix: *mut c_void) -> c_long;
    fn oracle_vats_clear_base_frame_data(mix: *mut c_void);
    fn oracle_vats_clear_raw_frame_data(mix: *mut c_void);
    fn oracle_vats_clear_gpu_frame_data(mix: *mut c_void);
    fn oracle_vats_set_gpu_was_active(mix: *mut c_void, active: bool);
    fn oracle_vats_set_raw_was_active(mix: *mut c_void, active: bool);
    fn oracle_vats_set_was_active(mix: *mut c_void, active: bool);
}

/// The safe core's host: every step is the oracle's export of the same name,
/// so both runs take the same recording doubles on the same fixture.
struct Mirror;

impl Host for Mirror {
    type Mix = *mut c_void;

    fn lock_mixes(&mut self) {
        // SAFETY: the fixture core's mixes_mutex, held by the oracle for this
        // thread during the run.
        unsafe { oracle_vats_lock_mixes() }
    }

    fn unlock_mixes(&mut self) {
        // SAFETY: as above; the core's mutex is released by the same oracle.
        unsafe { oracle_vats_unlock_mixes() }
    }

    fn mix_count(&mut self) -> usize {
        // SAFETY: as above; the list is the fixture's own.
        unsafe { oracle_vats_mix_count() }
    }

    fn mix_at(&mut self, index: usize) -> Self::Mix {
        // SAFETY: as above; `index` is below the count the core just read.
        unsafe { oracle_vats_mix_at(index) }
    }

    fn raw_was_active(&mut self, mix: Self::Mix) -> bool {
        // SAFETY: a listed fixture mix during the run.
        unsafe { oracle_vats_raw_was_active(mix) }
    }

    fn gpu_was_active(&mut self, mix: Self::Mix) -> bool {
        // SAFETY: as above.
        unsafe { oracle_vats_gpu_was_active(mix) }
    }

    fn was_active(&mut self, mix: Self::Mix) -> bool {
        // SAFETY: as above.
        unsafe { oracle_vats_was_active(mix) }
    }

    fn raw_active(&mut self, mix: Self::Mix) -> c_long {
        // SAFETY: as above.
        unsafe { oracle_vats_raw_active(mix) }
    }

    fn gpu_encoder_active(&mut self, mix: Self::Mix) -> c_long {
        // SAFETY: as above.
        unsafe { oracle_vats_gpu_encoder_active(mix) }
    }

    fn clear_base_frame_data(&mut self, mix: Self::Mix) {
        // SAFETY: as above.
        unsafe { oracle_vats_clear_base_frame_data(mix) }
    }

    fn clear_raw_frame_data(&mut self, mix: Self::Mix) {
        // SAFETY: as above.
        unsafe { oracle_vats_clear_raw_frame_data(mix) }
    }

    fn clear_gpu_frame_data(&mut self, mix: Self::Mix) {
        // SAFETY: as above.
        unsafe { oracle_vats_clear_gpu_frame_data(mix) }
    }

    fn set_gpu_was_active(&mut self, mix: Self::Mix, active: bool) {
        // SAFETY: as above.
        unsafe { oracle_vats_set_gpu_was_active(mix, active) }
    }

    fn set_raw_was_active(&mut self, mix: Self::Mix, active: bool) {
        // SAFETY: as above.
        unsafe { oracle_vats_set_raw_was_active(mix, active) }
    }

    fn set_was_active(&mut self, mix: Self::Mix, active: bool) {
        // SAFETY: as above.
        unsafe { oracle_vats_set_was_active(mix, active) }
    }
}

impl VatsCase {
    /// Every pool mix armed with stale flags and one frame, and a list over
    /// `handles` (duplicate entries allowed).
    fn armed(handles: &[u8]) -> Self {
        let mut case = VatsCase::default();
        for index in 0..POOL {
            case.raw_was[index] = 1;
            case.gpu_was[index] = 1;
            case.was[index] = 1;
            case.rendered[index] = 1;
            case.converted[index] = 1;
            case.copied[index] = 1;
            case.cur_texture[index] = 1;
        }
        case.count = handles.len();
        case.list[..handles.len()].copy_from_slice(handles);
        case
    }

    /// One listed mix with the given flags and counters.
    fn one(raw_was: bool, gpu_was: bool, was: bool, raw: c_long, gpu: c_long) -> Self {
        let mut case = VatsCase::armed(&[0]);
        case.raw_was[0] = u8::from(raw_was);
        case.gpu_was[0] = u8::from(gpu_was);
        case.was[0] = u8::from(was);
        case.raw[0] = raw;
        case.gpu[0] = gpu;
        case
    }
}

fn probe(case: &VatsCase) -> u32 {
    // SAFETY: the case is `#[repr(C)]` and the oracle owns the fixture core
    // and mixes every adapter reaches.
    unsafe { oracle_vats_probe(Some(candidate), (case as *const VatsCase).cast::<c_void>()) }
}

/// The original's final state and trace on a fresh fixture.
fn original(case: &VatsCase) -> (VatsState, String) {
    let mut state = VatsState::default();
    let mut trace = [0 as c_char; TRACE];
    // SAFETY: the case is `#[repr(C)]`; the oracle owns the fixture and the
    // buffers are the full `struct vats_state` and NUL-terminated trace.
    unsafe {
        oracle_vats_original(
            (case as *const VatsCase).cast::<c_void>(),
            (&mut state as *mut VatsState).cast::<c_void>(),
            trace.as_mut_ptr(),
            trace.len(),
        );
    }
    let text = unsafe { CStr::from_ptr(trace.as_ptr()) }
        .to_string_lossy()
        .into_owned();
    (state, text)
}

#[test]
fn adapters_run_against_the_fixture() {
    // SAFETY: the oracle's fixture is thread-local and self-managing.
    assert!(unsafe { oracle_vats_adapters() });
}

#[test]
fn full_flag_counter_matrix_matches_original_c() {
    let extremes: [c_long; 5] = [c_long::MIN, -1, 0, 1, c_long::MAX];
    for raw_was in [false, true] {
        for gpu_was in [false, true] {
            for was in [false, true] {
                for &raw in &extremes {
                    for &gpu in &extremes {
                        let case = VatsCase::one(raw_was, gpu_was, was, raw, gpu);
                        assert_eq!(
                            probe(&case),
                            0,
                            "raw_was={raw_was} gpu_was={gpu_was} was={was} raw={raw} gpu={gpu}"
                        );
                    }
                }
            }
        }
    }
}

/// The safe core under the same fixture's adapters. The oracle probe calls
/// this as a C function; under cargo test the original C calls the Rust
/// `obs_video_step_activation` shim, while the safe core here calls the
/// `video_output_step::activation` rule directly. A RED `todo!()` unwinds
/// here instead of aborting the test binary, and the fixture then reports the
/// mutex left held or the state changed, so the probe still fails cleanly.
unsafe extern "C" fn candidate() {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let mut mirror = Mirror;
        update_active_states(&mut mirror);
    }));
}

#[test]
fn empty_list_matches_original_c() {
    let case = VatsCase::armed(&[]);
    assert_eq!(probe(&case), 0);
}

#[test]
fn list_order_duplicates_and_every_pool_handle_match_original_c() {
    for handles in [
        &[][..],
        &[0],
        &[0, 1],
        &[2, 0, 2],
        &[0, 1, 2, 3, 4, 5, 6, 7],
        &[7, 7, 7, 7],
        &[3, 1, 3, 0, 3, 2],
    ] {
        let mut case = VatsCase::armed(handles);
        for (index, &mix) in handles.iter().enumerate() {
            let pool = mix as usize;
            case.raw[pool] = index as c_long;
            case.gpu[pool] = -(index as c_long);
            case.raw_was[pool] = (index % 2) as u8;
            case.gpu_was[pool] = ((index + 1) % 2) as u8;
            case.was[pool] = ((index / 2) % 2) as u8;
        }
        assert_eq!(probe(&case), 0, "{handles:?}");
    }
}

#[test]
fn original_trace_shows_the_fixed_read_clear_and_write_order() {
    let empty = VatsCase::armed(&[]);
    let (_, trace) = original(&empty);
    assert_eq!(trace, "oLooU", "empty list: lock, count, unlock");

    let no_clear = VatsCase::one(true, true, true, 0, 0);
    let (_, trace) = original(&no_clear);
    assert_eq!(
        trace, "oLoor0g0oU",
        "read raw_was, gpu_was, was and the two atomic counts in order"
    );

    let base = VatsCase::one(true, true, false, 1, 0);
    let (_, trace) = original(&base);
    assert_eq!(
        trace, "oLoor0g0b0Ff0BNoU",
        "base clear stores texture_rendered false and frees the raw deque"
    );

    let raw = VatsCase::one(false, true, true, 1, 0);
    let (_, trace) = original(&raw);
    assert_eq!(
        trace, "oLoor0g0m0f0BNoU",
        "raw clear zeroes textures_copied and frees the raw deque"
    );

    let raw_after_base = VatsCase::one(false, true, false, 1, 0);
    let (_, trace) = original(&raw_after_base);
    assert_eq!(
        trace, "oLoor0g0b0Ff0BNm0f0BEoU",
        "base then raw: the second raw-deque free sees it already empty"
    );

    let gpu = VatsCase::one(true, false, true, 0, 1);
    let (_, trace) = original(&gpu);
    assert_eq!(trace, "oLoor0g0f0GNoU", "GPU clear frees the GPU deque");

    let all = VatsCase::one(false, false, false, 1, 1);
    let (_, trace) = original(&all);
    assert_eq!(
        trace, "oLoor0g0b0Ff0BNm0f0BEf0GNoU",
        "base, raw then GPU clears in that order"
    );
}

fn count() -> impl Strategy<Value = c_long> {
    prop_oneof![
        Just(c_long::MIN),
        Just(c_long::MAX),
        -2..3 as c_long,
        any::<c_long>(),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn any_list_and_counters_match_original_c(
        list in proptest::collection::vec(0..POOL as u8, 0..=LIST),
        raw in proptest::array::uniform8(count()),
        gpu in proptest::array::uniform8(count()),
        raw_was in proptest::array::uniform8(any::<u8>()),
        gpu_was in proptest::array::uniform8(any::<u8>()),
        was in proptest::array::uniform8(any::<u8>()),
        rendered in proptest::array::uniform8(any::<u8>()),
        converted in proptest::array::uniform8(any::<u8>()),
        copied in proptest::array::uniform8(any::<u8>()),
        cur_texture in proptest::array::uniform8(any::<i32>()),
    ) {
        let mut case = VatsCase {
            count: list.len(),
            ..VatsCase::default()
        };
        case.list[..list.len()].copy_from_slice(&list);
        case.raw = raw;
        case.gpu = gpu;
        case.raw_was = raw_was;
        case.gpu_was = gpu_was;
        case.was = was;
        case.rendered = rendered;
        case.converted = converted;
        case.copied = copied;
        case.cur_texture = cur_texture;
        prop_assert_eq!(probe(&case), 0, "list {:?}", list);
    }
}
