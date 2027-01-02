//! C ABI for `libobs/obs-source-signal-audio-data.c.h`:
//! `source_signal_audio_data()`, declared in `obs-internal.h` without
//! `EXPORT` (the last step of `source_output_audio_data()` and of the
//! audio-output seam), so the shim stays hidden (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::signal_audio_data`]) over the source's
//! private audio capture list, which stays C-owned: the list's
//! `struct darray` and `audio_cb_mutex` are reached through the adapters in
//! `obs-source-audio-capture-callback-fields.c.h`, the same list
//! `obs_source_add_audio_capture_callback()` fills. Each entry is copied
//! from the array as it is when it is called, as the C copies
//! `array[i - 1]`, and is called with its param, the caller's source, the
//! packet and the muted flag.
//!
//! A callback can add and remove callbacks of its own source, which the C
//! cannot (see the core). [`WALK`] is how the registration finds the walk that
//! runs on its thread: [`held`] says that the thread holds the mutex already,
//! and [`erased`] moves the walks over that source.
//!
//! Like the C, nothing checks the source
//! or the packet: both callers pass live ones. A NULL callback in the list
//! ends the process in both (the C jumps to address 0, here it aborts).

use core::cell::Cell;
use core::ffi::c_void;
use core::ptr::null;
use obs_util::ffi::darray::darray;

use super::source_audio_capture_callbacks::Pair;
use crate::signal_audio_data::{self, Locked, Position, Source};

unsafe extern "C" {
    fn obs_source_audio_capture_callback_fields(source: *mut c_void) -> *mut darray;
    fn obs_source_audio_capture_callback_lock(source: *mut c_void);
    fn obs_source_audio_capture_callback_unlock(source: *mut c_void);
}

/// A live, non-null source and the packet it hands its callbacks.
struct Live {
    source: *mut c_void,
    audio: *const c_void,
    muted: bool,
    position: Position,
    /// The walk this one runs inside, on the same thread; NULL for none.
    outer: Cell<*const Live>,
}

thread_local! {
    /// The innermost walk of this thread, NULL for none. It has no destructor,
    /// so it can be read for as long as the thread runs.
    static WALK: Cell<*const Live> = const { Cell::new(null()) };
}

/// The walks of this thread over `source`, the innermost first.
fn walks<'a>(source: *mut c_void) -> impl Iterator<Item = &'a Live> {
    let mut next = WALK.get();
    core::iter::from_fn(move || {
        // SAFETY: NULL or a walk between `Live::lock` and the drop of its
        // `Held`. The callers use it before they return, on the thread of the
        // walk, so the walk's own stack frame is still there.
        let walk = unsafe { next.as_ref() }?;
        next = walk.outer.get();
        Some(walk)
    })
    .filter(move |walk| core::ptr::eq(walk.source, source))
}

/// Whether this thread runs a walk over `source`, so holds its
/// `audio_cb_mutex`.
pub(super) fn held(source: *mut c_void) -> bool {
    walks(source).next().is_some()
}

/// The entry at `index` left the list of `source`, whose mutex this thread
/// holds.
pub(super) fn erased(source: *mut c_void, index: usize) {
    for walk in walks(source) {
        walk.position.erased(index);
    }
}

/// The source's capture list, with its mutex held.
struct Held<'a> {
    live: &'a Live,
    list: *mut darray,
    /// Whether this walk took the mutex, not one it runs inside.
    locked: bool,
}

impl Locked for Held<'_> {
    fn count(&self) -> usize {
        // SAFETY: the source owns this list and its mutex is held.
        unsafe { (*self.list).num }
    }
    fn call(&mut self, index: usize) {
        // SAFETY: as the C, `index` is below the count read under this lock;
        // the entry is copied from the array as it is now, and `Pair`
        // mirrors `struct audio_cb_info` (checked against the real headers).
        let pair = unsafe { *(*self.list).array.cast::<Pair>().add(index) };
        let Some(callback) = pair.callback else {
            std::process::abort();
        };
        // SAFETY: a registered callback called as `obs_source_audio_capture_t`
        // with its own param, the caller's source, packet and muted flag.
        unsafe {
            callback(
                pair.param,
                self.live.source,
                self.live.audio,
                self.live.muted,
            );
        };
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        WALK.set(self.live.outer.get());
        if self.locked {
            // SAFETY: `Live::lock` took this live source's list mutex.
            unsafe { obs_source_audio_capture_callback_unlock(self.live.source) };
        }
    }
}

impl Source for Live {
    type Locked<'a> = Held<'a>;
    fn lock(&self) -> Held<'_> {
        let locked = !held(self.source);
        if locked {
            // SAFETY: a live source whose mutex this thread does not hold.
            unsafe { obs_source_audio_capture_callback_lock(self.source) };
        }
        self.outer.set(WALK.replace(self));
        Held {
            live: self,
            // SAFETY: a live source; its list is read under its mutex.
            list: unsafe { obs_source_audio_capture_callback_fields(self.source) },
            locked,
        }
    }
    fn position(&self) -> &Position {
        &self.position
    }
}

/// `source_signal_audio_data(source, in, muted)`.
///
/// # Safety
/// `source` must be a live, non-null source (the C locks its mutex before
/// anything else). `audio` is what the caller hands its callbacks; every
/// registered callback must be a valid `obs_source_audio_capture_t`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn source_signal_audio_data(
    source: *mut c_void,
    audio: *const c_void,
    muted: bool,
) {
    let live = Live {
        source,
        audio,
        muted,
        position: Position::new(),
        outer: Cell::new(null()),
    };
    signal_audio_data::signal(&live);
}
