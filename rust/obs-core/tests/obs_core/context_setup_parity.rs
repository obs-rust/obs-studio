//! Tier 3: the context setup trio against the original C (#6406), on the
//! real `struct obs_context_data` and adapters of `oracle/context_setup.c`.
//!
//! The same sequence of inits (every object type, public and private, with
//! and without settings, hotkey data, a name and a UUID of several lengths,
//! with each creating step made to fail), frees, control inits and
//! rename-cache entries runs once through the original C and once through
//! the Rust shims; the traces (every call the trio makes outside the
//! context, then every context's fields after each step) must match.

use core::ffi::{c_char, c_void};

use obs_core::ffi::context_setup::{
    obs_context_data, obs_context_data_free, obs_context_data_init, obs_context_init_control,
    obs_data_t, obs_destroy_cb,
};
use proptest::prelude::*;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Op {
    kind: u8,
    context: u8,
    kind_type: u8,
    private: u8,
    settings: u8,
    hotkey: u8,
    name: u8,
    uuid: u8,
    fail: u8,
    object: u8,
}

const INIT: u8 = 0;
const FREE: u8 = 1;
const CONTROL: u8 = 2;
const CACHE: u8 = 3;
const POOL: u8 = 3;
/// `enum obs_obj_type` and one value past it.
const TYPES: u8 = 7;
const SOURCE: u8 = 1;
const OUTPUT: u8 = 2;
const CANVAS: u8 = 5;
/// UUID choices: NULL, "", "short", 36 characters, 37 characters.
const UUIDS: u8 = 5;
const FULL_UUID: u8 = 3;
/// Name choices: NULL, "", "A".
const NAMES: u8 = 3;

type InitFn = unsafe extern "C" fn(
    *mut obs_context_data,
    i32,
    *mut obs_data_t,
    *const c_char,
    *const c_char,
    *mut obs_data_t,
    bool,
) -> bool;
type FreeFn = unsafe extern "C" fn(*mut obs_context_data);
type ControlFn = unsafe extern "C" fn(*mut obs_context_data, *mut c_void, obs_destroy_cb);

unsafe extern "C" {
    fn oracle_context_setup_run(
        init: Option<InitFn>,
        free: Option<FreeFn>,
        control: Option<ControlFn>,
        ops: *const Op,
        count: usize,
        out: *mut u8,
        cap: usize,
    ) -> usize;
}

#[allow(clippy::too_many_arguments)]
fn init(
    context: u8,
    kind_type: u8,
    private: bool,
    settings: u8,
    hotkey: u8,
    name: u8,
    uuid: u8,
    fail: u8,
) -> Op {
    Op {
        kind: INIT,
        context,
        kind_type,
        private: u8::from(private),
        settings,
        hotkey,
        name,
        uuid,
        fail,
        ..Op::default()
    }
}

fn simple(kind: u8, context: u8, object: u8) -> Op {
    Op {
        kind,
        context,
        object,
        ..Op::default()
    }
}

fn run(ops: &[Op], rust: bool) -> String {
    let mut out = vec![0u8; 65536];
    let (i, f, c): (Option<InitFn>, Option<FreeFn>, Option<ControlFn>) = if rust {
        (
            Some(obs_context_data_init),
            Some(obs_context_data_free),
            Some(obs_context_init_control),
        )
    } else {
        (None, None, None)
    };
    // SAFETY: `ops` and `out` are valid for their lengths; the fixture owns
    // every context, handler and object the functions are given.
    let len = unsafe {
        oracle_context_setup_run(
            i,
            f,
            c,
            ops.as_ptr(),
            ops.len(),
            out.as_mut_ptr(),
            out.len(),
        )
    };
    assert_ne!(len, usize::MAX, "fixture out of memory");
    out.truncate(len);
    String::from_utf8(out).expect("ascii trace")
}

fn assert_parity(ops: &[Op]) -> String {
    let c = run(ops, false);
    let rust = run(ops, true);
    assert_eq!(rust, c, "ops {ops:?}");
    c
}

#[test]
fn init_and_free_match_the_c() {
    let trace = assert_parity(&[
        init(0, SOURCE, false, 1, 2, 2, FULL_UUID, 0),
        init(1, OUTPUT, false, 0, 0, 0, 0, 0),
        init(2, CANVAS, true, 2, 0, 0, 2, 0),
        simple(CACHE, 0, 0),
        simple(CACHE, 0, 0),
        simple(CONTROL, 0, 1),
        simple(CONTROL, 1, 5),
        simple(FREE, 0, 0),
        simple(FREE, 1, 0),
        simple(FREE, 2, 0),
    ]);
    assert!(
        trace.contains("\"01234567-89ab-cdef-0123-456789abcdef\""),
        "{trace}"
    );
    assert!(trace.contains('G'), "{trace}");
    assert!(trace.contains("F\"old-1\""), "{trace}");
}

#[test]
fn a_failed_step_frees_the_context_alike() {
    for fail in 1..=3 {
        let trace = assert_parity(&[
            init(0, SOURCE, false, 1, 1, 2, FULL_UUID, fail),
            init(0, SOURCE, false, 1, 1, 2, FULL_UUID, 0),
            simple(FREE, 0, 0),
        ]);
        // The failed init ends 'f', freed and zeroed; the second ends 'T'.
        assert!(trace.contains("!H"), "{trace}");
        assert!(trace.contains("f|0q~~~~~~0~~,"), "{trace}");
        assert!(trace.contains("T|1q"), "{trace}");
    }
}

#[test]
fn every_type_and_uuid_matches_the_c() {
    let mut ops = Vec::new();
    for kind_type in 0..TYPES {
        for uuid in 0..UUIDS {
            for name in 0..NAMES {
                for private in [false, true] {
                    ops.push(init(0, kind_type, private, 0, 0, name, uuid, 0));
                    ops.push(simple(FREE, 0, 0));
                }
            }
        }
    }
    assert_parity(&ops);
}

#[test]
fn free_of_a_zeroed_context_and_twice_matches_the_c() {
    assert_parity(&[
        simple(FREE, 1, 0),
        init(1, SOURCE, false, 0, 0, 2, 0, 0),
        simple(FREE, 1, 0),
        simple(FREE, 1, 0),
    ]);
}

fn ops() -> impl Strategy<Value = Vec<Op>> {
    let one = prop_oneof![
        4 => (0..POOL, 0..TYPES, any::<bool>(), 0u8..3, 0u8..3, 0..NAMES, 0..UUIDS, 0u8..4)
            .prop_map(|(c, t, p, s, h, n, u, f)| init(c, t, p, s, h, n, u, f)),
        3 => (0..POOL).prop_map(|c| simple(FREE, c, 0)),
        2 => (0..POOL, 0u8..6).prop_map(|(c, o)| simple(CONTROL, c, o)),
        2 => (0..POOL).prop_map(|c| simple(CACHE, c, 0)),
    ];
    prop::collection::vec(one, 0..32)
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn random_sequences_match_the_c(ops in ops()) {
        assert_parity(&ops);
    }
}
