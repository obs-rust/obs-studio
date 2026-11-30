//! Tier 3: the five public source constructors, the original C
//! (`obs-source-public-constructors.c.h`) against the Rust exports, both
//! over one recording stand-in of `obs_source_create_internal_entry()` (the
//! Rust exports reach it through the real fields adapter). The handles are
//! never read, so arbitrary values stand in for them and are compared as
//! numbers. No intentional differences.
use core::ffi::{c_char, c_void};
use obs_source::ffi::source_public_constructors::{
    obs_source_create, obs_source_create_canvas, obs_source_create_private,
    obs_source_create_private_with_canvas, obs_source_create_set_last_ver,
};
use obs_source::source_public_constructors::LIBOBS_API_VER;
use proptest::prelude::*;

type Create =
    unsafe extern "C" fn(*const c_char, *const c_char, *mut c_void, *mut c_void) -> *mut c_void;
type CreatePrivate = unsafe extern "C" fn(*const c_char, *const c_char, *mut c_void) -> *mut c_void;
type CreateCanvas = unsafe extern "C" fn(
    *mut c_void,
    *const c_char,
    *const c_char,
    *mut c_void,
    *mut c_void,
) -> *mut c_void;
type CreatePrivateWithCanvas =
    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, *mut c_void) -> *mut c_void;
type CreateSetLastVer = unsafe extern "C" fn(
    *mut c_void,
    *const c_char,
    *const c_char,
    *const c_char,
    *mut c_void,
    *mut c_void,
    u32,
    bool,
) -> *mut c_void;
type Entry = unsafe extern "C" fn(
    *const c_char,
    *const c_char,
    *const c_char,
    *mut c_void,
    *mut c_void,
    bool,
    u32,
    *mut c_void,
) -> *mut c_void;

unsafe extern "C" {
    fn oracle_spc_begin(result: *mut c_void);
    fn oracle_spc_end(
        id: *mut *const c_char,
        name: *mut *const c_char,
        uuid: *mut *const c_char,
        settings: *mut *mut c_void,
        hotkey_data: *mut *mut c_void,
        private: *mut bool,
        last_obs_ver: *mut u32,
        canvas: *mut *mut c_void,
    ) -> u32;
    fn oracle_spc_adapter(
        id: *const c_char,
        name: *const c_char,
        uuid: *const c_char,
        settings: *mut c_void,
        hotkey_data: *mut c_void,
        private: bool,
        last_obs_ver: u32,
        canvas: *mut c_void,
    ) -> *mut c_void;
    fn oracle_obs_source_create(
        id: *const c_char,
        name: *const c_char,
        settings: *mut c_void,
        hotkey_data: *mut c_void,
    ) -> *mut c_void;
    fn oracle_obs_source_create_private(
        id: *const c_char,
        name: *const c_char,
        settings: *mut c_void,
    ) -> *mut c_void;
    fn oracle_obs_source_create_canvas(
        canvas: *mut c_void,
        id: *const c_char,
        name: *const c_char,
        settings: *mut c_void,
        hotkey_data: *mut c_void,
    ) -> *mut c_void;
    fn oracle_obs_source_create_private_with_canvas(
        canvas: *mut c_void,
        id: *const c_char,
        name: *const c_char,
        settings: *mut c_void,
    ) -> *mut c_void;
    fn oracle_obs_source_create_set_last_ver(
        canvas: *mut c_void,
        id: *const c_char,
        name: *const c_char,
        uuid: *const c_char,
        settings: *mut c_void,
        hotkey_data: *mut c_void,
        last_obs_ver: u32,
        is_private: bool,
    ) -> *mut c_void;
}

/// One constructor call's inputs, every handle a plain number (0 is NULL).
#[derive(Clone, Copy, Debug)]
struct Input {
    canvas: usize,
    id: usize,
    name: usize,
    uuid: usize,
    settings: usize,
    hotkey_data: usize,
    last_obs_ver: u32,
    private: bool,
    result: usize,
}

/// What one constructor did: its result, the number of entry calls and the
/// last call's arguments (handles as numbers).
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    result: usize,
    calls: u32,
    id: usize,
    name: usize,
    uuid: usize,
    settings: usize,
    hotkey_data: usize,
    private: bool,
    last_obs_ver: u32,
    canvas: usize,
}

fn s(value: usize) -> *const c_char {
    core::ptr::without_provenance(value)
}

fn h(value: usize) -> *mut c_void {
    core::ptr::without_provenance_mut(value)
}

/// Run one call between `oracle_spc_begin()` and `oracle_spc_end()`.
fn record(input: Input, call: impl FnOnce(Input) -> *mut c_void) -> Outcome {
    // SAFETY: the stand-in only stores the handles; begin sets the
    // thread's record and end clears it.
    unsafe { oracle_spc_begin(h(input.result)) };
    let result = call(input).addr();
    let (mut id, mut name, mut uuid) = (s(0), s(0), s(0));
    let (mut settings, mut hotkey_data, mut canvas) = (h(0), h(0), h(0));
    let (mut private, mut last_obs_ver) = (false, 0);
    // SAFETY: every out pointer is a live local.
    let calls = unsafe {
        oracle_spc_end(
            &raw mut id,
            &raw mut name,
            &raw mut uuid,
            &raw mut settings,
            &raw mut hotkey_data,
            &raw mut private,
            &raw mut last_obs_ver,
            &raw mut canvas,
        )
    };
    Outcome {
        result,
        calls,
        id: id.addr(),
        name: name.addr(),
        uuid: uuid.addr(),
        settings: settings.addr(),
        hotkey_data: hotkey_data.addr(),
        private,
        last_obs_ver,
        canvas: canvas.addr(),
    }
}

/// One constructor: its name, then the original C and the Rust callers
/// over an [`Input`].
type Pair = (
    &'static str,
    fn(Input) -> *mut c_void,
    fn(Input) -> *mut c_void,
);

/// The five constructors.
fn pairs() -> [Pair; 5] {
    [
        (
            "obs_source_create",
            |i| run_create(oracle_obs_source_create, i),
            |i| run_create(obs_source_create, i),
        ),
        (
            "obs_source_create_private",
            |i| run_private(oracle_obs_source_create_private, i),
            |i| run_private(obs_source_create_private, i),
        ),
        (
            "obs_source_create_canvas",
            |i| run_canvas(oracle_obs_source_create_canvas, i),
            |i| run_canvas(obs_source_create_canvas, i),
        ),
        (
            "obs_source_create_private_with_canvas",
            |i| run_private_canvas(oracle_obs_source_create_private_with_canvas, i),
            |i| run_private_canvas(obs_source_create_private_with_canvas, i),
        ),
        (
            "obs_source_create_set_last_ver",
            |i| run_set_last_ver(oracle_obs_source_create_set_last_ver, i),
            |i| run_set_last_ver(obs_source_create_set_last_ver, i),
        ),
    ]
}

fn run_create(f: Create, i: Input) -> *mut c_void {
    // SAFETY: the stand-in behind both versions never reads a handle.
    unsafe { f(s(i.id), s(i.name), h(i.settings), h(i.hotkey_data)) }
}

fn run_private(f: CreatePrivate, i: Input) -> *mut c_void {
    // SAFETY: as run_create.
    unsafe { f(s(i.id), s(i.name), h(i.settings)) }
}

fn run_canvas(f: CreateCanvas, i: Input) -> *mut c_void {
    // SAFETY: as run_create.
    unsafe {
        f(
            h(i.canvas),
            s(i.id),
            s(i.name),
            h(i.settings),
            h(i.hotkey_data),
        )
    }
}

fn run_private_canvas(f: CreatePrivateWithCanvas, i: Input) -> *mut c_void {
    // SAFETY: as run_create.
    unsafe { f(h(i.canvas), s(i.id), s(i.name), h(i.settings)) }
}

fn run_set_last_ver(f: CreateSetLastVer, i: Input) -> *mut c_void {
    // SAFETY: as run_create.
    unsafe {
        f(
            h(i.canvas),
            s(i.id),
            s(i.name),
            s(i.uuid),
            h(i.settings),
            h(i.hotkey_data),
            i.last_obs_ver,
            i.private,
        )
    }
}

fn check(input: Input) {
    for (name, original, ported) in pairs() {
        let expected = record(input, original);
        assert_eq!(expected.calls, 1, "{name}: {input:?}");
        assert_eq!(expected.result, input.result, "{name}: {input:?}");
        assert_eq!(record(input, ported), expected, "{name}: {input:?}");
    }
}

/// NULL and two distinct handle values; one more for the result.
const HANDLES: [usize; 3] = [0, 0x1000, 0xdead_0000];

#[test]
fn constructors_match_original_c_on_a_grid() {
    for canvas in HANDLES {
        for uuid in HANDLES {
            for hotkey_data in HANDLES {
                for settings in HANDLES {
                    for private in [false, true] {
                        for last_obs_ver in [0, LIBOBS_API_VER - 1, LIBOBS_API_VER, u32::MAX] {
                            for result in [0, 0x4242] {
                                check(Input {
                                    canvas,
                                    id: 0x10,
                                    name: 0x20,
                                    uuid,
                                    settings,
                                    hotkey_data,
                                    last_obs_ver,
                                    private,
                                    result,
                                });
                            }
                        }
                    }
                }
            }
        }
    }
    for id in HANDLES {
        for name in HANDLES {
            check(Input {
                canvas: 0x30,
                id,
                name,
                uuid: 0x40,
                settings: 0x50,
                hotkey_data: 0x60,
                last_obs_ver: 7,
                private: true,
                result: 0x70,
            });
        }
    }
}

/// The C constructors pass the header's `LIBOBS_API_VER`, the value the
/// Rust takes from `obs-config.h`.
#[test]
fn original_c_passes_the_same_api_version() {
    let input = Input {
        canvas: 0,
        id: 1,
        name: 2,
        uuid: 3,
        settings: 4,
        hotkey_data: 5,
        last_obs_ver: 6,
        private: true,
        result: 8,
    };
    for (name, original, _) in pairs().into_iter().take(4) {
        assert_eq!(
            record(input, original).last_obs_ver,
            LIBOBS_API_VER,
            "{name}"
        );
    }
}

/// A wrong mapping of any argument is caught: each mutant calls the real
/// adapter as `obs_source_create_set_last_ver()` or `obs_source_create()`
/// would, with one argument changed.
#[test]
fn rejects_mutants() {
    let input = Input {
        canvas: 0x100,
        id: 0x200,
        name: 0x300,
        uuid: 0x400,
        settings: 0x500,
        hotkey_data: 0x600,
        last_obs_ver: 9,
        private: true,
        result: 0x700,
    };
    let adapter: Entry = oracle_spc_adapter;
    let call = |i: Input, mutate: fn(&mut Input)| {
        let mut m = i;
        mutate(&mut m);
        // SAFETY: the stand-in never reads a handle.
        unsafe {
            adapter(
                s(m.id),
                s(m.name),
                s(m.uuid),
                h(m.settings),
                h(m.hotkey_data),
                m.private,
                m.last_obs_ver,
                h(m.canvas),
            )
        }
    };
    let expected = record(input, |i| {
        run_set_last_ver(oracle_obs_source_create_set_last_ver, i)
    });
    assert_eq!(record(input, |i| call(i, |_| {})), expected);
    let mutants: [fn(&mut Input); 8] = [
        |m| m.id = m.name,
        |m| m.name = 0,
        |m| m.uuid = 0,
        |m| m.settings = 0,
        |m| m.hotkey_data = 0,
        |m| m.private = !m.private,
        |m| m.last_obs_ver = LIBOBS_API_VER,
        |m| m.canvas = 0,
    ];
    for (n, mutant) in mutants.into_iter().enumerate() {
        assert_ne!(record(input, |i| call(i, mutant)), expected, "mutant {n}");
    }
    // obs_source_create() passing the caller's hotkeys as uuid, or a stale
    // version, or being private.
    let public = record(input, |i| run_create(oracle_obs_source_create, i));
    let create_mutants: [fn(&mut Input); 3] = [
        |m| m.uuid = m.hotkey_data,
        |m| m.last_obs_ver = LIBOBS_API_VER - 1,
        |m| m.private = true,
    ];
    for (n, mutant) in create_mutants.into_iter().enumerate() {
        let mutated = record(input, |i| {
            let mut m = i;
            m.uuid = 0;
            m.canvas = 0;
            m.private = false;
            m.last_obs_ver = LIBOBS_API_VER;
            mutant(&mut m);
            // SAFETY: the stand-in never reads a handle.
            unsafe {
                adapter(
                    s(m.id),
                    s(m.name),
                    s(m.uuid),
                    h(m.settings),
                    h(m.hotkey_data),
                    m.private,
                    m.last_obs_ver,
                    h(m.canvas),
                )
            }
        });
        assert_ne!(mutated, public, "create mutant {n}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn arbitrary_handles_match_c(
        canvas in any::<usize>(), id in any::<usize>(), name in any::<usize>(),
        uuid in any::<usize>(), settings in any::<usize>(), hotkey_data in any::<usize>(),
        last_obs_ver in any::<u32>(), private in any::<bool>(), result in any::<usize>(),
    ) {
        check(Input { canvas, id, name, uuid, settings, hotkey_data, last_obs_ver, private, result });
    }
}
