//! Tier 3: the unchanged graphics context (`libobs/graphics/graphics-context.c.h`)
//! and the Rust shim over the unchanged field adapters
//! (`libobs/graphics/graphics-context-fields.c.h`) and one recorder, which
//! replaces every libobs call those adapters make. Both implementations
//! allocate the context themselves, open the module through the recorder and
//! fill the exports table from `load_graphics_imports()`, so the log of calls,
//! the return codes and the reference count compare exactly.
//!
//! Intentional difference: the Rust `gs_enter_context` logs a thread that holds
//! a source's `async_mutex` or `filter_mutex` (#7690). No thread here does.
//!
//! The fixture's failing-step flags are only armed where the original
//! terminates: a failure inside `graphics_init` leaves the device entered with
//! a zero reference count, so `gs_destroy`'s leave loop never finishes in
//! either implementation (upstream behaviour, kept verbatim).
use obs_c_oracle as _;
use obs_graphics::ffi::context as rust;
use proptest::prelude::*;
use std::ffi::{c_char, c_int, c_long, c_uint, c_void};
use std::ptr;

unsafe extern "C" {
    fn oracle_gs_create(pgraphics: *mut *mut c_void, module: *const c_char, adapter: u32) -> c_int;
    fn oracle_gs_destroy(graphics: *mut c_void);
    fn oracle_gs_enter_context(graphics: *mut c_void);
    fn oracle_gs_leave_context();
    fn oracle_gs_get_context() -> *mut c_void;

    fn oracle_graphics_context_reset(armed: *const GcCase);
    fn oracle_graphics_context_log_count() -> u32;
    fn oracle_graphics_context_log_code(index: u32) -> u32;
    fn oracle_graphics_context_log_arg(index: u32) -> u32;
    fn oracle_graphics_context_log_overflowed() -> bool;
    fn oracle_graphics_context_current() -> *mut c_void;
    fn oracle_graphics_context_ref(graphics: *mut c_void) -> c_long;
    fn oracle_graphics_context_has_device(graphics: *mut c_void) -> bool;
    fn oracle_graphics_context_arm_effects(graphics: *mut c_void, count: u32);
}

/// The steps the recorder logs, in `oracle/graphics_context.c` order.
const GC_MUTEX_INIT_VALUE: u32 = 1;
const GC_MUTEX_INIT: u32 = 2;
const GC_MUTEX_DESTROY: u32 = 3;
const GC_MUTEX_LOCK: u32 = 4;
const GC_MUTEX_UNLOCK: u32 = 5;
const GC_DLOPEN: u32 = 6;
const GC_DLCLOSE: u32 = 7;
const GC_LOAD_IMPORTS: u32 = 8;
const GC_DEVICE_CREATE: u32 = 9;
const GC_MAX_TEXTURE_SIZE: u32 = 10;
const GC_SET_MAX_TEXTURE_SIZE: u32 = 11;
const GC_IMAGE_DEPS_INIT: u32 = 12;
const GC_IMAGE_DEPS_FREE: u32 = 13;
const GC_DEVICE_ENTER: u32 = 14;
const GC_DEVICE_LEAVE: u32 = 15;
const GC_DEVICE_DESTROY: u32 = 16;
const GC_IMMEDIATE_VB: u32 = 17;
const GC_SPRITE_VB: u32 = 18;
const GC_VB_DESTROY: u32 = 19;
const GC_BLEND_SEPARATE: u32 = 20;
const GC_BLEND_OP: u32 = 21;
const GC_EFFECT_DESTROY: u32 = 22;
const GC_LOG: u32 = 23;

/// `struct gc_case` in `oracle/graphics_context.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct GcCase {
    module: c_int,
    imports: c_int,
    device_error: c_int,
    immediate_vb: c_int,
    sprite_vbs: c_int,
    mutex: c_int,
    effect_mutex: c_int,
    max_texture: c_uint,
}

impl GcCase {
    /// A case that reaches a live device and returns from every call.
    fn complete(max_texture: u32) -> Self {
        Self {
            module: 1,
            imports: 1,
            device_error: 0,
            immediate_vb: 1,
            sprite_vbs: 1,
            mutex: 1,
            effect_mutex: 1,
            max_texture,
        }
    }
}

#[derive(Debug, Default, PartialEq)]
struct Observed {
    code: i32,
    created: bool,
    /// `(step, argument)` for every call either implementation made.
    log: Vec<(u32, u32)>,
    overflowed: bool,
    ref_entered: c_long,
    current_entered: bool,
    /// `gs_get_context()` returned the entered context while it was current.
    get_context_entered: bool,
    ref_after_one_leave: c_long,
    current_after_leaves: bool,
    has_device: bool,
    current_after_destroy: bool,
    /// `gs_get_context()` returned nothing once the context was destroyed.
    get_context_after_destroy: bool,
}

/// Run one case through one implementation: create, two entries, one leave,
/// the last leave, then destroy.
fn run(use_rust: bool, case: GcCase, adapter: u32) -> Observed {
    let module = c"libobs-d3d11.dll".as_ptr();
    let mut out: *mut c_void = ptr::null_mut();
    let mut observed = Observed::default();

    // SAFETY: the recorder and the thread-local context are fixture state; the
    // returned pointer is owned by the run and freed by its own destroy.
    unsafe {
        oracle_graphics_context_reset(&raw const case);
        observed.code = if use_rust {
            rust::gs_create(&mut out, module, adapter)
        } else {
            oracle_gs_create(&mut out, module, adapter)
        };
        observed.created = !out.is_null();

        if observed.created {
            oracle_graphics_context_arm_effects(out, 2);

            enter(use_rust, out);
            enter(use_rust, out);
            observed.ref_entered = oracle_graphics_context_ref(out);
            observed.current_entered = oracle_graphics_context_current() == out;
            observed.get_context_entered = get_context(use_rust) == out;

            leave(use_rust);
            observed.ref_after_one_leave = oracle_graphics_context_ref(out);

            leave(use_rust);
            observed.current_after_leaves = oracle_graphics_context_current() == out;
            observed.has_device = oracle_graphics_context_has_device(out);

            if use_rust {
                rust::gs_destroy(out);
            } else {
                oracle_gs_destroy(out);
            }
        }

        observed.log = (0..oracle_graphics_context_log_count())
            .map(|index| {
                (
                    oracle_graphics_context_log_code(index),
                    oracle_graphics_context_log_arg(index),
                )
            })
            .collect();
        observed.overflowed = oracle_graphics_context_log_overflowed();
        observed.current_after_destroy = oracle_graphics_context_current() == out;
        observed.get_context_after_destroy = get_context(use_rust).is_null();
    }

    observed
}

/// The exported getter: the original's, or the Rust shim's over the same
/// thread-local context.
fn get_context(use_rust: bool) -> *mut c_void {
    // SAFETY: reads this thread's current context and nothing else.
    unsafe {
        if use_rust {
            rust::gs_get_context()
        } else {
            oracle_gs_get_context()
        }
    }
}

fn enter(use_rust: bool, graphics: *mut c_void) {
    // SAFETY: `graphics` is the live context of this run on this thread.
    unsafe {
        if use_rust {
            rust::gs_enter_context(graphics);
        } else {
            oracle_gs_enter_context(graphics);
        }
    }
}

fn leave(use_rust: bool) {
    // SAFETY: balances one `enter` on this thread.
    unsafe {
        if use_rust {
            rust::gs_leave_context();
        } else {
            oracle_gs_leave_context();
        }
    }
}

/// The recorded argument of every call to `step`, in call order.
fn log(observed: &Observed, step: u32) -> Vec<u32> {
    observed
        .log
        .iter()
        .filter(|(code, _)| *code == step)
        .map(|(_, arg)| *arg)
        .collect()
}

fn compare(case: GcCase, adapter: u32) {
    let original = run(false, case, adapter);
    let ported = run(true, case, adapter);
    assert_eq!(ported, original, "{case:?} adapter {adapter}");

    if case.module == 0 {
        assert_module_missing(&ported);
    } else if case.imports == 0 {
        assert_imports_missing(&ported);
    } else if case.device_error != 0 {
        assert_device_missing(&ported, case, adapter);
    } else {
        assert_complete_context(&ported, case);
    }
    assert!(!ported.overflowed, "the recorder holds every step");
}

/// `case.module == 0`: the module never opens, so both mutexes are destroyed
/// without a `dlclose`.
fn assert_module_missing(observed: &Observed) {
    assert_eq!((observed.code, observed.created), (-2, false));
    assert_eq!(
        observed.log[..3],
        [
            (GC_MUTEX_INIT_VALUE, 0),
            (GC_MUTEX_INIT_VALUE, 0),
            (GC_DLOPEN, 0)
        ],
        "both mutexes are initialised before the module is opened"
    );
    assert_eq!(log(observed, GC_DLCLOSE).len(), 0, "no module was opened");
    assert_eq!(log(observed, GC_MUTEX_DESTROY), [0, 0]);
}

/// `case.imports == 0`: `load_graphics_imports()` fails, so the opened module
/// is closed without a device.
fn assert_imports_missing(observed: &Observed) {
    assert_eq!((observed.code, observed.created), (-1, false));
    assert_eq!(
        log(observed, GC_LOAD_IMPORTS),
        [0],
        "the imports never loaded"
    );
    assert_eq!(
        log(observed, GC_DLCLOSE),
        [1],
        "the opened module is closed"
    );
    assert_eq!(log(observed, GC_DEVICE_CREATE).len(), 0);
}

/// `case.device_error != 0`: `gs_create_device()` fails, so the device is never
/// entered.
fn assert_device_missing(observed: &Observed, case: GcCase, adapter: u32) {
    assert_eq!(
        (observed.code, observed.created),
        (case.device_error, false)
    );
    assert_eq!(log(observed, GC_DEVICE_CREATE), [adapter]);
    assert_eq!(
        log(observed, GC_DEVICE_ENTER).len(),
        0,
        "the device was never made"
    );
}

/// A complete context, in the order the implementation reaches each step:
/// setup, the reference count across the entries and leaves, then destroy.
fn assert_complete_context(observed: &Observed, case: GcCase) {
    assert_complete_setup(observed, case);
    assert_complete_refcounts(observed);
    assert_complete_teardown(observed, case);
}

fn assert_complete_setup(observed: &Observed, case: GcCase) {
    assert_eq!((observed.code, observed.created), (0, true));
    assert_eq!(log(observed, GC_LOAD_IMPORTS), [1]);
    assert_eq!(log(observed, GC_MAX_TEXTURE_SIZE), [case.max_texture]);
    assert_eq!(
        log(observed, GC_MUTEX_INIT),
        [0, 1],
        "the mutex, then the effect mutex"
    );
    assert_eq!(log(observed, GC_MUTEX_INIT_VALUE), [0, 0], "both mutexes");
    assert_eq!(
        log(observed, GC_MUTEX_LOCK),
        [0],
        "only the first entry locks"
    );
    assert_eq!(
        log(observed, GC_MUTEX_UNLOCK),
        [0],
        "only the last leave unlocks"
    );
    assert_eq!(
        log(observed, GC_SPRITE_VB),
        [16, 16 | 2, 16, 16, 0],
        "sprite 0, the subregion, sprites 1 and 2 dup, sprite 3 takes vbd"
    );
    assert_eq!(log(observed, GC_IMMEDIATE_VB), [2], "GS_DYNAMIC");
    assert_eq!(
        log(observed, GC_BLEND_SEPARATE),
        [4 | 5 << 8 | 1 << 16 | 5 << 24],
        "GS_BLEND_SRCALPHA/INVSRCALPHA over ONE/INVSRCALPHA"
    );
    assert_eq!(log(observed, GC_BLEND_OP), [0], "GS_BLEND_OP_ADD");
    assert_eq!(
        observed.log.iter().filter(|(c, _)| *c == GC_LOG).count(),
        0,
        "a complete context logs nothing"
    );
}

fn assert_complete_refcounts(observed: &Observed) {
    assert_eq!(observed.ref_entered, 2);
    assert!(observed.current_entered);
    assert_eq!(observed.ref_after_one_leave, 1);
    assert!(
        !observed.current_after_leaves,
        "the last leave clears the thread"
    );
    assert!(
        observed.get_context_entered,
        "get_context returns the entered context"
    );
    assert!(observed.has_device);
    assert!(!observed.current_after_destroy);
    assert!(
        observed.get_context_after_destroy,
        "and nothing once it is destroyed"
    );
}

fn assert_complete_teardown(observed: &Observed, case: GcCase) {
    assert_eq!(
        log(observed, GC_EFFECT_DESTROY),
        [0, 1],
        "the cached effects in order"
    );
    assert_eq!(
        log(observed, GC_VB_DESTROY),
        [2, 5, 4, 3, 1, 0],
        "the subregion, sprites 3..0, then the immediate buffer"
    );
    assert_eq!(log(observed, GC_DEVICE_DESTROY), [1]);
    assert_eq!(
        log(observed, GC_DEVICE_ENTER),
        [1, 1, 1],
        "the end of init, the first entry and destroy"
    );
    assert_eq!(
        log(observed, GC_DEVICE_LEAVE),
        [1, 1],
        "the end of init and the last leave"
    );
    assert_eq!(
        log(observed, GC_SET_MAX_TEXTURE_SIZE),
        [case.max_texture, 0],
        "the image limit starts at the device's and is cleared on destroy"
    );
    assert_eq!(log(observed, GC_DLCLOSE), [1]);
    assert_eq!(log(observed, GC_IMAGE_DEPS_INIT), [0]);
    assert_eq!(log(observed, GC_IMAGE_DEPS_FREE), [0]);
}

#[test]
fn test_complete_context_steps() {
    compare(GcCase::complete(8192), 0);
}

#[test]
fn test_module_not_found() {
    compare(
        GcCase {
            module: 0,
            ..GcCase::complete(8192)
        },
        3,
    );
}

#[test]
fn test_load_imports_failure() {
    compare(
        GcCase {
            imports: 0,
            ..GcCase::complete(8192)
        },
        0,
    );
}

#[test]
fn test_device_create_failure() {
    compare(
        GcCase {
            device_error: -3,
            ..GcCase::complete(8192)
        },
        1,
    );
}

#[test]
fn test_zero_max_texture_size() {
    compare(GcCase::complete(0), 2);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Only the failing steps that terminate are armed. A failure inside
    /// `graphics_init` leaves the device entered with a zero reference count,
    /// so `gs_destroy`'s leave loop never terminates in either implementation
    /// (upstream behaviour, kept verbatim): those steps are not generated.
    #[test]
    fn test_context_lifecycle_matches(
        module in any::<bool>(),
        imports in any::<bool>(),
        device_error in prop::sample::select(vec![0, -3, -7]),
        adapter in 0u32..4,
        max_texture in prop::sample::select(vec![0, 1, 8192, u32::MAX]),
    ) {
        let case = GcCase {
            module: if module { 1 } else { 0 },
            imports: if imports { 1 } else { 0 },
            device_error,
            immediate_vb: 1,
            sprite_vbs: 1,
            mutex: 1,
            effect_mutex: 1,
            max_texture,
        };
        compare(case, adapter);
    }
}
