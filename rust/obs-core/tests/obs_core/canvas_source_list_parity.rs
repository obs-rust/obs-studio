//! Tier 3: the original `obs_canvas_insert_source` / `obs_canvas_remove_source`
//! (#6604; renamed `oracle_*`) vs the Rust bridges over the production
//! adapters, on real `struct obs_source` / `struct obs_canvas` /
//! `struct obs_scene` / `struct obs_scene_item` layouts. References, weak
//! canvases, the name table, the signal, the scene predicates and both
//! enumerations are recording stand-ins shared by both sides, so the traces
//! hold every call and its arguments in order, then each source's weak
//! canvas and wait mutex and the canvas flags.
//!
//! Two intentional differences in these sequential runs. #7743: the C releases
//! the source's weak reference before it clears the pointer to it; the Rust
//! takes one of its own, clears the pointer after `source_remove`, and then
//! releases both. #7980: the C locks each scene inside the enumeration, under
//! the canvas's lock; the Rust only takes references there and walks the scenes
//! afterwards. [`own_weak`] and [`scenes_after_the_list`] rewrite only the
//! original's trace that way. The rest of the difference shows only with two threads (#7742, #7744) and is in
//! the Tier 1 tests and in `test/cmocka/test_canvas_lifetimes.c`.
use core::ffi::{CStr, c_char, c_void};

use obs_core::ffi::canvas_source_list::{insert_source_bridge, remove_source_bridge};
use proptest::prelude::*;

unsafe extern "C" {
    fn oracle_obs_canvas_insert_source(canvas: *mut c_void, source: *mut c_void);
    fn oracle_obs_canvas_remove_source(source: *mut c_void);
    fn oracle_csl_new(
        canvas_of: *const u8,
        canvas_mutex: u32,
        scene_mask: u32,
        group_mask: u32,
        flags: *const u32,
        alive: *const bool,
        scene_items: *const u8,
        mutate: u32,
    ) -> *mut c_void;
    fn oracle_csl_select(fixture: *mut c_void);
    fn oracle_csl_source(fixture: *mut c_void, index: u32) -> *mut c_void;
    fn oracle_csl_canvas(fixture: *mut c_void, index: u32) -> *mut c_void;
    fn oracle_csl_trace(fixture: *mut c_void) -> *const c_char;
    fn oracle_csl_free(fixture: *mut c_void);
}

const SOURCES: usize = 6;
const NONE: u8 = 255;
const SCENE_REF: u32 = 1 << 3;
const FLIP_ON_SIGNAL: u32 = 1;

#[derive(Clone, Copy, Debug)]
enum Op {
    Insert { canvas: u32, source: u32 },
    Remove { source: u32 },
}

#[derive(Clone, Debug)]
struct Case {
    canvas_of: [u8; SOURCES],
    canvas_mutex: u32,
    scene_mask: u32,
    group_mask: u32,
    flags: [u32; 2],
    alive: [bool; 2],
    /// Per scene: the scene source, then four item sources.
    scene_items: [[u8; 5]; 3],
    mutate: u32,
    ops: Vec<Op>,
}

impl Case {
    fn new(ops: Vec<Op>) -> Self {
        Self {
            canvas_of: [NONE; SOURCES],
            canvas_mutex: 0,
            scene_mask: 0,
            group_mask: 0,
            flags: [SCENE_REF, 0],
            alive: [true, true],
            scene_items: [[NONE; 5]; 3],
            mutate: 0,
            ops,
        }
    }
}

fn run(rust: bool, case: &Case) -> String {
    // SAFETY: the fixture owns real C layouts and lives until freed; the
    // stand-ins it selects are thread-local.
    unsafe {
        let fixture = oracle_csl_new(
            case.canvas_of.as_ptr(),
            case.canvas_mutex,
            case.scene_mask,
            case.group_mask,
            case.flags.as_ptr(),
            case.alive.as_ptr(),
            case.scene_items.as_ptr().cast(),
            case.mutate,
        );
        assert!(!fixture.is_null());
        oracle_csl_select(fixture);
        for op in &case.ops {
            match *op {
                Op::Insert { canvas, source } => {
                    let canvas = oracle_csl_canvas(fixture, canvas);
                    let source = oracle_csl_source(fixture, source);
                    if rust {
                        insert_source_bridge(canvas, source);
                    } else {
                        oracle_obs_canvas_insert_source(canvas, source);
                    }
                }
                Op::Remove { source } => {
                    let source = oracle_csl_source(fixture, source);
                    if rust {
                        remove_source_bridge(source);
                    } else {
                        oracle_obs_canvas_remove_source(source);
                    }
                }
            }
        }
        let trace = CStr::from_ptr(oracle_csl_trace(fixture))
            .to_string_lossy()
            .into_owned();
        oracle_csl_free(fixture);
        trace
    }
}

/// The original's trace with each removal's weak reference handled as the Rust
/// does it: one more is taken before the upgrade, and both go at the end.
fn own_weak(original: &str) -> String {
    let mut out = String::new();
    let mut pending = None;
    for line in original.lines() {
        if let Some(upgrade) = line.strip_prefix("get_canvas ") {
            let (weak, canvas) = upgrade.split_once(" -> ").unwrap();
            out += &format!("own_weak {weak}\n{line}\n");
            pending = Some((weak, canvas == "canvas"));
        } else if line.starts_with("release_weak ") {
            let (weak, alive) = pending.unwrap();
            assert_eq!(line, format!("release_weak {weak}"));
            if !alive {
                out += &format!("{line}\n{line}\n");
            }
        } else {
            out += &format!("{line}\n");
            if line.starts_with("release_canvas ") {
                let (weak, _) = pending.unwrap();
                out += &format!("release_weak {weak}\nrelease_weak {weak}\n");
            }
        }
    }
    out
}

/// The original's trace with a group's removal as the Rust does it: each scene
/// referenced in the enumeration, then walked and released.
fn scenes_after_the_list(original: &str) -> String {
    let mut out = String::new();
    let mut lines = original.lines().peekable();
    while let Some(line) = lines.next() {
        out += &format!("{line}\n");
        if !line.starts_with("enum_scenes ") {
            continue;
        }
        let mut walks = String::new();
        let mut walked = None;
        while let Some(step) = lines.next_if(|step| !step.starts_with("release_canvas ")) {
            if let Some(scene) = step.strip_prefix("scene_from ") {
                if let Some(before) = walked.replace(scene) {
                    walks += &format!("release_source {before}\n");
                }
                out += &format!("get_ref {scene}\n");
            }
            walks += &format!("{step}\n");
        }
        if let Some(last) = walked {
            walks += &format!("release_source {last}\n");
        }
        out += &walks;
    }
    out
}

fn compare(case: &Case) -> String {
    let c = run(false, case);
    let rust = run(true, case);
    assert_eq!(rust, scenes_after_the_list(&own_weak(&c)), "{case:?}");
    c
}

#[test]
fn insert_scene_matches_the_original() {
    let mut case = Case::new(vec![Op::Insert {
        canvas: 0,
        source: 1,
    }]);
    case.scene_mask = 1 << 1;
    let trace = compare(&case);
    assert!(trace.starts_with(
        "is_scene s1\n\
         get_ref s1\n\
         get_weak c0\n\
         insert_name s1 mutex=0 head=ok\n\
         signal source_add c0 s1\n"
    ));
    assert!(trace.contains("s1 weak=w0 mutex=0\n"));
}

#[test]
fn move_between_canvases_matches_the_original() {
    let mut case = Case::new(vec![
        Op::Insert {
            canvas: 1,
            source: 0,
        },
        Op::Insert {
            canvas: 0,
            source: 0,
        },
    ]);
    case.scene_mask = 1;
    let trace = compare(&case);
    assert!(trace.contains(
        "get_canvas w1 -> canvas\n\
         release_weak w1\n\
         remove_name s0 mutex=1 head=ok\n\
         signal source_remove c1 s0\n\
         is_group s0\n\
         release_canvas c1\n"
    ));
    assert!(trace.contains("s0 weak=w0 mutex=0\n"));
}

#[test]
fn remove_with_a_dead_canvas_matches_the_original() {
    let mut case = Case::new(vec![Op::Remove { source: 2 }]);
    case.canvas_of[2] = 0;
    case.alive[0] = false;
    let trace = compare(&case);
    assert!(trace.starts_with("get_canvas w0 -> null\nrelease_weak w0\ns0 weak="));
    assert!(trace.contains("s2 weak=w-1 mutex=8\n"));

    let never = compare(&Case::new(vec![Op::Remove { source: 3 }]));
    assert!(never.starts_with("get_canvas w-1 -> null\nrelease_weak w-1\n"));
}

#[test]
fn remove_restores_only_the_canvas_mutex() {
    for canvas_mutex in [0, 1 << 2] {
        let mut case = Case::new(vec![Op::Remove { source: 2 }]);
        case.canvas_of[2] = 1;
        case.canvas_mutex = canvas_mutex;
        let trace = compare(&case);
        let expected = if canvas_mutex == 0 { 8 } else { 9 };
        assert!(
            trace.contains(&format!("s2 weak=w-1 mutex={expected}\n")),
            "{trace}"
        );
    }
}

#[test]
fn remove_group_and_scene_references_match_the_original() {
    // Source 0 a group in canvas 0 (holds scenes); scenes 1, 2 and 3.
    let mut case = Case::new(vec![Op::Remove { source: 0 }]);
    case.canvas_of[0] = 0;
    case.scene_mask = 0b1111;
    case.group_mask = 1;
    case.scene_items = [
        [1, 4, 0, NONE, 0],
        [NONE, 0, 0, 0, 0],
        [3, 0, 5, NONE, NONE],
    ];
    let trace = compare(&case);
    assert!(trace.contains(
        "signal source_remove c0 s0\n\
         is_scene s0\n\
         release_source s0\n\
         is_group s0\n\
         enum_scenes c0\n\
         scene_from s1\n\
         enum_items 0\n\
         item_remove 0/1\n\
         item_remove 0/3\n\
         scene_from s3\n\
         enum_items 2\n\
         item_remove 2/0\n\
         release_canvas c0\n"
    ));
}

#[test]
fn flags_changed_by_the_signal_match_the_original() {
    for canvas in [0, 1] {
        let mut case = Case::new(vec![
            Op::Insert { canvas, source: 0 },
            Op::Remove { source: 0 },
        ]);
        case.scene_mask = 1;
        case.mutate = FLIP_ON_SIGNAL;
        compare(&case);
    }
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0u32..2, 0u32..SOURCES as u32).prop_map(|(canvas, source)| Op::Insert { canvas, source }),
        (0u32..SOURCES as u32).prop_map(|source| Op::Remove { source }),
    ]
}

fn slot() -> impl Strategy<Value = u8> {
    prop_oneof![Just(NONE), 0u8..SOURCES as u8]
}

proptest! {
    #[test]
    fn any_membership_change_matches_the_original(
        canvas_of in prop::array::uniform6(prop_oneof![Just(NONE), 0u8..2]),
        canvas_mutex in 0u32..64,
        scene_mask in 0u32..64,
        group_mask in 0u32..64,
        flags in prop::array::uniform2(prop_oneof![Just(0u32), Just(SCENE_REF), any::<u32>()]),
        alive in prop::array::uniform2(any::<bool>()),
        scene_items in prop::array::uniform3(prop::array::uniform5(slot())),
        mutate in 0u32..2,
        ops in prop::collection::vec(op(), 1..6),
    ) {
        compare(&Case {
            canvas_of,
            canvas_mutex,
            scene_mask,
            group_mask,
            flags,
            alive,
            scene_items,
            mutate,
            ops,
        });
    }
}
