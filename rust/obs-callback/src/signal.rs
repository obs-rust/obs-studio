//! Safe signal handler: the broadcast table of `libobs/callback/signal.c.h`.
//!
//! A handler holds named signals, each with an ordered list of callbacks,
//! and a list of global callbacks that see every signal. Callbacks are
//! opaque [`CallbackKey`] values (function and data addresses); the caller
//! invokes them, so this core runs no foreign code itself.
//!
//! Locking is the C locking. Each signal, and the global list, has a
//! re-entrant lock that is held while its callbacks run. A callback may
//! connect, disconnect, signal or call [`remove_current`] on the same
//! handler from its own thread. Another thread that disconnects waits
//! until the running pass is done, so after `disconnect` returns, that
//! callback is not running.
//!
//! The running callback is a thread-local (signal, index) or (global
//! list, index) pair, as in C, not a pointer into the callback array. A
//! connect only pushes, and nothing is erased while a pass runs, so the
//! index stays valid.
//!
//! As in C (pinned by `test/cmocka/test_signal.c`):
//! - A callback connected while signalling runs in the same pass.
//! - The running callback is the innermost one. A signal callback clears
//!   the running global callback and a global callback clears the running
//!   signal callback; both are restored when the callback returns, so a
//!   [`remove_current`] after a nested signal marks the outer callback.
//! - Passes of one signal nest by count, and so do the global passes.
//!   Removed callbacks are erased only when the outermost pass ends. A
//!   disconnect while a pass runs only marks the callback.
//! - Global callbacks are found by callback and data, so one that
//!   disconnects itself while it runs is marked and erased after the pass.
//! - A `keep_ref` reference given back after a pass destroys the handler
//!   when it was the last one.
//!
//! Characterized, not endorsed: an unknown signal returns before the global
//! callbacks.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use obs_util::ffi::tsan;

use crate::decl::{Decl, DeclParse, parse_decl};
use crate::name_table::NameTable;

/// A callback as the C API names it: function and data addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CallbackKey {
    pub func: usize,
    pub data: usize,
}

/// Result of [`SignalHandler::add`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddResult {
    Added,
    /// The declaration did not parse. `parse.warning` is what decl logs.
    Invalid(DeclParse),
    /// A signal with this name exists.
    Exists(Vec<u8>),
}

/// A lock that its owner thread can take again.
///
/// The outermost guard holds `gate` across callbacks. Recursive acquisitions
/// on that same thread need no second mutex: the owner token is unique among
/// live threads, and is cleared before the outer guard releases the gate.
#[derive(Default)]
struct ReentrantLock {
    gate: Mutex<()>,
    owner: AtomicUsize,
}

struct ReentrantGuard<'a> {
    lock: &'a ReentrantLock,
    // Keeping the real guard here also makes recursive guards !Send.
    outer: Option<MutexGuard<'a, ()>>,
}

thread_local! {
    /// A byte whose address names this thread while it lives. Cheaper than
    /// `thread::current().id()` on every lock (#3212).
    static THREAD_TAG: u8 = const { 0 };
}

/// This thread's owner id for a `ReentrantLock`. An owner id is only
/// stored while its thread holds the lock, and a thread can't exit while
/// holding it, so an address reused after a thread exits never matches a
/// stale owner.
fn thread_tag() -> usize {
    THREAD_TAG.with(|tag| core::ptr::from_ref(tag).addr())
}

impl ReentrantLock {
    fn lock(&self) -> ReentrantGuard<'_> {
        let me = thread_tag();
        let outer = if self.owner.load(Ordering::Relaxed) == me {
            None
        } else {
            let guard = lock(&self.gate);
            // TSan does not see this `Mutex`, so tell it what the recursive
            // `pthread_mutex_t` of the C signal handler would (#3369).
            tsan::acquire(&self.gate);
            self.owner.store(me, Ordering::Relaxed);
            Some(guard)
        };
        ReentrantGuard { lock: self, outer }
    }
}

impl Drop for ReentrantGuard<'_> {
    // PERF GUARD #1748: the outer mutex wakes only contending threads.
    fn drop(&mut self) {
        if self.outer.is_some() {
            // The mutex provides cross-thread synchronization. `owner` only
            // identifies this thread's recursive entry, so relaxed suffices.
            // Clear it while still holding the gate, including during unwind.
            self.lock.owner.store(0, Ordering::Relaxed);
            tsan::release(&self.lock.gate);
        }
    }
}

/// A poisoned lock still holds consistent data: no step here panics with
/// the data half-changed.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Copy)]
struct Entry {
    key: CallbackKey,
    remove: bool,
    keep_ref: bool,
}

#[derive(Default)]
struct Callbacks {
    entries: Vec<Entry>,
}

/// `struct signal_info`.
struct Signal {
    decl: Decl,
    pass: ReentrantLock,
    callbacks: Mutex<Callbacks>,
    /// Exact list emptiness, published under `callbacks` after every resize.
    /// Includes marked entries until the outer pass sweeps them.
    has_entries: AtomicBool,
    /// Accessed only while `pass` is held, including recursive acquisitions.
    signalling: AtomicUsize,
    /// Bumped on every change to `callbacks.entries` (#3350).
    generation: AtomicU64,
}

#[derive(Clone, Copy)]
struct GlobalEntry {
    key: CallbackKey,
    remove: bool,
}

#[derive(Default)]
struct GlobalCallbacks {
    entries: Vec<GlobalEntry>,
}

#[derive(Default)]
struct Globals {
    pass: ReentrantLock,
    callbacks: Mutex<GlobalCallbacks>,
    /// Same emptiness invariant as `Signal::has_entries`.
    has_entries: AtomicBool,
    /// Accessed only while `pass` is held, including recursive acquisitions.
    signalling: AtomicUsize,
    /// Bumped on every change to `callbacks.entries` (#3350).
    generation: AtomicU64,
}

/// Entries a pass copies out under one lock (#3350).
const SNAPSHOT: usize = 8;

/// Marks a change to a callback list, so a running pass on this thread
/// reads the list again after the callback that made it.
fn bump(generation: &AtomicU64) {
    generation.fetch_add(1, Ordering::Relaxed);
}

thread_local! {
    /// The signal passes running on this thread, outermost first. Passes
    /// nest strictly on one thread, so each pushes on entry and pops on
    /// exit: one `Arc` clone per pass instead of one per callback (#3212).
    static SIGNAL_PASSES: RefCell<Vec<Arc<Signal>>> = const { RefCell::new(Vec::new()) };
    /// The global passes running on this thread, likewise.
    static GLOBAL_PASSES: RefCell<Vec<Arc<Globals>>> = const { RefCell::new(Vec::new()) };
    /// `current_signal_cb`, as (slot in `SIGNAL_PASSES`, index).
    static CURRENT_SIGNAL: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
    /// `current_global_cb`, as (slot in `GLOBAL_PASSES`, index).
    static CURRENT_GLOBAL: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

type Current = (Option<(usize, usize)>, Option<(usize, usize)>);

/// Pushes `item` on a pass stack for the life of the returned slot guard.
struct PassSlot<T: 'static> {
    stack: &'static std::thread::LocalKey<RefCell<Vec<Arc<T>>>>,
    slot: usize,
}

impl<T: 'static> PassSlot<T> {
    fn push(stack: &'static std::thread::LocalKey<RefCell<Vec<Arc<T>>>>, item: &Arc<T>) -> Self {
        let slot = stack.with(|s| {
            let mut s = s.borrow_mut();
            s.push(Arc::clone(item));
            s.len() - 1
        });
        Self { stack, slot }
    }
}

impl<T: 'static> Drop for PassSlot<T> {
    fn drop(&mut self) {
        self.stack.with(|s| s.borrow_mut().truncate(self.slot));
    }
}

/// Makes `current` the running callbacks of this thread and returns the
/// ones it replaces.
fn swap_current(current: Current) -> Current {
    let (signal, global) = current;
    (
        CURRENT_SIGNAL.with(|c| c.replace(signal)),
        CURRENT_GLOBAL.with(|c| c.replace(global)),
    )
}

/// `signal_handler_remove_current`: marks the running signal callback of
/// this thread, else its running global callback. Outside a callback it
/// does nothing.
pub fn remove_current() {
    if let Some((slot, i)) = CURRENT_SIGNAL.with(Cell::get) {
        let sig = SIGNAL_PASSES.with(|s| s.borrow().get(slot).cloned());
        if let Some(sig) = sig
            && let Some(entry) = lock(&sig.callbacks).entries.get_mut(i)
        {
            entry.remove = true;
            bump(&sig.generation);
        }
        return;
    }
    if let Some((slot, i)) = CURRENT_GLOBAL.with(Cell::get) {
        let globals = GLOBAL_PASSES.with(|s| s.borrow().get(slot).cloned());
        if let Some(globals) = globals
            && let Some(entry) = lock(&globals.callbacks).entries.get_mut(i)
        {
            entry.remove = true;
            bump(&globals.generation);
        }
    }
}

/// `struct signal_handler`, without its storage: the shim owns that.
pub struct SignalHandler {
    signals: RwLock<NameTable<Arc<Signal>>>,
    refs: AtomicI64,
    globals: Arc<Globals>,
    /// Entries in every signal's list and the global list, marked ones
    /// included. Changed under the list's callback lock (#6576).
    connections: AtomicUsize,
}

impl Default for SignalHandler {
    fn default() -> Self {
        Self::new()
    }
}

impl SignalHandler {
    /// `signal_handler_create`: one reference, the creator's.
    pub fn new() -> Self {
        Self {
            signals: RwLock::new(NameTable::default()),
            refs: AtomicI64::new(1),
            globals: Arc::new(Globals::default()),
            connections: AtomicUsize::new(0),
        }
    }

    /// Callbacks connected across every signal and the global list,
    /// including entries marked for removal until their pass sweeps them.
    /// Zero lets `signal` return before any lookup (#6576).
    pub fn connections(&self) -> usize {
        self.connections.load(Ordering::Acquire)
    }

    /// The reference count, for tests.
    pub fn refs(&self) -> i64 {
        self.refs.load(Ordering::Acquire)
    }

    /// Drops one reference. True when it was the last one; the owner then
    /// frees the handler (`signal_handler_actually_destroy`).
    pub fn release(&self) -> bool {
        self.refs.fetch_sub(1, Ordering::AcqRel) == 1
    }

    fn find(&self, name: &[u8]) -> Option<Arc<Signal>> {
        self.signals
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .get(name)
            .cloned()
    }

    /// `signal_handler_add`.
    pub fn add(&self, decl_string: &[u8]) -> AddResult {
        let parsed = parse_decl(decl_string);
        let Some(decl) = parsed.decl.clone() else {
            return AddResult::Invalid(parsed);
        };
        let name = decl.name.clone();
        let signal = Arc::new(Signal {
            decl,
            pass: ReentrantLock::default(),
            callbacks: Mutex::new(Callbacks::default()),
            has_entries: AtomicBool::new(false),
            signalling: AtomicUsize::new(0),
            generation: AtomicU64::new(0),
        });
        let mut signals = self.signals.write().unwrap_or_else(|err| err.into_inner());
        if signals.insert(name.as_ref(), signal) {
            AddResult::Added
        } else {
            AddResult::Exists(name)
        }
    }

    /// The declaration of a signal, as parsed.
    pub fn decl(&self, name: &[u8]) -> Option<Decl> {
        self.find(name).map(|s| s.decl.clone())
    }

    /// `signal_handler_connect` (`keep_ref` false) and
    /// `signal_handler_connect_ref` (true). False when the signal is not
    /// found; C logs a warning then.
    pub fn connect(&self, signal: &[u8], key: CallbackKey, keep_ref: bool) -> bool {
        let Some(sig) = self.find(signal) else {
            return false;
        };
        let _pass = sig.pass.lock();
        if keep_ref {
            self.refs.fetch_add(1, Ordering::AcqRel);
        }
        let mut cbs = lock(&sig.callbacks);
        if keep_ref || !cbs.entries.iter().any(|e| e.key == key) {
            cbs.entries.push(Entry {
                key,
                remove: false,
                keep_ref,
            });
            self.connections.fetch_add(1, Ordering::Release);
            bump(&sig.generation);
            sig.has_entries.store(true, Ordering::Release);
        }
        true
    }

    /// `signal_handler_disconnect`. While signalling, the first match is
    /// only marked. True when a `keep_ref` reference was dropped and it was
    /// the last one; the owner then frees the handler.
    pub fn disconnect(&self, signal: &[u8], key: CallbackKey) -> bool {
        let Some(sig) = self.find(signal) else {
            return false;
        };
        let keep_ref = {
            let _pass = sig.pass.lock();
            let mut cbs = lock(&sig.callbacks);
            let signalling = sig.signalling.load(Ordering::Relaxed) != 0;
            bump(&sig.generation);
            let keep_ref = match cbs.entries.iter().position(|e| e.key == key) {
                Some(i) if signalling => {
                    cbs.entries[i].remove = true;
                    false
                }
                Some(i) => {
                    self.connections.fetch_sub(1, Ordering::Release);
                    cbs.entries.remove(i).keep_ref
                }
                None => false,
            };
            sig.has_entries
                .store(!cbs.entries.is_empty(), Ordering::Release);
            keep_ref
        };
        keep_ref && self.release()
    }

    /// `signal_handler_connect_global`.
    pub fn connect_global(&self, key: CallbackKey) {
        let _pass = self.globals.pass.lock();
        let mut cbs = lock(&self.globals.callbacks);
        if global_find(&cbs.entries, key).is_none() {
            cbs.entries.push(GlobalEntry { key, remove: false });
            self.connections.fetch_add(1, Ordering::Release);
            self.globals.has_entries.store(true, Ordering::Release);
            bump(&self.globals.generation);
        }
    }

    /// `signal_handler_disconnect_global`. While a global pass runs, the
    /// entry is only marked, so the running callback's index stays valid.
    pub fn disconnect_global(&self, key: CallbackKey) {
        let _pass = self.globals.pass.lock();
        let mut cbs = lock(&self.globals.callbacks);
        if let Some(i) = global_find(&cbs.entries, key) {
            bump(&self.globals.generation);
            if self.globals.signalling.load(Ordering::Relaxed) != 0 {
                cbs.entries[i].remove = true;
            } else {
                cbs.entries.remove(i);
                self.connections.fetch_sub(1, Ordering::Release);
                self.globals
                    .has_entries
                    .store(!cbs.entries.is_empty(), Ordering::Release);
            }
        }
    }

    /// `signal_handler_signal`. `call` runs each live callback of the
    /// signal, then `call_global` each live global callback. An unknown
    /// signal calls nothing. True when a `keep_ref` reference given back
    /// after the pass was the last one; the owner then frees the handler.
    pub fn signal(
        &self,
        signal: &[u8],
        mut call: impl FnMut(CallbackKey),
        mut call_global: impl FnMut(CallbackKey),
    ) -> bool {
        // No callbacks anywhere: nothing would run or be swept, so skip the
        // table lookup and both passes (#6576). A connect racing this check
        // is the same as one that waited for the pass to end.
        if self.connections.load(Ordering::Acquire) == 0 {
            return false;
        }
        // No callbacks (none live, none marked for removal): skip the pass,
        // its reentrant lock and the pass stack (#3277). Nothing would run
        // or be swept, and a connect racing this check is the same as one
        // that waited for the pass to end; it would not run in this pass
        // either. Writers publish list emptiness before releasing their
        // callback lock. The global pass below still runs. The check runs
        // under the table's read lock, so that case clones no `Arc` (#3350):
        // `add` takes the write lock without any callback lock, so the
        // nesting cannot invert.
        let sig = {
            let signals = self.signals.read().unwrap_or_else(|err| err.into_inner());
            let Some(sig) = signals.get(signal) else {
                return false;
            };
            sig.has_entries
                .load(Ordering::Acquire)
                .then(|| Arc::clone(sig))
        };
        let mut remove_refs = 0;
        if let Some(sig) = sig {
            let _pass = sig.pass.lock();
            let pass_slot = PassSlot::push(&SIGNAL_PASSES, &sig);
            let initial_generation = sig.generation.load(Ordering::Relaxed);
            let depth = sig.signalling.load(Ordering::Relaxed);
            sig.signalling.store(depth + 1, Ordering::Relaxed);

            // Every writer holds `pass`, so while it is held only this
            // thread's callbacks change the list. Copy it out in chunks
            // under one lock, and read it again only after a callback that
            // changed it (#3350). A callback connected in this pass still
            // runs in it: the next chunk, or the re-read, picks it up.
            // Only CURRENT_SIGNAL changes: remove_current reads it before
            // CURRENT_GLOBAL, so a global callback running outside this pass
            // cannot be reached from inside it.
            let slot = pass_slot.slot;
            let previous = CURRENT_SIGNAL.with(|c| c.replace(Some((slot, 0))));
            let mut snapshot = [None::<Entry>; SNAPSHOT];
            let mut i = 0;
            'pass: loop {
                let (count, generation, complete) = {
                    let cbs = lock(&sig.callbacks);
                    let rest = cbs.entries.get(i..).unwrap_or_default();
                    let count = rest.len().min(SNAPSHOT);
                    for (to, from) in snapshot.iter_mut().zip(&rest[..count]) {
                        *to = Some(*from);
                    }
                    (
                        count,
                        sig.generation.load(Ordering::Relaxed),
                        rest.len() <= SNAPSHOT,
                    )
                };
                if count == 0 {
                    break;
                }
                for entry in snapshot[..count].iter().flatten() {
                    let index = i;
                    i += 1;
                    if entry.remove {
                        continue;
                    }
                    CURRENT_SIGNAL.with(|c| c.set(Some((slot, index))));
                    call(entry.key);
                    if sig.generation.load(Ordering::Relaxed) != generation {
                        continue 'pass;
                    }
                }
                if complete {
                    break;
                }
            }
            CURRENT_SIGNAL.with(|c| c.set(previous));

            let removed;
            (remove_refs, removed) = end_signal_pass(&sig, initial_generation);
            self.connections.fetch_sub(removed, Ordering::Release);
        }

        self.signal_globals(&mut call_global);

        (0..remove_refs).any(|_| self.release())
    }

    fn signal_globals(&self, call_global: &mut impl FnMut(CallbackKey)) {
        // No global callbacks: skip the pass and its locks (#3212). Nothing
        // would run, and a connect from another thread racing this check
        // is the same as one that waited for the pass to end; it would not
        // have run in this pass either.
        if self.globals.has_entries.load(Ordering::Acquire) {
            let globals = &self.globals;
            let _pass = globals.pass.lock();
            let pass_slot = PassSlot::push(&GLOBAL_PASSES, globals);
            let initial_generation = globals.generation.load(Ordering::Relaxed);
            let depth = globals.signalling.load(Ordering::Relaxed);
            globals.signalling.store(depth + 1, Ordering::Relaxed);
            // As in the signal pass above (#3350).
            let slot = pass_slot.slot;
            let previous = swap_current((None, Some((slot, 0))));
            let mut snapshot = [None::<GlobalEntry>; SNAPSHOT];
            let mut i = 0;
            'pass: loop {
                let (count, generation, complete) = {
                    let cbs = lock(&globals.callbacks);
                    let rest = cbs.entries.get(i..).unwrap_or_default();
                    let count = rest.len().min(SNAPSHOT);
                    for (to, from) in snapshot.iter_mut().zip(&rest[..count]) {
                        *to = Some(*from);
                    }
                    (
                        count,
                        globals.generation.load(Ordering::Relaxed),
                        rest.len() <= SNAPSHOT,
                    )
                };
                if count == 0 {
                    break;
                }
                for entry in snapshot[..count].iter().flatten() {
                    let index = i;
                    i += 1;
                    if entry.remove {
                        continue;
                    }
                    CURRENT_GLOBAL.with(|c| c.set(Some((slot, index))));
                    call_global(entry.key);
                    if globals.generation.load(Ordering::Relaxed) != generation {
                        continue 'pass;
                    }
                }
                if complete {
                    break;
                }
            }
            swap_current(previous);
            globals.signalling.store(depth, Ordering::Relaxed);
            if depth == 0 && globals.generation.load(Ordering::Relaxed) != initial_generation {
                let mut cbs = lock(&globals.callbacks);
                let before = cbs.entries.len();
                cbs.entries.retain(|entry| !entry.remove);
                globals
                    .has_entries
                    .store(!cbs.entries.is_empty(), Ordering::Release);
                // The list changed only if the sweep removed something.
                if cbs.entries.len() != before {
                    self.connections
                        .fetch_sub(before - cbs.entries.len(), Ordering::Release);
                    bump(&globals.generation);
                }
            }
        }
    }
}

/// Ends a signal pass: the outermost one sweeps the callbacks marked for
/// removal. Returns how many of them held a `keep_ref` reference, and how
/// many it removed.
fn end_signal_pass(sig: &Signal, initial_generation: u64) -> (usize, usize) {
    let depth = sig.signalling.load(Ordering::Relaxed) - 1;
    sig.signalling.store(depth, Ordering::Relaxed);
    // Outermost passes start with no marked entries. An unchanged generation
    // therefore needs neither a sweep nor its callback mutex (#3350).
    if depth != 0 || sig.generation.load(Ordering::Relaxed) == initial_generation {
        return (0, 0);
    }
    let mut cbs = lock(&sig.callbacks);
    let before = cbs.entries.len();
    let mut remove_refs = 0;
    for i in (0..cbs.entries.len()).rev() {
        if cbs.entries[i].remove {
            if cbs.entries[i].keep_ref {
                remove_refs += 1;
            }
            cbs.entries.remove(i);
        }
    }
    // The list changed only if the sweep removed something (#3350).
    if cbs.entries.len() != before {
        bump(&sig.generation);
        sig.has_entries
            .store(!cbs.entries.is_empty(), Ordering::Release);
    }
    (remove_refs, before - cbs.entries.len())
}

/// `signal_get_global_callback_idx`: the first entry with this callback
/// and data, marked or running or not.
fn global_find(entries: &[GlobalEntry], key: CallbackKey) -> Option<usize> {
    entries.iter().position(|e| e.key == key)
}
