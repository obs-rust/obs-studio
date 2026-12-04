//! Tier 3: the original C `obs_source_init_finalize()` (through its
//! wrapper) against the Rust export, on a noise-filled real-header source
//! in a noise-filled stand-in core, with the mutex lock and unlock,
//! `obs_canvas_insert_source()`, `obs_canvas_get_weak_canvas()` and the
//! name and UUID inserts recorded by the oracle's stand-ins: the log of
//! every call and every byte of the new source, the old list head and the
//! core data, each pointer to a fixture object compared as a fixed number.
use core::ffi::{CStr, c_char, c_long, c_void};
use obs_source::ffi::source_init_finalize::obs_source_create_internal_finalize;
use obs_source::source_init_finalize::{
    OBS_SOURCE_AUDIO, OBS_SOURCE_REQUIRES_CANVAS, SourceInitFinalize, finalize,
};
use proptest::prelude::*;
use std::cell::Cell;

type FinalizeFn = unsafe extern "C" fn(*mut c_void, *mut c_void);

unsafe extern "C" {
    fn oracle_sif_source_size() -> usize;
    fn oracle_sif_data_size() -> usize;
    fn oracle_sif_run(
        finalize_fn: Option<FinalizeFn>,
        noise: u8,
        output_flags: u32,
        private: bool,
        with_head: bool,
        with_canvas: bool,
        clobber_at: c_long,
        clobber_flags: u32,
        clobber_private: bool,
        clobber_head: bool,
        log: *mut c_char,
        log_size: usize,
        source_bytes: *mut u8,
        head_bytes: *mut u8,
        source_size: usize,
        data_bytes: *mut u8,
        data_size: usize,
    ) -> bool;
    fn obs_source_init_finalize_output_flags(source: *const c_void) -> u32;
    fn obs_source_init_finalize_lock_audio_sources();
    fn obs_source_init_finalize_set_next_to_first(source: *mut c_void);
    fn obs_source_init_finalize_set_prev_next_to_head(source: *mut c_void);
    fn obs_source_init_finalize_has_first() -> bool;
    fn obs_source_init_finalize_link_first_back(source: *mut c_void);
    fn obs_source_init_finalize_set_first(source: *mut c_void);
    fn obs_source_init_finalize_unlock_audio_sources();
    fn obs_source_init_finalize_is_private(source: *const c_void) -> bool;
    fn obs_source_init_finalize_canvas_insert(source: *mut c_void, canvas: *mut c_void);
    fn obs_source_init_finalize_insert_name(source: *mut c_void);
    fn obs_source_init_finalize_set_weak_canvas(source: *mut c_void, canvas: *mut c_void);
    fn obs_source_init_finalize_insert_uuid(source: *mut c_void);
}

/// `OBS_SOURCE_VIDEO`.
const VIDEO: u32 = 1;
const AUDIO: u32 = OBS_SOURCE_AUDIO;
const CANVAS: u32 = OBS_SOURCE_REQUIRES_CANVAS;

#[derive(Clone, Copy, Debug)]
struct Case {
    noise: u8,
    flags: u32,
    private: bool,
    with_head: bool,
    with_canvas: bool,
    /// The stand-in call (from 0) after which the source and list change,
    /// or -1.
    clobber_at: c_long,
    clobber_flags: u32,
    clobber_private: bool,
    clobber_head: bool,
}

fn case(flags: u32, private: bool, with_head: bool) -> Case {
    Case {
        noise: 0xa5,
        flags,
        private,
        with_head,
        with_canvas: flags & CANVAS != 0,
        clobber_at: -1,
        clobber_flags: 0,
        clobber_private: false,
        clobber_head: false,
    }
}

/// What one call left: the log and the normalized bytes of the source, the
/// old head and the core data.
type Outcome = (String, Vec<u8>, Vec<u8>, Vec<u8>);

/// One call; `None` runs the original C.
fn run(case: &Case, finalize_fn: Option<FinalizeFn>) -> Outcome {
    // SAFETY: plain size queries.
    let (source_size, data_size) = unsafe { (oracle_sif_source_size(), oracle_sif_data_size()) };
    let mut source = vec![0u8; source_size];
    let mut head = vec![0u8; source_size];
    let mut data = vec![0u8; data_size];
    let mut log = vec![0 as c_char; 1024];
    // SAFETY: the oracle builds and frees its own fixture and writes within
    // the sizes given.
    let ok = unsafe {
        oracle_sif_run(
            finalize_fn,
            case.noise,
            case.flags,
            case.private,
            case.with_head,
            case.with_canvas,
            case.clobber_at,
            case.clobber_flags,
            case.clobber_private,
            case.clobber_head,
            log.as_mut_ptr(),
            log.len(),
            source.as_mut_ptr(),
            head.as_mut_ptr(),
            source_size,
            data.as_mut_ptr(),
            data_size,
        )
    };
    assert!(ok, "the oracle's buffers fit {case:?}");
    // SAFETY: the oracle wrote a NUL-terminated log.
    let log = unsafe { CStr::from_ptr(log.as_ptr()) }
        .to_string_lossy()
        .into_owned();
    (log, source, head, data)
}

fn check(case: &Case) -> Outcome {
    let c = run(case, None);
    let rust = run(case, Some(obs_source_create_internal_finalize));
    assert_eq!(c.0, rust.0, "log {case:?}");
    assert!(c.1 == rust.1, "source bytes {case:?}");
    assert!(c.2 == rust.2, "old head bytes {case:?}");
    assert!(c.3 == rust.3, "core data bytes {case:?}");
    c
}

const LOCKED: &str = "L(audio_sources_mutex);U(audio_sources_mutex);";
const NAME: &str = "Hn(source,sources_mutex,public_sources);";
const UUID: &str = "Hu(source,sources_mutex,sources);";

#[test]
fn the_c_order_is_pinned() {
    assert_eq!(check(&case(VIDEO, false, false)).0, format!("{NAME}{UUID}"));
    assert_eq!(
        check(&case(AUDIO, false, true)).0,
        format!("{LOCKED}{NAME}{UUID}")
    );
    assert_eq!(
        check(&case(AUDIO | CANVAS, false, false)).0,
        format!("{LOCKED}N(canvas,source);{UUID}")
    );
    assert_eq!(
        check(&case(CANVAS, true, false)).0,
        format!("W(canvas);{UUID}")
    );
    assert_eq!(check(&case(VIDEO, true, true)).0, UUID);
}

#[test]
fn every_single_flag_matches_c() {
    for bit in 0..32 {
        for private in [false, true] {
            for with_head in [false, true] {
                let mut c = case(1 << bit, private, with_head);
                c.with_canvas = true;
                check(&c);
                c.with_canvas = false;
                check(&c);
            }
        }
    }
}

#[test]
fn grid_matches_c() {
    let flag_sets = [
        0,
        VIDEO,
        AUDIO,
        CANVAS,
        AUDIO | CANVAS,
        u32::MAX,
        !(AUDIO | CANVAS),
    ];
    // None, after the lock, after the unlock, after the first and second
    // insert.
    let clobbers = [-1, 0, 1, 2, 3];
    let mut cases = 0u32;
    for (i, &flags) in flag_sets.iter().enumerate() {
        for private in [false, true] {
            for with_head in [false, true] {
                for with_canvas in [false, true] {
                    for &clobber_at in &clobbers {
                        for clobber_head in [false, true] {
                            let c = Case {
                                noise: (cases as u8).wrapping_mul(37),
                                flags,
                                private,
                                with_head,
                                with_canvas,
                                clobber_at,
                                clobber_flags: flag_sets[(i + 3) % flag_sets.len()],
                                clobber_private: !private,
                                clobber_head,
                            };
                            check(&c);
                            cases += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 7 * 2 * 2 * 2 * 5 * 2);
}

#[test]
fn every_clobber_reaches_the_c() {
    // Changed after the lock: the head, the privacy and the canvas flag are
    // read after it.
    let mut c = case(AUDIO, false, false);
    c.with_canvas = true;
    c.clobber_at = 0;
    c.clobber_flags = AUDIO | CANVAS;
    c.clobber_private = true;
    c.clobber_head = true;
    let (log, _, head, _) = check(&c);
    assert_eq!(
        log,
        format!("L(audio_sources_mutex);!;U(audio_sources_mutex);W(canvas);{UUID}")
    );
    // The old head the clobber put in was linked back.
    let plain = run(&case(AUDIO, false, false), None);
    assert!(head != plain.2);
}

// ---------------------------------------------------------------------------
// Mutants: the core over the real adapters, with one step changed.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mutant {
    /// No audio_sources_mutex.
    NoLock,
    /// Unlocked before the list is linked.
    UnlockFirst,
    /// The old head not linked back.
    NoLinkBack,
    /// The list head not moved to the new source.
    NoNewHead,
    /// The flags read once for both tests.
    FlagsOnce,
    /// The privacy read before the audio list.
    EarlyPrivate,
    /// A public canvas source put in the name list.
    NameForCanvas,
    /// No weak canvas for a private one.
    NoWeakCanvas,
    /// The UUID insert first.
    UuidFirst,
}

thread_local! {
    static MUTANT: Cell<Option<Mutant>> = const { Cell::new(None) };
}

/// The real adapters over the oracle's live fixture.
struct Host {
    source: *mut c_void,
    canvas: *mut c_void,
}

// SAFETY (every adapter call below): the oracle's live fixture.
impl SourceInitFinalize for Host {
    fn output_flags(&mut self) -> u32 {
        unsafe { obs_source_init_finalize_output_flags(self.source) }
    }
    fn lock_audio_sources(&mut self) {
        unsafe { obs_source_init_finalize_lock_audio_sources() }
    }
    fn set_next_to_first(&mut self) {
        unsafe { obs_source_init_finalize_set_next_to_first(self.source) }
    }
    fn set_prev_next_to_head(&mut self) {
        unsafe { obs_source_init_finalize_set_prev_next_to_head(self.source) }
    }
    fn has_first(&mut self) -> bool {
        unsafe { obs_source_init_finalize_has_first() }
    }
    fn link_first_back(&mut self) {
        unsafe { obs_source_init_finalize_link_first_back(self.source) }
    }
    fn set_first(&mut self) {
        unsafe { obs_source_init_finalize_set_first(self.source) }
    }
    fn unlock_audio_sources(&mut self) {
        unsafe { obs_source_init_finalize_unlock_audio_sources() }
    }
    fn is_private(&mut self) -> bool {
        unsafe { obs_source_init_finalize_is_private(self.source) }
    }
    fn canvas_insert(&mut self) {
        unsafe { obs_source_init_finalize_canvas_insert(self.source, self.canvas) }
    }
    fn insert_name(&mut self) {
        unsafe { obs_source_init_finalize_insert_name(self.source) }
    }
    fn set_weak_canvas(&mut self) {
        unsafe { obs_source_init_finalize_set_weak_canvas(self.source, self.canvas) }
    }
    fn insert_uuid(&mut self) {
        unsafe { obs_source_init_finalize_insert_uuid(self.source) }
    }
}

/// The core's steps with one changed.
fn mutant_finalize(host: &mut Host, mutant: Mutant) {
    let early_private = (mutant == Mutant::EarlyPrivate).then(|| host.is_private());
    if mutant == Mutant::UuidFirst {
        host.insert_uuid();
    }
    let flags = host.output_flags();
    if flags & AUDIO != 0 {
        if mutant != Mutant::NoLock {
            host.lock_audio_sources();
        }
        if mutant == Mutant::UnlockFirst {
            host.unlock_audio_sources();
        }
        host.set_next_to_first();
        host.set_prev_next_to_head();
        if host.has_first() && mutant != Mutant::NoLinkBack {
            host.link_first_back();
        }
        if mutant != Mutant::NoNewHead {
            host.set_first();
        }
        if mutant != Mutant::NoLock && mutant != Mutant::UnlockFirst {
            host.unlock_audio_sources();
        }
    }
    let private = early_private.unwrap_or_else(|| host.is_private());
    let requires_canvas = |host: &mut Host| {
        let flags = if mutant == Mutant::FlagsOnce {
            flags
        } else {
            host.output_flags()
        };
        flags & CANVAS != 0
    };
    if !private {
        if requires_canvas(host) && mutant != Mutant::NameForCanvas {
            host.canvas_insert();
        } else {
            host.insert_name();
        }
    } else if requires_canvas(host) && mutant != Mutant::NoWeakCanvas {
        host.set_weak_canvas();
    }
    if mutant != Mutant::UuidFirst {
        host.insert_uuid();
    }
}

unsafe extern "C" fn mutant_run_fn(source: *mut c_void, canvas: *mut c_void) {
    let mutant = MUTANT.get().expect("a mutant is chosen");
    mutant_finalize(&mut Host { source, canvas }, mutant);
}

/// The unchanged core over the same adapters, as the mutants run.
unsafe extern "C" fn core_run_fn(source: *mut c_void, canvas: *mut c_void) {
    finalize(&mut Host { source, canvas });
}

fn mutant_run(case: &Case, mutant: Mutant) -> Outcome {
    MUTANT.set(Some(mutant));
    let out = run(case, Some(mutant_run_fn));
    MUTANT.set(None);
    out
}

#[test]
fn the_comparison_rejects_mutants() {
    let audio = case(AUDIO, false, true);
    let mut unlock = case(AUDIO, false, false);
    unlock.clobber_at = 1;
    unlock.clobber_head = true;
    let mut flags = case(AUDIO, false, false);
    flags.with_canvas = true;
    flags.clobber_at = 0;
    flags.clobber_flags = AUDIO | CANVAS;
    let mut private = case(AUDIO, false, false);
    private.clobber_at = 0;
    private.clobber_flags = AUDIO;
    private.clobber_private = true;
    let public_canvas = case(CANVAS, false, false);
    let private_canvas = case(CANVAS, true, false);
    for (mutant, c) in [
        (Mutant::NoLock, audio),
        (Mutant::UnlockFirst, unlock),
        (Mutant::NoLinkBack, audio),
        (Mutant::NoNewHead, audio),
        (Mutant::FlagsOnce, flags),
        (Mutant::EarlyPrivate, private),
        (Mutant::NameForCanvas, public_canvas),
        (Mutant::NoWeakCanvas, private_canvas),
        (Mutant::UuidFirst, audio),
    ] {
        // The unchanged core over the same host matches the C...
        assert_eq!(run(&c, None), run(&c, Some(core_run_fn)), "{mutant:?}");
        // ...and the mutant does not.
        assert_ne!(run(&c, None), mutant_run(&c, mutant), "{mutant:?}");
    }
}

proptest! {
    #[test]
    fn random_cases_match_c(
        noise in any::<u8>(),
        flags in any::<u32>(),
        private in any::<bool>(),
        with_head in any::<bool>(),
        with_canvas in any::<bool>(),
        clobber_at in -1i64..6,
        clobber_flags in any::<u32>(),
        clobber_private in any::<bool>(),
        clobber_head in any::<bool>(),
    ) {
        let c = Case {
            noise,
            flags,
            private,
            with_head,
            with_canvas,
            clobber_at: clobber_at as c_long,
            clobber_flags,
            clobber_private,
            clobber_head,
        };
        let c_side = run(&c, None);
        let rust = run(&c, Some(obs_source_create_internal_finalize));
        prop_assert_eq!(&c_side.0, &rust.0);
        prop_assert!(c_side.1 == rust.1);
        prop_assert!(c_side.2 == rust.2);
        prop_assert!(c_side.3 == rust.3);
    }
}
