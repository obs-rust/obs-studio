//! Safe core for `libobs/util/task.c`.
//!
//! The C ABI shim lives in [`crate::ffi::task`]. The queue owns one worker
//! thread that runs tasks FIFO; [`TaskQueue::wait`] queues a marker behind
//! the pending tasks and blocks the caller until the worker reaches it.
//!
//! Reproduced from the C, including its quirks: a wait or stop marker found
//! with tasks still behind it is re-queued once (it yields to exactly one
//! task, not all of them), and `wait` reports whether a non-marker task began
//! between the call and its marker — a racy value callers may not rely on.
//!
//! Several threads may wait at once: each marker carries its own [`Waiter`]
//! (#8479). The C shared one auto-reset event between them, which lost a
//! wakeup when two markers were handled before either thread woke.

use std::cell::Cell;
use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

use crate::ffi::tsan;
use crate::threading::Sem;

/// Boxed task, the safe equivalent of `os_task_t` + `void *param`.
pub type Task = Box<dyn FnOnce() + Send + 'static>;

// `static THREAD_LOCAL` in the C: one instance per thread, shared by every
// queue. `THREAD_ID` is only nonzero on a queue's worker thread;
// `EXIT_THREAD` is only ever set on a worker by its own stop marker.
thread_local! {
    static EXIT_THREAD: Cell<bool> = const { Cell::new(false) };
    static THREAD_ID: Cell<i64> = const { Cell::new(0) };
}

static THREAD_ID_COUNTER: AtomicI64 = AtomicI64::new(1);

/// `os_sem_init(&tq->sem, 0)`. The same semaphore the exported `os_sem_*`
/// calls use: `sem_t` or a Mach port on Unix, a Win32 semaphore on Windows.
fn sem_init_zero() -> Option<Pin<Box<Sem>>> {
    // `Sem::try_new` is the same failure channel the C's `os_sem_init`
    // check uses; on failure the C frees the queue and returns NULL.
    Sem::try_new(0)
}

/// A queued entry. `wait` and `stop` are distinct markers so the worker can
/// apply the C reorder rule (`ti.task == wait_for_thread` / `stop_thread`).
enum Entry {
    Task(Task),
    WaitMarker {
        waiter: Arc<Waiter>,
        /// `State::tasks_begun` when the wait began.
        begun_before: u64,
    },
    StopMarker,
}

/// One call of [`TaskQueue::wait`]: the worker answers it once.
#[derive(Default)]
struct Waiter {
    /// Whether tasks were processed during the wait; `None` until the worker
    /// reached the marker.
    answer: Mutex<Option<bool>>,
    answered: Condvar,
}

impl Waiter {
    fn answer(&self, tasks_processed: bool) {
        let mut answer = self.answer.lock().unwrap();
        tsan::release(&self.answer);
        *answer = Some(tasks_processed);
        self.answered.notify_one();
    }

    fn wait(&self) -> bool {
        let mut answer = self.answer.lock().unwrap();
        loop {
            if let Some(tasks_processed) = *answer {
                tsan::acquire(&self.answer);
                return tasks_processed;
            }
            answer = self.answered.wait(answer).unwrap();
        }
    }
}

struct State {
    tasks: VecDeque<Entry>,
    /// How many entries that are not wait markers the worker has taken.
    tasks_begun: u64,
    /// The worker found the queue empty and is (or is about to be) blocked
    /// on the semaphore. Only a push that clears it posts, so a burst of
    /// pushes costs one wakeup instead of one futex call each (#3216).
    worker_idle: bool,
}

struct Inner {
    id: i64,
    sem: Pin<Box<Sem>>,
    state: Mutex<State>,
}

/// `struct os_task_queue`.
pub struct TaskQueue {
    inner: Arc<Inner>,
    worker: Option<JoinHandle<()>>,
}

impl TaskQueue {
    /// `os_task_queue_create`.
    pub fn new() -> Option<Self> {
        // The C returns NULL on any init failure — os_sem_init,
        // pthread_cond_init or pthread_create — after freeing the partial
        // queue. Sem::try_new and the thread spawn carry the C's NULL
        // channel here.
        let inner = Arc::new(Inner {
            id: THREAD_ID_COUNTER.fetch_add(1, Ordering::SeqCst),
            sem: sem_init_zero()?,
            state: Mutex::new(State {
                tasks: VecDeque::new(),
                tasks_begun: 0,
                worker_idle: true,
            }),
        });

        let worker_inner = Arc::clone(&inner);
        let worker = std::thread::Builder::new()
            .name("tiny_tubular_task_thread".to_owned())
            .spawn(move || worker_loop(&worker_inner))
            .ok()?;

        Some(Self {
            inner,
            worker: Some(worker),
        })
    }

    /// `os_task_queue_queue_task`.
    pub fn queue_task(&self, task: Task) -> bool {
        self.inner.push(|_| Entry::Task(task));
        true
    }

    /// `os_task_queue_wait`.
    pub fn wait(&self) -> bool {
        let waiter = Arc::new(Waiter::default());
        self.inner.push(|state| Entry::WaitMarker {
            waiter: Arc::clone(&waiter),
            begun_before: state.tasks_begun,
        });
        waiter.wait()
    }

    /// How many entries, markers included, wait for the worker. For tests: it
    /// shows that another thread's [`wait`](Self::wait) has begun.
    #[doc(hidden)]
    pub fn queued(&self) -> usize {
        self.inner.with_state(|state| state.tasks.len())
    }

    /// `os_task_queue_inside`.
    pub fn inside(&self) -> bool {
        THREAD_ID.with(|id| id.get() == self.inner.id)
    }
}

impl Inner {
    /// Runs `f` under the state lock. TSan does not see this `Mutex`, so tell
    /// it what a `pthread_mutex_t` would: the order of the critical sections
    /// (#3507). This is the same order the C queue gives to C callers.
    fn with_state<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        let mut state = self.state.lock().unwrap();
        tsan::acquire(&self.state);
        let result = f(&mut state);
        tsan::release(&self.state);
        result
    }

    /// Queues the entry `make` returns (called under the lock) and wakes the worker only if it went idle. The flag
    /// is read and cleared under the same lock the worker sets it under, so
    /// no wakeup is lost and at most one post is outstanding.
    fn push(&self, make: impl FnOnce(&State) -> Entry) {
        let wake = self.with_state(|state| {
            let entry = make(state);
            state.tasks.push_back(entry);
            std::mem::replace(&mut state.worker_idle, false)
        });
        if wake {
            self.sem.post();
        }
    }
}

fn worker_loop(inner: &Inner) {
    THREAD_ID.with(|id| id.set(inner.id));

    // `while (!exit_thread && os_sem_wait(tq->sem) == 0)`: an EINTR or a
    // destroyed semaphore ends the worker, same as the C.
    // Each wakeup drains the queue one entry at a time (the C's per-entry
    // order and marker rules are unchanged), then marks the worker idle.
    while !EXIT_THREAD.with(Cell::get) && inner.sem.wait() == 0 {
        while !EXIT_THREAD.with(Cell::get) && run_next(inner) {}
    }
}

/// Pops and runs one entry. False when the queue was empty; the worker is
/// then idle and the next push posts.
fn run_next(inner: &Inner) -> bool {
    {
        let entry = inner.with_state(|state| {
            if state.tasks.is_empty() {
                state.worker_idle = true;
                return None;
            }
            let mut entry = state.tasks.pop_front();
            // A marker with tasks still behind it is re-queued once and the
            // next entry runs first (faithful to the C push/pop pair).
            if !state.tasks.is_empty() && matches!(entry, Some(Entry::WaitMarker { .. })) {
                state.tasks.push_back(entry.take().unwrap());
                entry = state.tasks.pop_front();
            }
            if !state.tasks.is_empty() && matches!(entry, Some(Entry::StopMarker)) {
                state.tasks.push_back(entry.take().unwrap());
                entry = state.tasks.pop_front();
            }
            if !matches!(entry, Some(Entry::WaitMarker { .. })) {
                state.tasks_begun = state.tasks_begun.wrapping_add(1);
            }
            entry.map(|entry| (entry, state.tasks_begun))
        });

        match entry {
            Some((Entry::Task(task), _)) => task(),
            Some((
                Entry::WaitMarker {
                    waiter,
                    begun_before,
                },
                begun,
            )) => waiter.answer(begun != begun_before),
            Some((Entry::StopMarker, _)) => EXIT_THREAD.with(|exit| exit.set(true)),
            None => return false,
        }
    }
    true
}

impl Drop for TaskQueue {
    /// `os_task_queue_destroy`: queue the stop marker behind any pending
    /// tasks, then join the worker. Pending tasks run to completion first.
    fn drop(&mut self) {
        self.inner.push(|_| Entry::StopMarker);
        if let Some(worker) = self.worker.take() {
            // Joining self would deadlock; the C API has the same constraint
            // (pthread_join on the caller's own thread).
            let _ = worker.join();
        }
    }
}
