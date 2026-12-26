//! Tier 1: the list of a canvas's sources (#7702), on the real `struct
//! obs_canvas` and `struct obs_source` of `oracle/canvas_source_list.c`, whose
//! mutexes the list takes: the place of a renamed source, whose list a source is
//! in, and a source that leaves while its canvas is destroyed.
use core::ffi::{CStr, c_char, c_void};
use core::ptr::NonNull;
use core::sync::atomic::{AtomicU32, Ordering::Acquire};
use std::thread;

use obs_core::context_registry::Place;
use obs_core::ffi::canvas_sources::{CanvasSources, Source, leave_dying, wait_for_leavers};

unsafe extern "C" {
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
    fn oracle_csl_weak(fixture: *mut c_void, index: u32) -> *mut c_void;
    fn oracle_csl_leavers(fixture: *mut c_void, index: u32) -> *mut u32;
    fn oracle_csl_free(fixture: *mut c_void);
}

/// Two canvases; sources 0 to 2, named "s0" to "s2", are in the list of the
/// first one. Sources 3 to 5 are in none.
struct Fixture(NonNull<c_void>);

// SAFETY: the lists lock the fixture's real mutexes.
unsafe impl Sync for Fixture {}

impl Fixture {
    fn new() -> Self {
        let (none, scenes) = (255, [255u8; 15]);
        // SAFETY: the arrays have the sizes the fixture reads.
        let handle = unsafe {
            oracle_csl_new(
                [0, 0, 0, none, none, none].as_ptr(),
                0,
                0,
                0,
                [0; 2].as_ptr(),
                [true; 2].as_ptr(),
                scenes.as_ptr(),
                0,
            )
        };
        let fixture = Self(NonNull::new(handle).unwrap());
        // SAFETY: live sources that are in no list.
        unsafe {
            oracle_csl_select(handle);
            for index in 0..3 {
                assert!(fixture.list(0).insert(fixture.source(index)).is_none());
            }
        }
        fixture
    }
    fn source(&self, index: u32) -> Source {
        // SAFETY: the fixture is alive.
        NonNull::new(unsafe { oracle_csl_source(self.0.as_ptr(), index) }).unwrap()
    }
    fn canvas(&self, index: u32) -> NonNull<c_void> {
        // SAFETY: as above.
        NonNull::new(unsafe { oracle_csl_canvas(self.0.as_ptr(), index) }).unwrap()
    }
    fn weak(&self, index: u32) -> *mut c_void {
        // SAFETY: as above.
        unsafe { oracle_csl_weak(self.0.as_ptr(), index) }
    }
    fn leavers(&self, index: u32) -> &AtomicU32 {
        // SAFETY: a field of the live canvas that only atomics use.
        unsafe { AtomicU32::from_ptr(oracle_csl_leavers(self.0.as_ptr(), index)) }
    }
    fn list(&self, canvas: u32) -> CanvasSources {
        // SAFETY: the canvas lives as long as the fixture.
        unsafe { CanvasSources::lock(self.canvas(canvas)) }
    }
    fn listed(&self, canvas: u32) -> Vec<Source> {
        let list = self.list(canvas);
        let mut place = Place::default();
        core::iter::from_fn(|| {
            let (at, source) = list.at(place)?;
            place = at.past();
            Some(source)
        })
        .collect()
    }
    fn sources<const N: usize>(&self, indices: [u32; N]) -> [Source; N] {
        indices.map(|index| self.source(index))
    }
    /// Rename in canvas 0: the new name, and whether the requested one was taken.
    fn rename(&self, index: u32, name: &CStr) -> Option<(String, bool)> {
        // SAFETY: a live source and a C string.
        unsafe {
            let (names, duplicate) = self
                .list(0)
                .rename(self.source(index), name.as_ptr().cast::<c_char>())?;
            let new = CStr::from_ptr(names.new_name).to_str().unwrap().to_owned();
            Some((new, duplicate.is_some()))
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for canvas in 0..2 {
            for source in self.listed(canvas) {
                // SAFETY: a live source.
                assert!(unsafe { self.list(canvas).remove(source) });
            }
        }
        // SAFETY: the last use.
        unsafe { oracle_csl_free(self.0.as_ptr()) }
    }
}

#[test]
fn a_renamed_source_keeps_its_place() {
    let f = Fixture::new();
    assert_eq!(f.rename(0, c"first"), Some(("first".to_owned(), false)));
    assert_eq!(f.rename(1, c"s2"), Some(("s2 2".to_owned(), true)));
    assert_eq!(f.rename(1, c"s2 2"), Some(("s2 2".to_owned(), false)));
    assert_eq!(f.listed(0), f.sources([0, 1, 2]));
}

#[test]
fn only_the_list_a_source_is_in_changes_it() {
    let f = Fixture::new();
    let source = f.source(1);
    // SAFETY: live sources.
    unsafe {
        assert!(!f.list(1).lists(source));
        assert!(!f.list(1).remove(source));
        assert!(f.list(1).rename(source, c"x".as_ptr()).is_none());
        assert!(f.list(0).remove(source));
        assert!(!f.list(0).remove(source), "it left before");
        assert!(f.list(0).rename(source, c"x".as_ptr()).is_none());
        // The newest one of another canvas, and its name is free here.
        assert!(f.list(1).insert(source).is_none());
    }
    assert_eq!(f.listed(0), f.sources([0, 2]));
    assert_eq!(f.listed(1), [source]);
}

#[test]
fn a_source_leaves_a_canvas_without_references_once() {
    let f = Fixture::new();
    let source = f.source(0);
    // SAFETY: a live source, and the fixture owns the weak controls.
    unsafe {
        let none = leave_dying(source, f.weak(1), |_| ());
        assert!(none.is_none(), "the source has another canvas now");
        assert!(leave_dying(source, core::ptr::null_mut(), |_| ()).is_none());
        assert_eq!(f.listed(0).len(), 3);
        assert_eq!(
            leave_dying(source, f.weak(0), |canvas| canvas == f.canvas(0)),
            Some(true)
        );
        assert!(leave_dying(source, f.weak(0), |_| ()).is_none());
        wait_for_leavers(f.canvas(0));
    }
    assert_eq!(f.listed(0), f.sources([1, 2]));
}

/// The destroy has the list locked when another thread finds the canvas through
/// its source. The canvas must not be freed before that thread is done with it.
#[test]
fn a_destroy_waits_for_a_thread_that_still_has_the_canvas() {
    for _ in 0..200 {
        let f = Fixture::new();
        thread::scope(|threads| {
            let list = f.list(0);
            // SAFETY: the source and the canvas outlive the threads.
            let leaver =
                threads.spawn(|| unsafe { leave_dying(f.source(0), f.weak(0), |_| ()).is_some() });
            while f.leavers(0).load(Acquire) == 0 {
                thread::yield_now();
            }
            // SAFETY: as above.
            unsafe {
                for source in f.sources([0, 1, 2]) {
                    assert!(list.remove(source));
                }
                drop(list);
                wait_for_leavers(f.canvas(0));
            }
            assert_eq!(f.leavers(0).load(Acquire), 0);
            assert!(!leaver.join().unwrap(), "the destroy took it out");
        });
    }
}

/// It would wait for itself if it were a leaver, and the leavers for it.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "a canvas is destroyed by a thread that has its list locked")]
fn a_destroy_under_the_lists_lock_is_found_in_debug_builds() {
    let f = Fixture::new();
    let _list = f.list(0);
    // SAFETY: a live canvas.
    unsafe { wait_for_leavers(f.canvas(0)) }
}
