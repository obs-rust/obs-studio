//! The lock-order rule of the graphics context, checked at run time (#7690).
//!
//! Graphics comes first: a draw takes a source's `async_mutex` and
//! `filter_mutex` inside graphics. A thread that holds one of the two and
//! then enters graphics can wait forever for a draw that waits for it.
//!
//! Each thread counts here the locks it holds ([`locked`], [`unlocked`]),
//! and notes the filter whose `filter_video` or `filter_audio` it runs
//! ([`run_filter`]). `gs_enter_context` asks for the [`violation`] on its
//! outermost entry, before it waits for the graphics lock. A nested entry
//! waits for nothing and is legal.
//!
//! Only the holders that call plugin or caller code, or hold `async_mutex`,
//! count. The ones that just read or change the filter list under
//! `filter_mutex` cannot enter graphics.

use std::cell::Cell;
use std::ffi::c_void;
use std::fmt;
use std::ptr::NonNull;
use std::sync::{Mutex, PoisonError};

/// Set to `1`, a violation ends the process. For tests: a shipped build only
/// logs.
pub const FATAL_VARIABLE: &str = "OBS_LOCK_ORDER_FATAL";

/// A lock that a draw takes inside graphics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    /// `obs_source.async_mutex`.
    Async,
    /// `obs_source.filter_mutex`.
    Filter,
}

/// The filter whose callback runs, and how to get its id. The id is read
/// only for a violation.
#[derive(Clone, Copy)]
struct RunningFilter {
    filter: NonNull<c_void>,
    id: fn(NonNull<c_void>) -> String,
}

struct Held {
    async_mutex: Cell<u32>,
    filter_mutex: Cell<u32>,
    filter: Cell<Option<RunningFilter>>,
}

impl Held {
    fn count(&self, lock: Lock) -> &Cell<u32> {
        match lock {
            Lock::Async => &self.async_mutex,
            Lock::Filter => &self.filter_mutex,
        }
    }
}

thread_local! {
    static HELD: Held = const {
        Held {
            async_mutex: Cell::new(0),
            filter_mutex: Cell::new(0),
            filter: Cell::new(None),
        }
    };
}

/// This thread has taken `lock` once more.
#[inline]
pub fn locked(lock: Lock) {
    HELD.with(|held| {
        let count = held.count(lock);
        count.set(count.get().saturating_add(1));
    });
}

/// This thread gives `lock` back once.
#[inline]
pub fn unlocked(lock: Lock) {
    HELD.with(|held| {
        let count = held.count(lock);
        count.set(count.get().saturating_sub(1));
    });
}

/// Runs a filter's callback, noting the filter for a [`violation`]. `id`
/// must accept `filter` for as long as `callback` runs.
#[inline]
pub fn run_filter<R>(
    filter: NonNull<c_void>,
    id: fn(NonNull<c_void>) -> String,
    callback: impl FnOnce() -> R,
) -> R {
    struct Restore(Option<RunningFilter>);
    impl Drop for Restore {
        fn drop(&mut self) {
            HELD.with(|held| held.filter.set(self.0));
        }
    }
    let running = RunningFilter { filter, id };
    let _restore = Restore(HELD.with(|held| held.filter.replace(Some(running))));
    callback()
}

/// Entering graphics now would break the rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    pub async_mutex: bool,
    pub filter_mutex: bool,
    /// The id of the filter whose callback runs.
    pub filter: Option<String>,
}

/// What this thread holds that it must not hold when it enters graphics.
#[inline]
pub fn violation() -> Option<Violation> {
    HELD.with(|held| {
        let async_mutex = held.async_mutex.get() != 0;
        let filter_mutex = held.filter_mutex.get() != 0;
        // RED stub: never a violation.
        (false && (async_mutex || filter_mutex)).then(|| Violation {
            async_mutex,
            filter_mutex,
            filter: held
                .filter
                .get()
                .map(|running| (running.id)(running.filter)),
        })
    })
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let locks = match (self.async_mutex, self.filter_mutex) {
            (true, true) => "async_mutex and filter_mutex",
            (true, false) => "async_mutex",
            _ => "filter_mutex",
        };
        match &self.filter {
            Some(id) => write!(
                f,
                "Filter '{id}' enters graphics from filter_video or filter_audio, while OBS holds \
                 {locks} of its source. This can freeze OBS. The filter must do its GPU work in \
                 video_tick or video_render."
            ),
            None => write!(
                f,
                "A thread enters graphics while it holds {locks} of a source. This can freeze OBS."
            ),
        }
    }
}

/// The violations already logged: one per filter id, and one for all that
/// come from no filter.
#[derive(Debug, Default)]
pub struct Reports(Mutex<Vec<Option<String>>>);

impl Reports {
    pub const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    /// True the first time for a violation's filter id.
    pub fn first(&self, violation: &Violation) -> bool {
        let mut seen = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if seen.contains(&violation.filter) {
            return false;
        }
        seen.push(violation.filter.clone());
        true
    }
}
