//! Tier 3: the original C `obs_source_create_internal()` (through its
//! wrapper) against the Rust export, on a noise-filled real-header source
//! and registered type in a noise-filled stand-in core, with every callee
//! recorded by the oracle's stand-ins: the log of every call, the result
//! and every byte of the new source and the registered type, each pointer
//! into the fixture compared as a fixed number.
use core::ffi::{CStr, c_char, c_int, c_long, c_void};
use obs_source::ffi::source_create_internal::obs_source_create_internal_entry;
use obs_source::source_create_internal::{
    OBS_SOURCE_REQUIRES_CANVAS, OBS_SOURCE_TYPE_FILTER, SourceCreateInternal, create,
};
use proptest::prelude::*;
use std::cell::Cell;

type EntryFn = unsafe extern "C" fn(
    *const c_char,
    *const c_char,
    *const c_char,
    *mut c_void,
    *mut c_void,
    bool,
    u32,
    *mut c_void,
) -> *mut c_void;

/// `struct sci_case` of the oracle.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Case {
    noise: u8,
    known: bool,
    info_type: u32,
    output_flags: u32,
    /// Bit 0 `get_defaults`, bit 1 `get_defaults2`.
    defaults: u32,
    has_create: bool,
    create_data: bool,
    create_flags: u32,
    create_default_flags: u32,
    context_ok: bool,
    init_ok: bool,
    private: bool,
    last_obs_ver: u32,
    /// NULL (0), the main canvas (1) or another one (2).
    canvas: c_int,
    main_null: bool,
    /// The stand-in call (from 0) after which the main canvas, the output
    /// flags and the type's create change, or -1.
    clobber_at: c_long,
    clobber_main: c_int,
    clobber_output_flags: u32,
    clobber_create: bool,
}

unsafe extern "C" {
    fn oracle_sci_source_size() -> usize;
    fn oracle_sci_info_size() -> usize;
    fn oracle_sci_run(
        entry: Option<EntryFn>,
        case: *const Case,
        log: *mut c_char,
        log_size: usize,
        result: *mut c_char,
        result_size: usize,
        source_bytes: *mut u8,
        source_size: usize,
        info_bytes: *mut u8,
        info_size: usize,
    ) -> bool;
}

/// `OBS_SOURCE_TYPE_INPUT`.
const INPUT: u32 = 0;
/// `OBS_SOURCE_TYPE_SCENE`.
const SCENE: u32 = 3;
/// `OBS_SOURCE_VIDEO`.
const VIDEO: u32 = 1;
const CANVAS: u32 = OBS_SOURCE_REQUIRES_CANVAS;

fn case() -> Case {
    Case {
        noise: 0xa5,
        known: true,
        info_type: INPUT,
        output_flags: VIDEO,
        defaults: 3,
        has_create: true,
        create_data: true,
        create_flags: 0,
        create_default_flags: 0,
        context_ok: true,
        init_ok: true,
        private: false,
        last_obs_ver: 0x1e00_0000,
        canvas: 0,
        main_null: false,
        clobber_at: -1,
        clobber_main: 1,
        clobber_output_flags: 0,
        clobber_create: false,
    }
}

/// What one call left: the log, the result and the normalized bytes of
/// the source and the registered type.
type Outcome = (String, String, Vec<u8>, Vec<u8>);

/// One call; `None` runs the original C.
fn run(case: &Case, entry: Option<EntryFn>) -> Outcome {
    // SAFETY: plain size queries.
    let (source_size, info_size) = unsafe { (oracle_sci_source_size(), oracle_sci_info_size()) };
    let mut source = vec![0u8; source_size];
    let mut info = vec![0u8; info_size];
    let mut log = vec![0 as c_char; 2048];
    let mut result = vec![0 as c_char; 16];
    // SAFETY: the oracle builds and frees its own fixture and writes within
    // the sizes given.
    let ok = unsafe {
        oracle_sci_run(
            entry,
            case,
            log.as_mut_ptr(),
            log.len(),
            result.as_mut_ptr(),
            result.len(),
            source.as_mut_ptr(),
            source_size,
            info.as_mut_ptr(),
            info_size,
        )
    };
    assert!(ok, "the oracle's buffers fit {case:?}");
    // SAFETY: the oracle wrote NUL-terminated strings.
    let text = |buffer: &[c_char]| {
        unsafe { CStr::from_ptr(buffer.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    };
    (text(&log), text(&result), source, info)
}

fn check(case: &Case) -> Outcome {
    let c = run(case, None);
    let rust = run(case, Some(obs_source_create_internal_entry));
    assert_eq!(c.0, rust.0, "log {case:?}");
    assert_eq!(c.1, rust.1, "result {case:?}");
    assert!(c.2 == rust.2, "source bytes {case:?}");
    assert!(c.3 == rust.3, "type bytes {case:?}");
    c
}

#[test]
fn the_c_order_is_pinned() {
    let (log, result, _, _) = check(&case());
    assert_eq!(result, "source");
    assert_eq!(
        log,
        "A(source_size);G(id);\
         C(source,settings,name);c(uuid,hotkeys);p;\
         M(unversioned_id);Gd(context_settings);Gd2(type_data,context_settings);\
         I(source);H(source);K(context_settings,source);e0;\
         B400:%ssource '%s' (%s) created|''|name|id;\
         F(source);S(source);source_create/null;"
    );

    let mut unknown = case();
    unknown.known = false;
    let (log, result, _, _) = check(&unknown);
    assert_eq!(result, "source");
    assert_eq!(
        log,
        "A(source_size);G(id);B100:Source ID '%s' not found|id;D(id);D(dup0);\
         C(source,settings,name);c(uuid,hotkeys);p;I(source);H(source);\
         B100:Failed to create source '%s'!|name;\
         B400:%ssource '%s' (%s) created|''|name|id;\
         F(source);S(source);source_create/null;"
    );

    let mut scene = case();
    scene.info_type = SCENE;
    scene.output_flags = CANVAS;
    let (log, _, _, _) = check(&scene);
    assert!(log.contains(
        "I(source);B200:Attempted to add Scene without specifying a canvas! \
         Using default canvas instead.;H(source);"
    ));
    assert!(log.ends_with(
        "F(source,main);Sc(source,main);source_create_canvas/null;S(source);source_create/null;"
    ));

    let mut failed = case();
    failed.init_ok = false;
    let (log, result, _, _) = check(&failed);
    assert_eq!(result, "null");
    assert!(log.ends_with("I(source);B100:obs_source_create failed;X(source);"));
}

#[test]
fn grid_matches_c() {
    let mut cases = 0u32;
    for known in [false, true] {
        for info_type in [INPUT, OBS_SOURCE_TYPE_FILTER, SCENE] {
            for output_flags in [VIDEO, CANVAS] {
                for defaults in [0, 1, 2, 3] {
                    for (has_create, create_data) in [(false, false), (true, false), (true, true)] {
                        for private in [false, true] {
                            for canvas in [0, 1, 2] {
                                let mut c = case();
                                c.noise = (cases as u8).wrapping_mul(37);
                                c.known = known;
                                c.info_type = info_type;
                                c.output_flags = output_flags;
                                c.defaults = defaults;
                                c.has_create = has_create;
                                c.create_data = create_data;
                                c.private = private;
                                c.canvas = canvas;
                                check(&c);
                                cases += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 2 * 3 * 2 * 4 * 3 * 2 * 3);
}

#[test]
fn each_failure_point_matches_c() {
    for known in [false, true] {
        for (context_ok, init_ok) in [(false, true), (false, false), (true, false)] {
            for private in [false, true] {
                let mut c = case();
                c.known = known;
                c.context_ok = context_ok;
                c.init_ok = init_ok;
                c.private = private;
                c.canvas = 2;
                let (log, result, _, _) = check(&c);
                assert_eq!(result, "null");
                assert!(log.ends_with("B100:obs_source_create failed;X(source);"));
            }
        }
    }
}

#[test]
fn flags_set_by_create_match_c() {
    for create_flags in [0, 1, 0x8000_0000] {
        for create_default_flags in [0, 2, 0x8000_0000] {
            let mut c = case();
            c.create_flags = create_flags;
            c.create_default_flags = create_default_flags;
            check(&c);
        }
    }
}

#[test]
fn every_clobber_reaches_the_c() {
    // Each stand-in call of a canvas scene with every callback, clobbering
    // the main canvas, the output flags and create.
    let mut base = case();
    base.info_type = SCENE;
    base.output_flags = CANVAS;
    base.create_data = false;
    let calls = check(&base).0.matches(';').count();
    for at in 0..calls as c_long {
        for clobber_main in [0, 1, 2] {
            for clobber_output_flags in [VIDEO, CANVAS] {
                for clobber_create in [false, true] {
                    for canvas in [0, 2] {
                        let mut c = base;
                        c.canvas = canvas;
                        c.clobber_at = at;
                        c.clobber_main = clobber_main;
                        c.clobber_output_flags = clobber_output_flags;
                        c.clobber_create = clobber_create;
                        check(&c);
                    }
                }
            }
        }
    }
    // The main canvas changed after the fallback (the audio hotkeys, call
    // 8, come right after it): the source keeps the old one and is not
    // announced globally.
    let mut moved = base;
    moved.create_data = true;
    moved.clobber_at = 8;
    moved.clobber_main = 2;
    moved.clobber_output_flags = CANVAS;
    moved.clobber_create = true;
    let (log, _, _, _) = check(&moved);
    assert!(log.contains("F(source,main);Sc(source,main);"), "{log}");
    assert!(!log.contains("source_create/null"), "{log}");
}

// ---------------------------------------------------------------------------
// Mutants: the core over the real adapters, with one host answer changed.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mutant {
    /// A filter not made private.
    FilterPublic,
    /// create's presence read once.
    CreateReadOnce,
    /// The main canvas read once, for both the fallback and the signal.
    MainCanvasOnce,
    /// The flags create changed kept.
    FlagsKept,
    /// audio_is_duplicated not cleared.
    NoDuplicateClear,
    /// No owner for a known type.
    NoOwner,
    /// No fallback warning.
    NoCanvasWarning,
    /// The source not destroyed on failure.
    NoDestroy,
}

thread_local! {
    static MUTANT: Cell<Option<Mutant>> = const { Cell::new(None) };
}

unsafe extern "C" {
    fn obs_source_create_internal_alloc() -> *mut c_void;
    fn obs_source_create_internal_find_info(id: *const c_char) -> *const c_void;
    fn obs_source_create_internal_log_not_found(id: *const c_char);
    fn obs_source_create_internal_set_unknown_id(source: *mut c_void, id: *const c_char);
    fn obs_source_create_internal_set_owns_info_id(source: *mut c_void);
    fn obs_source_create_internal_set_unknown_unversioned_id(source: *mut c_void);
    fn obs_source_create_internal_copy_info(source: *mut c_void, info: *const c_void);
    fn obs_source_create_internal_info_type(info: *const c_void) -> u32;
    fn obs_source_create_internal_set_mute_unmute_key(source: *mut c_void);
    fn obs_source_create_internal_set_monitor_on_off_key(source: *mut c_void);
    fn obs_source_create_internal_set_push_to_mute_key(source: *mut c_void);
    fn obs_source_create_internal_set_push_to_talk_key(source: *mut c_void);
    fn obs_source_create_internal_set_last_obs_ver(source: *mut c_void, last_obs_ver: u32);
    fn obs_source_create_internal_init_context(
        source: *mut c_void,
        settings: *mut c_void,
        name: *const c_char,
        uuid: *const c_char,
        hotkey_data: *mut c_void,
        private: bool,
    ) -> bool;
    fn obs_source_create_internal_set_owner(source: *mut c_void, info: *const c_void);
    fn obs_source_create_internal_has_get_defaults(info: *const c_void) -> bool;
    fn obs_source_create_internal_get_defaults(source: *mut c_void, info: *const c_void);
    fn obs_source_create_internal_has_get_defaults2(info: *const c_void) -> bool;
    fn obs_source_create_internal_get_defaults2(source: *mut c_void, info: *const c_void);
    fn obs_source_create_internal_call_init(source: *mut c_void) -> bool;
    fn obs_source_create_internal_output_flags(source: *const c_void) -> u32;
    fn obs_source_create_internal_log_no_canvas();
    fn obs_source_create_internal_main_canvas() -> *mut c_void;
    fn obs_source_create_internal_init_audio_hotkeys(source: *mut c_void);
    fn obs_source_create_internal_set_flags_to_default(source: *mut c_void);
    fn obs_source_create_internal_set_enabled(source: *mut c_void);
    fn obs_source_create_internal_has_create(info: *const c_void) -> bool;
    fn obs_source_create_internal_create(source: *mut c_void, info: *const c_void);
    fn obs_source_create_internal_has_data(source: *const c_void) -> bool;
    fn obs_source_create_internal_log_create_failed(name: *const c_char);
    fn obs_source_create_internal_log_created(
        private: bool,
        name: *const c_char,
        id: *const c_char,
    );
    fn obs_source_create_internal_flags_changed(source: *const c_void) -> bool;
    fn obs_source_create_internal_clear_audio_is_duplicated(source: *mut c_void);
    fn obs_source_create_internal_call_finalize(source: *mut c_void, canvas: *mut c_void);
    fn obs_source_create_internal_signal_create_canvas(source: *mut c_void, canvas: *mut c_void);
    fn obs_source_create_internal_signal_create(source: *mut c_void);
    fn obs_source_create_internal_log_failed();
    fn obs_source_create_internal_destroy(source: *mut c_void);
}

/// A canvas, by address.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Canvas(*mut c_void);

/// The real adapters over the oracle's live fixture, with the chosen
/// mutant's answer.
struct Host {
    id: *const c_char,
    name: *const c_char,
    uuid: *const c_char,
    settings: *mut c_void,
    hotkey_data: *mut c_void,
    last_obs_ver: u32,
    source: *mut c_void,
    info: *const c_void,
    mutant: Option<Mutant>,
    create_seen: Option<bool>,
    main_seen: Option<Option<Canvas>>,
}

impl Host {
    fn is(&self, mutant: Mutant) -> bool {
        self.mutant == Some(mutant)
    }
}

// SAFETY (every adapter call below): the oracle's live fixture, as the
// production shim passes it.
impl SourceCreateInternal for Host {
    type Canvas = Canvas;

    fn alloc(&mut self) {
        self.source = unsafe { obs_source_create_internal_alloc() };
    }
    fn find_info(&mut self) -> bool {
        self.info = unsafe { obs_source_create_internal_find_info(self.id) };
        !self.info.is_null()
    }
    fn log_not_found(&mut self) {
        unsafe { obs_source_create_internal_log_not_found(self.id) }
    }
    fn set_unknown_id(&mut self) {
        unsafe { obs_source_create_internal_set_unknown_id(self.source, self.id) }
    }
    fn set_owns_info_id(&mut self) {
        unsafe { obs_source_create_internal_set_owns_info_id(self.source) }
    }
    fn set_unknown_unversioned_id(&mut self) {
        unsafe { obs_source_create_internal_set_unknown_unversioned_id(self.source) }
    }
    fn copy_info(&mut self) {
        unsafe { obs_source_create_internal_copy_info(self.source, self.info) }
    }
    fn info_type(&mut self) -> u32 {
        let info_type = unsafe { obs_source_create_internal_info_type(self.info) };
        if self.is(Mutant::FilterPublic) && info_type == OBS_SOURCE_TYPE_FILTER {
            INPUT
        } else {
            info_type
        }
    }
    fn set_mute_unmute_key(&mut self) {
        unsafe { obs_source_create_internal_set_mute_unmute_key(self.source) }
    }
    fn set_monitor_on_off_key(&mut self) {
        unsafe { obs_source_create_internal_set_monitor_on_off_key(self.source) }
    }
    fn set_push_to_mute_key(&mut self) {
        unsafe { obs_source_create_internal_set_push_to_mute_key(self.source) }
    }
    fn set_push_to_talk_key(&mut self) {
        unsafe { obs_source_create_internal_set_push_to_talk_key(self.source) }
    }
    fn set_last_obs_ver(&mut self) {
        unsafe { obs_source_create_internal_set_last_obs_ver(self.source, self.last_obs_ver) }
    }
    fn init_context(&mut self, private: bool) -> bool {
        unsafe {
            obs_source_create_internal_init_context(
                self.source,
                self.settings,
                self.name,
                self.uuid,
                self.hotkey_data,
                private,
            )
        }
    }
    fn set_owner(&mut self) {
        if !self.is(Mutant::NoOwner) {
            unsafe { obs_source_create_internal_set_owner(self.source, self.info) }
        }
    }
    fn has_get_defaults(&mut self) -> bool {
        unsafe { obs_source_create_internal_has_get_defaults(self.info) }
    }
    fn get_defaults(&mut self) {
        unsafe { obs_source_create_internal_get_defaults(self.source, self.info) }
    }
    fn has_get_defaults2(&mut self) -> bool {
        unsafe { obs_source_create_internal_has_get_defaults2(self.info) }
    }
    fn get_defaults2(&mut self) {
        unsafe { obs_source_create_internal_get_defaults2(self.source, self.info) }
    }
    fn init(&mut self) -> bool {
        unsafe { obs_source_create_internal_call_init(self.source) }
    }
    fn output_flags(&mut self) -> u32 {
        unsafe { obs_source_create_internal_output_flags(self.source) }
    }
    fn log_no_canvas(&mut self) {
        if !self.is(Mutant::NoCanvasWarning) {
            unsafe { obs_source_create_internal_log_no_canvas() }
        }
    }
    fn main_canvas(&mut self) -> Option<Canvas> {
        if self.is(Mutant::MainCanvasOnce)
            && let Some(seen) = self.main_seen
        {
            return seen;
        }
        let raw = unsafe { obs_source_create_internal_main_canvas() };
        let main = (!raw.is_null()).then_some(Canvas(raw));
        self.main_seen = Some(main);
        main
    }
    fn init_audio_hotkeys(&mut self) {
        unsafe { obs_source_create_internal_init_audio_hotkeys(self.source) }
    }
    fn set_flags_to_default(&mut self) {
        unsafe { obs_source_create_internal_set_flags_to_default(self.source) }
    }
    fn set_enabled(&mut self) {
        unsafe { obs_source_create_internal_set_enabled(self.source) }
    }
    fn has_create(&mut self) -> bool {
        if self.is(Mutant::CreateReadOnce)
            && let Some(seen) = self.create_seen
        {
            return seen;
        }
        let has = unsafe { obs_source_create_internal_has_create(self.info) };
        self.create_seen = Some(has);
        has
    }
    fn call_create(&mut self) {
        unsafe { obs_source_create_internal_create(self.source, self.info) }
    }
    fn has_data(&mut self) -> bool {
        unsafe { obs_source_create_internal_has_data(self.source) }
    }
    fn log_create_failed(&mut self) {
        unsafe { obs_source_create_internal_log_create_failed(self.name) }
    }
    fn log_created(&mut self, private: bool) {
        unsafe { obs_source_create_internal_log_created(private, self.name, self.id) }
    }
    fn flags_changed(&mut self) -> bool {
        !self.is(Mutant::FlagsKept)
            && unsafe { obs_source_create_internal_flags_changed(self.source) }
    }
    fn clear_audio_is_duplicated(&mut self) {
        if !self.is(Mutant::NoDuplicateClear) {
            unsafe { obs_source_create_internal_clear_audio_is_duplicated(self.source) }
        }
    }
    fn finalize(&mut self, canvas: Option<Canvas>) {
        let raw = canvas.map_or(core::ptr::null_mut(), |canvas| canvas.0);
        unsafe { obs_source_create_internal_call_finalize(self.source, raw) }
    }
    fn signal_create_canvas(&mut self, canvas: Canvas) {
        unsafe { obs_source_create_internal_signal_create_canvas(self.source, canvas.0) }
    }
    fn signal_create(&mut self) {
        unsafe { obs_source_create_internal_signal_create(self.source) }
    }
    fn log_failed(&mut self) {
        unsafe { obs_source_create_internal_log_failed() }
    }
    fn destroy(&mut self) {
        if !self.is(Mutant::NoDestroy) {
            unsafe { obs_source_create_internal_destroy(self.source) }
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn host_run_fn(
    id: *const c_char,
    name: *const c_char,
    uuid: *const c_char,
    settings: *mut c_void,
    hotkey_data: *mut c_void,
    private: bool,
    last_obs_ver: u32,
    canvas: *mut c_void,
) -> *mut c_void {
    let mut host = Host {
        id,
        name,
        uuid,
        settings,
        hotkey_data,
        last_obs_ver,
        source: core::ptr::null_mut(),
        info: core::ptr::null(),
        mutant: MUTANT.get(),
        create_seen: None,
        main_seen: None,
    };
    let canvas = (!canvas.is_null()).then_some(Canvas(canvas));
    if create(&mut host, private, canvas) {
        host.source
    } else {
        core::ptr::null_mut()
    }
}

fn host_run(case: &Case, mutant: Option<Mutant>) -> Outcome {
    MUTANT.set(mutant);
    let out = run(case, Some(host_run_fn));
    MUTANT.set(None);
    out
}

#[test]
fn the_comparison_rejects_mutants() {
    let mut filter = case();
    filter.info_type = OBS_SOURCE_TYPE_FILTER;
    // create clears the type's create and returns no data: the second
    // read finds none and nothing is logged.
    let mut create_once = case();
    create_once.create_data = false;
    create_once.clobber_at = 8;
    create_once.clobber_create = false;
    create_once.clobber_output_flags = VIDEO;
    // The main canvas moves after the fallback (at the audio hotkeys).
    let mut main_once = case();
    main_once.output_flags = CANVAS;
    main_once.clobber_at = 8;
    main_once.clobber_main = 2;
    main_once.clobber_output_flags = CANVAS;
    main_once.clobber_create = true;
    let plain = case();
    let mut changed_flags = case();
    changed_flags.create_flags = 1;
    let mut scene = case();
    scene.output_flags = CANVAS;
    let mut failed = case();
    failed.init_ok = false;
    for (mutant, c) in [
        (Mutant::FilterPublic, filter),
        (Mutant::CreateReadOnce, create_once),
        (Mutant::MainCanvasOnce, main_once),
        (Mutant::FlagsKept, changed_flags),
        (Mutant::NoDuplicateClear, plain),
        (Mutant::NoOwner, plain),
        (Mutant::NoCanvasWarning, scene),
        (Mutant::NoDestroy, failed),
    ] {
        // The unchanged core over the same host matches the C...
        assert_eq!(run(&c, None), host_run(&c, None), "{mutant:?}");
        // ...and the mutant does not.
        assert_ne!(run(&c, None), host_run(&c, Some(mutant)), "{mutant:?}");
    }
}

proptest! {
    #[test]
    fn random_cases_match_c(
        noise in any::<u8>(),
        known in any::<bool>(),
        info_type in prop_oneof![Just(INPUT), Just(OBS_SOURCE_TYPE_FILTER), Just(SCENE), any::<u32>()],
        output_flags in any::<u32>(),
        defaults in 0u32..4,
        has_create in any::<bool>(),
        create_data in any::<bool>(),
        create_flags in prop_oneof![Just(0u32), any::<u32>()],
        create_default_flags in prop_oneof![Just(0u32), any::<u32>()],
        context_ok in any::<bool>(),
        init_ok in any::<bool>(),
        private in any::<bool>(),
        last_obs_ver in any::<u32>(),
        canvas in 0..3,
        main_null in any::<bool>(),
        clobber_at in -1i64..24,
        clobber_main in 0..3,
        clobber_output_flags in any::<u32>(),
        clobber_create in any::<bool>(),
    ) {
        let c = Case {
            noise,
            known,
            info_type,
            output_flags,
            defaults,
            has_create,
            create_data,
            create_flags,
            create_default_flags,
            context_ok,
            init_ok,
            private,
            last_obs_ver,
            canvas,
            main_null,
            clobber_at: clobber_at as c_long,
            clobber_main,
            clobber_output_flags,
            clobber_create,
        };
        let c_side = run(&c, None);
        let rust = run(&c, Some(obs_source_create_internal_entry));
        prop_assert_eq!(&c_side.0, &rust.0);
        prop_assert_eq!(&c_side.1, &rust.1);
        prop_assert!(c_side.2 == rust.2);
        prop_assert!(c_side.3 == rust.3);
    }
}
