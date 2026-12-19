//! Tier 3: the original extracted `can_reuse_mix_texture()` versus the Rust
//! safe core of `obs_core::video_mix_reuse` on one recording fixture
//! (oracle/video_mix_reuse.c), through the real-named adapters of
//! `libobs/obs-video-mix-reuse-fields.c.h`. Compared: the boolean answer, the
//! index written only on a match, the trace of core reads and atomic
//! `texture_rendered` loads in walk order, and the untouched list and mix
//! sentinels. Cases: empty, self-first, earlier matches, duplicate keys and
//! list entries, absent target mixes, the rendered-flag rule, each key field
//! mismatch, and proptest lists and key fields over small matching domains.
//! Excluded: an uninitialized core, a NULL or dead listed mix, a concurrent
//! list change and overflowing list sizes, outside the original's contract.
use core::ffi::{CStr, c_char, c_void};
use obs_c_oracle::video_mix_reuse::{
    oracle_vmr_adapters, oracle_vmr_at, oracle_vmr_base_height, oracle_vmr_base_width,
    oracle_vmr_count, oracle_vmr_input, oracle_vmr_original, oracle_vmr_probe, oracle_vmr_record,
    oracle_vmr_render_space, oracle_vmr_rendered, oracle_vmr_view,
};
use obs_core::video_mix_reuse::{Host, can_reuse_mix_texture};
use proptest::prelude::*;
use std::panic::{AssertUnwindSafe, catch_unwind};

const POOL: usize = 8;
const LIST: usize = 16;
const TRACE: usize = 512;
const IDX_SENTINEL: usize = 0xDEAD_BEEF_CAFE_BABE;

/// `struct vmr_case` of the oracle, mirrored field for field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct VmrCase {
    list: [u8; LIST],
    count: usize,
    input: u8,
    view: [usize; POOL],
    render_space: [i32; POOL],
    base_width: [u32; POOL],
    base_height: [u32; POOL],
    rendered: [u8; POOL],
}

/// `struct vmr_state` of the oracle: the answer, written index and fixture
/// checks.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct VmrState {
    matched: u8,
    idx: usize,
    list_ok: u8,
    untouched: u8,
    overflow: u8,
}

/// The safe core's host: every step is the oracle's export of the same
/// adapter, so both runs read the same fixture.
struct Mirror;

impl Host for Mirror {
    type Mix = *const c_void;

    fn mix_count(&mut self) -> usize {
        // SAFETY: the fixture is armed for the current thread by the oracle.
        unsafe { oracle_vmr_count() }
    }

    fn mix_at(&mut self, index: usize) -> Self::Mix {
        // SAFETY: as above; `index` is below the count the core just read.
        unsafe { oracle_vmr_at(index) }
    }

    fn view(&mut self, mix: Self::Mix) -> usize {
        // SAFETY: a live fixture mix during the run.
        unsafe { oracle_vmr_view(mix) }
    }

    fn render_space(&mut self, mix: Self::Mix) -> i32 {
        // SAFETY: as above.
        unsafe { oracle_vmr_render_space(mix) }
    }

    fn base_width(&mut self, mix: Self::Mix) -> u32 {
        // SAFETY: as above.
        unsafe { oracle_vmr_base_width(mix) }
    }

    fn base_height(&mut self, mix: Self::Mix) -> u32 {
        // SAFETY: as above.
        unsafe { oracle_vmr_base_height(mix) }
    }

    fn rendered(&mut self, mix: Self::Mix) -> bool {
        // SAFETY: as above.
        unsafe { oracle_vmr_rendered(mix) }
    }
}

impl VmrCase {
    /// A list over `handles` with every pool mix given distinct key fields
    /// and `texture_rendered = true`.
    fn base(handles: &[u8], input: u8) -> Self {
        let mut case = VmrCase {
            count: handles.len(),
            input,
            ..VmrCase::default()
        };
        case.list[..handles.len()].copy_from_slice(handles);
        for index in 0..POOL {
            case.view[index] = 0x1000 + index * 0x40;
            case.render_space[index] = index as i32 - 2;
            case.base_width[index] = 1000 + index as u32;
            case.base_height[index] = 2000 + index as u32;
            case.rendered[index] = 1;
        }
        case
    }

    /// Copies `src`'s key fields (including `rendered`) onto `dst`.
    fn copy_key(&mut self, dst: u8, src: u8) {
        let dst = dst as usize;
        let src = src as usize;
        self.view[dst] = self.view[src];
        self.render_space[dst] = self.render_space[src];
        self.base_width[dst] = self.base_width[src];
        self.base_height[dst] = self.base_height[src];
        self.rendered[dst] = self.rendered[src];
    }
}

fn probe(case: &VmrCase) -> u32 {
    // SAFETY: `case` is `#[repr(C)]` and the oracle owns the fixture mixes
    // every adapter reaches.
    unsafe { oracle_vmr_probe(Some(candidate), (case as *const VmrCase).cast::<c_void>()) }
}

/// The original C's answer and trace on a fresh fixture.
fn original(case: &VmrCase) -> (VmrState, String) {
    let mut state = VmrState::default();
    let mut trace = [0 as c_char; TRACE];
    // SAFETY: `case` is `#[repr(C)]`; the oracle owns the fixture and the
    // buffers are the full `struct vmr_state` and NUL-terminated trace.
    unsafe {
        oracle_vmr_original(
            (case as *const VmrCase).cast::<c_void>(),
            (&mut state as *mut VmrState).cast::<c_void>(),
            trace.as_mut_ptr(),
            trace.len(),
        );
    }
    let text = unsafe { CStr::from_ptr(trace.as_ptr()) }
        .to_string_lossy()
        .into_owned();
    (state, text)
}

fn assert_original(case: &VmrCase, matched: bool, idx: usize) {
    let (state, trace) = original(case);
    assert_eq!(
        state,
        VmrState {
            matched: u8::from(matched),
            idx,
            list_ok: 1,
            untouched: 1,
            overflow: 0,
        },
        "original result, trace {trace:?}"
    );
    assert_eq!(probe(case), 0, "candidate parity on {case:?}");
}

/// The safe core under the same fixture's adapters. The oracle probe calls
/// this as a C function. A RED `todo!()` unwinds inside `catch_unwind`, so
/// the fixture stays unchanged with an empty trace and the probe reports the
/// difference instead of aborting the test binary.
unsafe extern "C" fn candidate() {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let mut mirror = Mirror;
        // SAFETY: the fixture is armed on this thread by `oracle_vmr_probe`.
        let input = unsafe { oracle_vmr_input() };
        let mut idx = IDX_SENTINEL;
        let matched = can_reuse_mix_texture(&mut mirror, input, &mut idx);
        // SAFETY: the fixture is armed; record the candidate's answer.
        unsafe { oracle_vmr_record(matched, idx) };
    }));
}

#[test]
fn adapters_run_against_the_fixture() {
    // SAFETY: the oracle's fixture is thread-local and self-managing.
    assert!(unsafe { oracle_vmr_adapters() });
}

#[test]
fn original_trace_shows_key_reads_and_walk_order() {
    let (state, trace) = original(&VmrCase::base(&[], 3));
    assert_eq!(trace, "b3To", "empty list: key's rendered load, then count");
    assert_eq!(state.matched, 0);
    assert_eq!(state.idx, IDX_SENTINEL);

    let (state, trace) = original(&VmrCase::base(&[3], 3));
    assert_eq!(trace, "b3Too", "the listed self pointer stops the walk");
    assert_eq!(state.matched, 0);

    let mut case = VmrCase::base(&[1, 3], 3);
    case.copy_key(1, 3);
    let (state, trace) = original(&case);
    assert_eq!(
        trace, "b3Toob1T",
        "input key, count, first entry and its key"
    );
    assert_eq!(state.matched, 1);
    assert_eq!(state.idx, 0);

    let mut case = VmrCase::base(&[1, 3], 3);
    case.copy_key(1, 3);
    case.rendered[1] = 0;
    let (state, trace) = original(&case);
    assert_eq!(trace, "b3Toob1Fo", "mismatch continues to the self pointer");
    assert_eq!(state.matched, 0);

    let mut case = VmrCase::base(&[1, 2, 3], 3);
    case.copy_key(1, 3);
    case.rendered[1] = 0;
    case.copy_key(2, 3);
    let (state, trace) = original(&case);
    assert_eq!(trace, "b3Toob1Fob2T");
    assert_eq!(state.matched, 1);
    assert_eq!(state.idx, 1);
}

#[test]
fn empty_self_and_earlier_match_cases_match_original_c() {
    assert_original(&VmrCase::base(&[], 0), false, IDX_SENTINEL);
    assert_original(&VmrCase::base(&[0], 0), false, IDX_SENTINEL);
    assert_original(&VmrCase::base(&[0, 0], 0), false, IDX_SENTINEL);

    let mut case = VmrCase::base(&[1, 0], 0);
    case.copy_key(1, 0);
    assert_original(&case, true, 0);

    let mut case = VmrCase::base(&[1, 0], 7);
    case.copy_key(1, 7);
    assert_original(&case, true, 0);

    let mut case = VmrCase::base(&[2, 1, 0], 0);
    case.copy_key(1, 0);
    assert_original(&case, true, 1);

    let mut case = VmrCase::base(&[2, 1], 0);
    case.copy_key(2, 0);
    case.copy_key(1, 0);
    case.rendered[1] = 0;
    assert_original(&case, true, 0);

    let mut case = VmrCase::base(&[2, 1, 0], 0);
    case.copy_key(2, 0);
    case.rendered[2] = 0;
    case.copy_key(1, 0);
    assert_original(&case, true, 1);
}

#[test]
fn self_pointer_break_ignores_matching_entries_after_it() {
    let mut case = VmrCase::base(&[0, 1], 0);
    case.copy_key(1, 0);
    assert_original(&case, false, IDX_SENTINEL);

    let mut case = VmrCase::base(&[2, 0, 1], 0);
    case.copy_key(1, 0);
    assert_original(&case, false, IDX_SENTINEL);

    let mut case = VmrCase::base(&[2, 0, 1], 0);
    case.view[2] += 1;
    case.copy_key(1, 0);
    assert_original(&case, false, IDX_SENTINEL);

    let mut case = VmrCase::base(&[1, 0, 1], 0);
    case.copy_key(1, 0);
    assert_original(&case, true, 0);

    let mut case = VmrCase::base(&[2, 0, 0], 0);
    case.view[2] += 1;
    assert_original(&case, false, IDX_SENTINEL);
}

#[test]
fn duplicate_keys_and_list_entries_return_the_first_listed_match() {
    let mut case = VmrCase::base(&[2, 1], 0);
    case.copy_key(2, 0);
    case.copy_key(1, 0);
    assert_original(&case, true, 0);

    let mut case = VmrCase::base(&[1, 1, 2], 0);
    case.copy_key(1, 0);
    case.copy_key(2, 0);
    assert_original(&case, true, 0);

    let mut case = VmrCase::base(&[2, 1, 1], 0);
    case.copy_key(1, 0);
    case.rendered[1] = 0;
    assert_original(&case, false, IDX_SENTINEL);

    let mut case = VmrCase::base(&[5, 3, 2], 7);
    case.copy_key(3, 7);
    assert_original(&case, true, 1);

    let mut case = VmrCase::base(&[3, 5, 2], 7);
    case.copy_key(2, 7);
    assert_original(&case, true, 2);
}

#[test]
fn absent_target_mix_walks_all_entries() {
    assert_original(&VmrCase::base(&[0, 1, 2, 3, 4, 5], 7), false, IDX_SENTINEL);

    let mut case = VmrCase::base(&[0, 1, 2, 3, 4, 5], 7);
    case.copy_key(4, 7);
    assert_original(&case, true, 4);

    // An absent target stops at the first match; no later entry is visited.
    let mut case = VmrCase::base(&[0, 1, 2, 3, 4, 5], 7);
    case.copy_key(1, 7);
    case.copy_key(5, 7);
    assert_original(&case, true, 1);
}

#[test]
fn match_ignores_the_target_rendered_flag_but_requires_the_others() {
    for target_rendered in [0u8, 1] {
        for other_rendered in [0u8, 1] {
            let mut case = VmrCase::base(&[1], 0);
            case.copy_key(1, 0);
            case.rendered[0] = target_rendered;
            case.rendered[1] = other_rendered;
            let expected = other_rendered != 0;
            assert_original(&case, expected, if expected { 0 } else { IDX_SENTINEL });
        }
    }
}

#[test]
fn every_key_field_must_match() {
    let mut case = VmrCase::base(&[1], 0);
    case.copy_key(1, 0);
    assert_original(&case, true, 0);

    let mut case = VmrCase::base(&[1], 0);
    case.copy_key(1, 0);
    case.view[1] ^= 1;
    assert_original(&case, false, IDX_SENTINEL);

    let mut case = VmrCase::base(&[1], 0);
    case.copy_key(1, 0);
    case.render_space[1] += 1;
    assert_original(&case, false, IDX_SENTINEL);

    let mut case = VmrCase::base(&[1], 0);
    case.copy_key(1, 0);
    case.base_width[1] += 1;
    assert_original(&case, false, IDX_SENTINEL);

    let mut case = VmrCase::base(&[1], 0);
    case.copy_key(1, 0);
    case.base_height[1] += 1;
    assert_original(&case, false, IDX_SENTINEL);

    let mut case = VmrCase::base(&[1, 2], 0);
    case.view[0] = usize::MAX;
    case.render_space[0] = i32::MIN;
    case.base_width[0] = u32::MAX;
    case.base_height[0] = 0;
    case.copy_key(1, 0);
    case.view[2] = usize::MAX;
    case.render_space[2] = i32::MIN;
    case.base_width[2] = u32::MAX;
    case.base_height[2] = 0;
    case.rendered[2] = 0;
    assert_original(&case, true, 0);
}

#[test]
fn nonmatching_entries_before_self_are_all_skipped() {
    let mut case = VmrCase::base(&[1, 2, 3, 4, 0, 5], 0);
    for index in 1..=4u8 {
        case.view[index as usize] += 1;
    }
    case.copy_key(5, 0);
    assert_original(&case, false, IDX_SENTINEL);
}

fn dimension() -> impl Strategy<Value = u32> {
    prop_oneof![Just(0u32), Just(1), Just(u32::MAX)]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn any_list_and_key_fields_match_original_c(
        list in proptest::collection::vec(0..POOL as u8, 0..=LIST),
        input in 0..POOL as u8,
        view in proptest::array::uniform8(0..4usize),
        render_space in proptest::array::uniform8(-2..3i32),
        base_width in proptest::array::uniform8(dimension()),
        base_height in proptest::array::uniform8(dimension()),
        rendered in proptest::array::uniform8(any::<u8>()),
    ) {
        let mut case = VmrCase {
            count: list.len(),
            input,
            view,
            render_space,
            base_width,
            base_height,
            rendered,
            ..VmrCase::default()
        };
        case.list[..list.len()].copy_from_slice(&list);
        prop_assert_eq!(probe(&case), 0, "list {:?}, input {}", list, input);
    }
}
