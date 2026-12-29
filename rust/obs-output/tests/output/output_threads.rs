//! Tier 1 (#7705): the owner of an output's reconnect threads and its stop
//! guard, on real threads.
//!
//! Every transition: an attempt starts, fails to start, finishes, is replaced
//! by the next one; a stop waits for the current attempt, from outside, from
//! that thread itself and from an older one; a finished thread is joined by a
//! stop, by the reaper or by the destroy, once; the destroy waits for all.
//! The mirror records what the C fields would hold.
use obs_output::output_threads::{
    Answers, HandOver, Mirror, Reconnect, Reconnects, StopCode, StopCodeField, StopWord, Users,
    inside_any,
};
use obs_output::output_threads::{STOP_FORCED_PENDING, STOP_RUNNING};
use obs_util::platform::CLongAtomic;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle, ThreadId};
use std::time::Duration;

/// Longer than any step here takes; only a failure waits for it.
const LONG: Duration = Duration::from_secs(20);
/// Long enough for a wrong wait to return.
const MOMENT: Duration = Duration::from_millis(50);

#[derive(Clone, Default)]
struct Fields(Arc<FieldValues>);

#[derive(Default)]
struct FieldValues {
    running: AtomicUsize,
    active: AtomicBool,
    thread: Mutex<Option<ThreadId>>,
}

impl Mirror for Fields {
    fn set_running(&self, threads: usize) {
        self.0.running.store(threads, SeqCst);
    }
    fn set_active(&self, active: bool) {
        self.0.active.store(active, SeqCst);
    }
    fn set_thread(&self, thread: &JoinHandle<()>) {
        *self.0.thread.lock().unwrap() = Some(thread.thread().id());
    }
}

impl Fields {
    fn running(&self) -> usize {
        self.0.running.load(SeqCst)
    }
    fn active(&self) -> bool {
        self.0.active.load(SeqCst)
    }
    fn thread(&self) -> Option<ThreadId> {
        *self.0.thread.lock().unwrap()
    }
}

type Threads = Arc<Reconnects<Fields>>;

fn threads() -> (Threads, Fields) {
    let fields = Fields::default();
    (Arc::new(Reconnects::new(fields.clone())), fields)
}

/// Nobody reaps: the thread stays in the table until a stop or a destroy.
fn no_reaper(_: Threads) {}

/// An attempt that runs until the sender sends or is dropped, and that says
/// which thread it is.
fn parked(threads: &Threads) -> (Sender<()>, ThreadId) {
    let (go, wait) = channel::<()>();
    let (id_out, id) = channel();
    assert!(threads.start(
        move || {
            id_out.send(thread::current().id()).unwrap();
            let _ = wait.recv();
        },
        no_reaper
    ));
    (go, id.recv_timeout(LONG).unwrap())
}

/// Runs `wait` on another thread; the receiver gets a message when it
/// returned.
fn on_another_thread(
    threads: &Threads,
    wait: fn(&Reconnects<Fields>),
) -> (Receiver<()>, JoinHandle<()>) {
    let (done_out, done) = channel();
    let threads = Arc::clone(threads);
    let thread = thread::spawn(move || {
        wait(&threads);
        done_out.send(()).unwrap();
    });
    (done, thread)
}

#[test]
fn a_started_attempt_is_current_and_counted() {
    let (threads, fields) = threads();
    assert!(!fields.active());
    let (go, id) = parked(&threads);
    assert!(fields.active());
    assert_eq!(fields.running(), 1);
    assert_eq!(fields.thread(), Some(id));
    drop(go);
    threads.wait_all();
}

#[test]
fn a_finished_attempt_clears_the_flag_and_counts_until_it_is_joined() {
    let (threads, fields) = threads();
    let (reap_out, reap) = channel();
    assert!(threads.start(|| (), move |threads| reap_out.send(threads).unwrap()));
    let mine = reap.recv_timeout(LONG).unwrap();
    assert!(!fields.active());
    assert_eq!(fields.running(), 1, "finished, but nobody joined it");
    mine.reap();
    assert_eq!(fields.running(), 0);
    mine.reap();
    assert_eq!(fields.running(), 0);
}

#[test]
fn a_stop_waits_for_the_current_attempt_and_joins_it() {
    let (threads, fields) = threads();
    let (go, _) = parked(&threads);
    let (stopped, stop) = on_another_thread(&threads, Reconnects::wait_current);
    assert!(stopped.recv_timeout(MOMENT).is_err(), "the attempt runs");
    drop(go);
    stopped.recv_timeout(LONG).unwrap();
    assert!(!fields.active());
    assert_eq!(fields.running(), 0, "the stop joined it");
    stop.join().unwrap();
}

#[test]
fn a_stop_with_no_attempt_returns() {
    let (threads, fields) = threads();
    threads.wait_current();
    threads.wait_all();
    assert_eq!(fields.running(), 0);
}

#[test]
fn a_stop_on_the_current_attempt_does_not_wait_for_itself() {
    let (threads, fields) = threads();
    let (out, stopped) = channel();
    let inner = Arc::clone(&threads);
    assert!(threads.start(
        move || {
            inner.wait_current();
            out.send(()).unwrap();
        },
        no_reaper
    ));
    stopped.recv_timeout(LONG).unwrap();
    threads.wait_all();
    assert_eq!(fields.running(), 0);
}

/// A failed attempt starts the next one before it returns.
fn attempt_that_starts_the_next(
    threads: &Threads,
    then: impl FnOnce(&Threads) + Send + 'static,
) -> (Sender<()>, Receiver<()>, Sender<()>) {
    let (older_go, older_wait) = channel::<()>();
    let (newer_go, newer_wait) = channel::<()>();
    let (up_out, up) = channel();
    let inner = Arc::clone(threads);
    assert!(threads.start(
        move || {
            assert!(inner.start(
                move || {
                    let _ = newer_wait.recv();
                },
                no_reaper
            ));
            up_out.send(()).unwrap();
            then(&inner);
            let _ = older_wait.recv();
        },
        no_reaper
    ));
    (older_go, up, newer_go)
}

#[test]
fn a_stop_does_not_wait_for_an_older_attempt() {
    let (threads, fields) = threads();
    let (older_go, up, newer_go) = attempt_that_starts_the_next(&threads, |_| ());
    up.recv_timeout(LONG).unwrap();
    assert_eq!(fields.running(), 2);

    drop(newer_go);
    let (stopped, stop) = on_another_thread(&threads, Reconnects::wait_current);
    stopped.recv_timeout(LONG).unwrap();
    assert!(!fields.active());
    assert_eq!(fields.running(), 1, "the older one still runs");

    drop(older_go);
    threads.wait_all();
    assert_eq!(fields.running(), 0);
    stop.join().unwrap();
}

#[test]
fn an_older_attempt_that_ends_leaves_the_flag_of_the_current_one() {
    let (threads, fields) = threads();
    let (older_go, up, newer_go) = attempt_that_starts_the_next(&threads, |_| ());
    up.recv_timeout(LONG).unwrap();
    drop(older_go);
    while fields.running() == 2 {
        threads.reap();
        thread::yield_now();
    }
    assert!(fields.active(), "the newer attempt still runs (#6503)");
    drop(newer_go);
    threads.wait_all();
    assert!(!fields.active());
}

#[test]
fn a_stop_on_an_older_attempt_waits_for_the_current_one() {
    let (threads, fields) = threads();
    let (out, stopped) = channel();
    let (older_go, up, newer_go) = attempt_that_starts_the_next(&threads, move |threads| {
        threads.wait_current();
        out.send(()).unwrap();
    });
    up.recv_timeout(LONG).unwrap();
    assert!(stopped.recv_timeout(MOMENT).is_err());
    drop(newer_go);
    stopped.recv_timeout(LONG).unwrap();
    assert!(!fields.active());
    drop(older_go);
    threads.wait_all();
}

/// The wait is for "no current attempt", not for the thread that was current
/// when the stop came: a stop that waited for that one would never return
/// when it waits for a lock the stop's caller holds.
#[test]
fn a_stop_follows_the_attempt_that_replaced_the_current_one() {
    let (threads, _) = threads();
    let lock = Arc::new(Mutex::new(()));
    let (replaced_out, replaced) = channel();
    let (next_out, next) = channel::<()>();
    let (inner, held) = (Arc::clone(&threads), Arc::clone(&lock));

    let signal_lock = lock.lock().unwrap();
    assert!(threads.start(
        move || {
            let _ = next.recv();
            assert!(inner.start(|| (), no_reaper));
            replaced_out.send(()).unwrap();
            // As the "reconnect" signal of this attempt, whose lock the
            // stopping handler holds.
            drop(held.lock().unwrap());
        },
        no_reaper
    ));
    drop(next_out);
    replaced.recv_timeout(LONG).unwrap();
    threads.wait_current();
    drop(signal_lock);
    threads.wait_all();
}

#[test]
fn a_destroy_waits_for_every_attempt() {
    let (threads, fields) = threads();
    let (older_go, up, newer_go) = attempt_that_starts_the_next(&threads, |_| ());
    up.recv_timeout(LONG).unwrap();
    let (gone, destroy) = on_another_thread(&threads, Reconnects::wait_all);
    drop(newer_go);
    assert!(
        gone.recv_timeout(MOMENT).is_err(),
        "the older one runs (#7015)"
    );
    drop(older_go);
    gone.recv_timeout(LONG).unwrap();
    assert_eq!(fields.running(), 0);
    destroy.join().unwrap();
}

#[test]
fn a_thread_keeps_the_table_alive() {
    let (threads, _) = threads();
    let weak = Arc::downgrade(&threads);
    let (go, wait) = channel::<()>();
    let (reap_out, reap) = channel();
    assert!(threads.start(
        move || {
            let _ = wait.recv();
        },
        move |threads| reap_out.send(threads).unwrap()
    ));
    drop(threads);
    assert!(weak.upgrade().is_some());
    drop(go);
    reap.recv_timeout(LONG).unwrap().wait_all();
}

/// The reaper, a stop and the destroy look at the same finished threads at
/// the same time: `JoinHandle::join()` takes the handle, so a second join of
/// one thread cannot compile, and a thread nobody joined would leave the
/// count above 0.
#[test]
fn many_attempts_are_all_joined_by_whoever_comes_first() {
    for _ in 0..50 {
        let (threads, fields) = threads();
        for _ in 0..4 {
            assert!(threads.start(thread::yield_now, |threads| {
                thread::spawn(move || threads.reap());
            }));
        }
        let (stopped, stop) = on_another_thread(&threads, Reconnects::wait_current);
        threads.wait_all();
        assert_eq!(fields.running(), 0);
        stopped.recv_timeout(LONG).unwrap();
        stop.join().unwrap();
    }
}

#[test]
fn the_guard_lets_one_stop_run() {
    let word = CLongAtomic::new(0);
    let stop = StopWord::new(&word);
    assert!(stop.idle());
    assert!(stop.begin());
    assert_eq!(word.load(SeqCst), STOP_RUNNING);
    assert!(!stop.idle());
    assert!(!stop.begin());
    assert!(!stop.end());
    assert!(stop.idle());
}

#[test]
fn a_forced_stop_is_left_to_the_running_one() {
    let word = CLongAtomic::new(0);
    let stop = StopWord::new(&word);
    assert!(stop.begin());
    assert!(!stop.defer_forced());
    assert_eq!(word.load(SeqCst), STOP_RUNNING | STOP_FORCED_PENDING);
    assert!(stop.end(), "the pending one runs, still guarded");
    assert_eq!(word.load(SeqCst), STOP_RUNNING);
    assert!(!stop.end());
}

#[test]
fn a_forced_stop_that_comes_too_late_takes_the_guard() {
    let word = CLongAtomic::new(0);
    let stop = StopWord::new(&word);
    assert!(stop.defer_forced(), "no stop runs: the caller runs it");
    assert!(stop.end());
    assert!(!stop.end());
}

/// Each forced stop runs, by the running stop or by its own caller, and never
/// two at once.
#[test]
fn no_forced_stop_is_lost_and_none_overlap() {
    let word = Arc::new(CLongAtomic::new(0));
    let inside = Arc::new(AtomicBool::new(false));
    let runs = Arc::new(AtomicUsize::new(0));
    let callers: Vec<_> = (0..8)
        .map(|_| {
            let (word, inside, runs) = (word.clone(), inside.clone(), runs.clone());
            thread::spawn(move || {
                for _ in 0..500 {
                    let stop = StopWord::new(&word);
                    let run = || {
                        assert!(!inside.swap(true, SeqCst), "two stops at once");
                        runs.fetch_add(1, SeqCst);
                        inside.store(false, SeqCst);
                    };
                    let before = runs.load(SeqCst);
                    if stop.begin() {
                        run();
                    } else if !stop.defer_forced() {
                        continue;
                    }
                    while stop.end() {
                        run();
                    }
                    assert!(runs.load(SeqCst) > before);
                }
            })
        })
        .collect();
    for caller in callers {
        caller.join().unwrap();
    }
    assert!(StopWord::new(&word).idle());
}

/// Counts the hand-overs of an output, which a hand-over consumes.
struct Output(Arc<AtomicUsize>);

impl HandOver for Output {
    fn hand_over(self) {
        self.0.fetch_add(1, SeqCst);
    }
}

fn users() -> (Arc<Users<Output>>, Arc<AtomicUsize>, impl Fn() -> Output) {
    let handed = Arc::new(AtomicUsize::new(0));
    let given = Arc::clone(&handed);
    (Arc::default(), handed, move || Output(Arc::clone(&given)))
}

#[test]
fn an_output_without_a_user_is_destroyed_at_once() {
    let (users, handed, output) = users();
    drop(users.call());
    assert!(users.leave_to_last(output()).is_some());
    assert_eq!(handed.load(SeqCst), 0);
}

#[test]
fn the_last_call_to_leave_hands_the_output_over() {
    let (users, handed, output) = users();
    let outer = users.call();
    let inner = users.call();
    assert!(users.leave_to_last(output()).is_none());
    drop(inner);
    assert_eq!(handed.load(SeqCst), 0, "the outer call still runs");
    drop(outer);
    assert_eq!(handed.load(SeqCst), 1);
    drop(users.call());
    assert_eq!(handed.load(SeqCst), 1, "only once");
    assert!(users.leave_to_last(output()).is_some());
}

#[test]
fn a_release_beside_a_call_on_another_thread_leaves_the_output_to_it() {
    let (users, handed, output) = users();
    let (inside, is_inside) = channel();
    let (go, went) = channel::<()>();
    let call = Arc::clone(&users);
    let thread = thread::spawn(move || {
        let _using = call.call();
        inside.send(()).unwrap();
        went.recv().unwrap();
    });
    is_inside.recv_timeout(LONG).unwrap();
    assert!(users.leave_to_last(output()).is_none());
    assert_eq!(handed.load(SeqCst), 0);
    go.send(()).unwrap();
    thread.join().unwrap();
    assert_eq!(handed.load(SeqCst), 1);
}

#[test]
fn an_end_thread_counts_from_before_it_runs() {
    let (users, handed, output) = users();
    let call = users.call();
    users.announce_end_thread();
    assert!(users.leave_to_last(output()).is_none());
    drop(call);
    assert_eq!(handed.load(SeqCst), 0, "the end thread did not run yet");
    let threads = Arc::clone(&users);
    thread::spawn(move || drop(threads.end_thread()))
        .join()
        .unwrap();
    assert_eq!(handed.load(SeqCst), 1);
}

#[test]
fn a_release_beside_an_end_thread_or_an_attempt_destroys_at_once() {
    let (users, _, output) = users();
    users.announce_end_thread();
    assert!(users.leave_to_last(output()).is_some());
}

#[test]
fn a_release_on_the_output_s_own_thread_leaves_it_to_that_thread() {
    for end in [false, true] {
        let (users, handed, output) = users();
        let thread = if end {
            users.end_thread()
        } else {
            users.attempt().unwrap()
        };
        assert!(users.leave_to_last(output()).is_none());
        assert_eq!(handed.load(SeqCst), 0);
        drop(thread);
        assert_eq!(handed.load(SeqCst), 1);
    }
}

#[test]
fn no_attempt_starts_on_an_ending_output() {
    let (users, _, output) = users();
    drop(users.attempt().unwrap());
    let call = users.call();
    assert!(users.leave_to_last(output()).is_none());
    assert!(users.attempt().is_none());
    drop(call);
}

#[test]
fn a_thread_knows_whether_it_is_inside_an_output() {
    let (users, _, _) = users();
    assert!(!inside_any());
    let call = users.call();
    assert!(inside_any());
    assert!(!thread::spawn(inside_any).join().unwrap());
    drop(call);
    assert!(!inside_any());
}

/// Who sent the "stop" of a stop (#7927), in every order the three can come in.
#[test]
fn a_stop_is_answered_once_in_every_order() {
    // The capture ended before the stop looked: the stop answers.
    let answers = Answers::default();
    answers.ask(false);
    assert!(answers.settle(true, || false));
    assert!(!answers.take_owed());
    assert!(!answers.by_plugin());

    // It still ends: the end thread answers, and a late plugin does not.
    let answers = Answers::default();
    answers.ask(false);
    assert!(!answers.settle(true, || true));
    assert!(answers.take_owed());
    assert!(!answers.take_owed());
    assert!(!answers.by_plugin());

    // The plugin comes before the end thread.
    let answers = Answers::default();
    answers.ask(false);
    assert!(!answers.settle(true, || true));
    assert!(answers.by_plugin());
    assert!(!answers.take_owed());

    // The plugin answers inside its stop.
    let answers = Answers::default();
    answers.ask(false);
    assert!(answers.by_plugin());
    assert!(!answers.settle(true, || panic!("nothing to look at")));
    assert!(!answers.take_owed());
}

#[test]
fn an_end_without_a_stop_is_the_plugin_s() {
    let answers = Answers::default();
    assert!(!answers.take_owed());
    assert!(answers.by_plugin());
    assert!(answers.by_plugin());
}

#[test]
fn a_stop_in_progress_keeps_its_answer_and_a_start_forgets_it() {
    let answers = Answers::default();
    answers.ask(false);
    assert!(answers.settle(true, || false));
    answers.ask(true);
    assert!(!answers.settle(true, || false));
    assert!(!answers.by_plugin());
    // Another stop after that one ended.
    answers.ask(false);
    assert!(answers.settle(true, || false));
    answers.started();
    assert!(answers.by_plugin());
}

/// The stop and the end thread race on `active`: one of them answers.
#[test]
fn a_racing_stop_and_end_thread_answer_once() {
    for _ in 0..2000 {
        let answers = Arc::new(Answers::default());
        let active = Arc::new(AtomicBool::new(true));
        answers.ask(false);
        let end = {
            let (answers, active) = (Arc::clone(&answers), Arc::clone(&active));
            thread::spawn(move || {
                active.store(false, SeqCst);
                answers.take_owed()
            })
        };
        let stop = answers.settle(true, || active.load(SeqCst));
        assert_ne!(stop, end.join().unwrap());
    }
}

#[test]
fn a_table_knows_its_own_attempt() {
    let (table, _) = threads();
    let (other, _) = threads();
    assert!(!table.on_attempt());
    let (tx, rx) = channel();
    let (mine, its) = (Arc::clone(&table), Arc::clone(&other));
    assert!(table.start(
        move || tx.send((mine.on_attempt(), its.on_attempt())).unwrap(),
        no_reaper
    ));
    assert_eq!(rx.recv_timeout(LONG), Ok((true, false)));
    table.wait_all();
}

/// #7880: the reconnect begins only when no stop came, and otherwise the "stop"
/// comes once, from whoever is last.
#[test]
fn a_reconnect_after_a_stop_is_refused() {
    let never = || panic!("began after a stop");
    let refused = |finish| Reconnect::Refused { finish };

    let answers = Answers::default();
    let mut begun = false;
    let looked = answers.reconnect(|| begun = true, || panic!("nothing to look at"));
    assert_eq!(looked, Reconnect::Begun);
    assert!(begun);

    // The stop still runs: it finishes, although it saw no reconnect.
    let answers = Answers::default();
    answers.ask(false);
    assert_eq!(answers.reconnect(never, || false), refused(false));
    assert!(answers.settle(false, || false));
    assert!(!answers.by_plugin());

    // It returned, and the capture has ended, or still ends.
    let answers = Answers::default();
    answers.ask(false);
    assert!(!answers.settle(false, || true));
    assert!(!answers.take_owed());
    assert_eq!(answers.reconnect(never, || false), refused(true));
    let answers = Answers::default();
    answers.ask(false);
    assert!(!answers.settle(false, || true));
    assert_eq!(answers.reconnect(never, || true), refused(false));
    assert!(answers.take_owed());

    // The plugin answered it.
    let answers = Answers::default();
    answers.ask(false);
    assert!(answers.by_plugin());
    assert!(!answers.settle(false, || false));
    assert_eq!(answers.reconnect(never, || false), refused(false));

    // The next start may reconnect again.
    answers.started();
    assert_eq!(answers.reconnect(|| (), || false), Reconnect::Begun);
}

/// The reconnect races with a whole stop: the output is reconnecting for the
/// stop to see, or one "stop" is sent.
#[test]
fn a_racing_reconnect_and_stop_miss_nothing() {
    for _ in 0..2000 {
        let answers = Arc::new(Answers::default());
        let reconnecting = Arc::new(AtomicBool::new(false));
        let drop = {
            let (answers, reconnecting) = (Arc::clone(&answers), Arc::clone(&reconnecting));
            thread::spawn(move || answers.reconnect(|| reconnecting.store(true, SeqCst), || false))
        };
        answers.ask(false);
        let seen = reconnecting.load(SeqCst);
        let by_stop = answers.settle(seen, || false);
        match drop.join().unwrap() {
            Reconnect::Begun => assert!(seen && by_stop),
            Reconnect::Refused { finish } => assert!(!seen && (by_stop != finish)),
        }
    }
}

/// A start needs only the stopping event, so it can come while the plugin is
/// still inside its stop. The plugin answered: the stop sends nothing more, and
/// the new start owes and inherits nothing.
#[test]
fn a_start_during_an_answered_stop_gets_no_stop() {
    for active in [false, true] {
        let answers = Answers::default();
        answers.ask(false);
        assert!(answers.by_plugin());
        answers.started();
        assert!(!answers.settle(true, || active));
        assert!(!answers.take_owed());
        assert!(answers.by_plugin());
        assert_eq!(answers.reconnect(|| (), || false), Reconnect::Begun);
    }
}

/// The end thread signalled the event and nobody answered: the stop still gets
/// its "stop", and leaves it to no thread of the new capture.
#[test]
fn a_start_during_an_unanswered_stop_leaves_it_its_stop() {
    for active in [false, true] {
        let answers = Answers::default();
        answers.ask(false);
        answers.started();
        assert!(answers.settle(true, || active));
        assert!(!answers.take_owed());
        assert!(answers.by_plugin());
        assert_eq!(answers.reconnect(|| (), || false), Reconnect::Begun);
    }
}

/// Until the stop settles, its own thread speaks for it and every other one for
/// the capture that was started since.
#[test]
fn a_running_stop_and_a_new_start_keep_apart() {
    let elsewhere = |answers: &Arc<Answers>, call: fn(&Answers) -> bool| {
        let answers = Arc::clone(answers);
        thread::spawn(move || call(&answers)).join().unwrap()
    };
    let begins = |answers: &Answers| {
        answers.reconnect(|| (), || panic!("asked for the new capture")) == Reconnect::Begun
    };

    // The new capture ends on another thread, and that is not the old answer.
    let answers = Arc::new(Answers::default());
    answers.ask(false);
    assert!(elsewhere(&answers, |a| {
        a.started();
        a.by_plugin()
    }));
    assert!(elsewhere(&answers, begins));
    // The plugin's late answer inside its stop is.
    assert!(answers.by_plugin());
    assert!(!answers.settle(true, || panic!("asked for the new capture")));

    // The plugin drops the connection inside its stop.
    let answers = Arc::new(Answers::default());
    answers.ask(false);
    elsewhere(&answers, |a| {
        a.started();
        true
    });
    assert!(!begins(&answers));
    assert!(answers.settle(false, || panic!("asked for the new capture")));
    assert!(begins(&answers));

    // A handler of the stop starts the output, on the stop's thread.
    let answers = Arc::new(Answers::default());
    answers.ask(false);
    assert!(answers.by_plugin());
    answers.started();
    assert!(begins(&answers));
    assert!(!answers.settle(true, || panic!("asked for the new capture")));
}

/// A start that came before the stop reset the event is stopped as well: one
/// "stop" for both, from the end thread while the capture ends.
#[test]
fn a_start_before_the_event_is_reset_is_stopped_too() {
    let answers = Answers::default();
    answers.ask(false);
    answers.started();
    answers.resets_event(false);
    assert!(!answers.settle(true, || true));
    assert!(answers.take_owed());
    assert!(!answers.by_plugin());
}

/// A stop between the end of a capture and its first reconnect (#8048): the
/// reconnect sees it and does not start, and the "stop" is sent once, by the
/// reconnect or by the end thread, whichever finds the capture ended.
#[test]
fn a_stop_before_a_first_reconnect_is_the_reconnect_s() {
    for ending in [false, true] {
        let answers = Answers::default();
        answers.reconnect_coming();
        assert!(answers.stop_before_reconnect());
        let mut begun = false;
        let result = answers.reconnect(|| begun = true, || ending);
        assert_eq!(result, Reconnect::Refused { finish: !ending });
        assert!(!begun);
        assert_eq!(answers.take_owed(), ending);
        assert!(!answers.take_owed());
    }
}

/// Without a coming reconnect the stop of an idle output records nothing,
/// and one that comes after the reconnect looked is too late: the output is
/// then reconnecting, and the stop stops that (#8048).
#[test]
fn only_a_coming_reconnect_takes_an_idle_stop() {
    let answers = Answers::default();
    assert!(!answers.stop_before_reconnect());
    let mut begun = false;
    assert_eq!(
        answers.reconnect(|| begun = true, || false),
        Reconnect::Begun
    );
    assert!(begun);

    let answers = Answers::default();
    answers.reconnect_coming();
    assert_eq!(answers.reconnect(|| {}, || false), Reconnect::Begun);
    assert!(!answers.stop_before_reconnect());

    // A start forgets a reconnect that never looked.
    let answers = Answers::default();
    answers.reconnect_coming();
    answers.started();
    assert!(!answers.stop_before_reconnect());
}

/// The stop and the reconnect race (#8048): either the reconnect begins and
/// the stop then sees it marked, or it is refused, never neither.
#[test]
fn a_racing_idle_stop_and_reconnect_never_both_miss() {
    for _ in 0..2000 {
        let answers = Arc::new(Answers::default());
        let reconnecting = Arc::new(AtomicBool::new(false));
        answers.reconnect_coming();
        let reconnect = {
            let (answers, reconnecting) = (Arc::clone(&answers), Arc::clone(&reconnecting));
            thread::spawn(move || answers.reconnect(|| reconnecting.store(true, SeqCst), || false))
        };
        let taken = answers.stop_before_reconnect() || reconnecting.load(SeqCst);
        let result = reconnect.join().unwrap();
        assert!(taken, "{result:?}");
        assert_eq!(result == Reconnect::Begun, reconnecting.load(SeqCst));
    }
}

// The reason a "stop" carries (#7884).

const SUCCESS: i32 = 0;
const ERROR: i32 = -4;
const DISCONNECTED: i32 = -5;
const NO_SPACE: i32 = -7;

/// `output->stop_code`, shared by the threads of a test.
#[derive(Default)]
struct Field(AtomicI32);

impl StopCodeField for &Field {
    fn get(&mut self) -> i32 {
        self.0.load(SeqCst)
    }
    fn set(&mut self, value: i32) {
        self.0.store(value, SeqCst);
    }
}

#[test]
fn a_stop_takes_the_last_stored_reason_once() {
    let code = StopCode::default();
    let mut field = &Field::default();
    assert_eq!(code.take(&mut field), SUCCESS);
    code.store(&mut field, NO_SPACE);
    assert_eq!(field.0.load(SeqCst), NO_SPACE);
    assert_eq!(code.take(&mut field), NO_SPACE);
    // taken, and the field reset: the next "stop" has none
    assert_eq!(field.0.load(SeqCst), SUCCESS);
    assert_eq!(code.take(&mut field), SUCCESS);
    // a later error replaces an earlier one, as in the C
    code.store(&mut field, DISCONNECTED);
    code.store(&mut field, ERROR);
    assert_eq!(code.take(&mut field), ERROR);
}

#[test]
fn a_waiting_error_outlives_a_forced_stop_and_a_success_answer() {
    let code = StopCode::default();
    let mut field = &Field::default();
    code.store(&mut field, ERROR);
    code.clear(&mut field);
    code.store(&mut field, SUCCESS);
    assert_eq!(code.take(&mut field), ERROR);
}

#[test]
fn an_error_after_a_forced_stop_is_the_reason() {
    let code = StopCode::default();
    let mut field = &Field::default();
    code.clear(&mut field);
    code.store(&mut field, ERROR);
    assert_eq!(code.take(&mut field), ERROR);
}

/// The plugin's "disconnected" went to a reconnect: the user's stop that the
/// plugin answers with success says success, as in the C.
#[test]
fn an_error_a_reconnect_took_on_does_not_wait_for_a_stop() {
    let code = StopCode::default();
    let mut field = &Field::default();
    code.store(&mut field, DISCONNECTED);
    code.reconnect(&mut field, DISCONNECTED);
    assert_eq!(field.0.load(SeqCst), DISCONNECTED);
    code.store(&mut field, SUCCESS);
    assert_eq!(code.take(&mut field), SUCCESS);
    // a forced stop clears it the same way
    code.store(&mut field, DISCONNECTED);
    code.reconnect(&mut field, DISCONNECTED);
    code.clear(&mut field);
    assert_eq!(code.take(&mut field), SUCCESS);
}

#[test]
fn a_stop_s_own_success_outlives_a_reconnect_attempt() {
    let code = StopCode::default();
    let mut field = &Field::default();
    code.store(&mut field, DISCONNECTED);
    code.succeed(&mut field);
    // the reconnect thread's next attempt, between the store and the read
    code.reconnect(&mut field, DISCONNECTED);
    code.store(&mut field, DISCONNECTED);
    code.store(&mut field, ERROR);
    code.clear(&mut field);
    assert_eq!(field.0.load(SeqCst), SUCCESS);
    assert_eq!(code.take(&mut field), SUCCESS);
    // taken: the next stop's reason is stored again
    code.store(&mut field, DISCONNECTED);
    assert_eq!(code.take(&mut field), DISCONNECTED);
}

/// A second error stored right after a "stop" took the first is the next
/// "stop"'s reason: nothing resets the field after the take.
#[test]
fn an_error_right_after_a_take_is_the_next_reason() {
    let code = StopCode::default();
    let mut field = &Field::default();
    code.store(&mut field, ERROR);
    assert_eq!(code.take(&mut field), ERROR);
    code.store(&mut field, NO_SPACE);
    code.clear(&mut field);
    assert_eq!(code.take(&mut field), NO_SPACE);
}

#[test]
fn a_start_leaves_no_reason() {
    let code = StopCode::default();
    let mut field = &Field::default();
    code.store(&mut field, ERROR);
    code.start(&mut field);
    assert_eq!(field.0.load(SeqCst), SUCCESS);
    assert_eq!(code.take(&mut field), SUCCESS);
    code.succeed(&mut field);
    code.start(&mut field);
    code.store(&mut field, NO_SPACE);
    assert_eq!(code.take(&mut field), NO_SPACE);
}

/// A stop's success and a reconnect attempt's "disconnected" on two threads:
/// whatever the order, the "stop" read after the success carries it.
#[test]
fn a_racing_reconnect_attempt_never_replaces_a_stop_s_success() {
    for _ in 0..200 {
        let code = Arc::new(StopCode::default());
        let field = Arc::new(Field::default());
        code.store(&mut &*field, DISCONNECTED);
        let attempt = {
            let code = Arc::clone(&code);
            let field = Arc::clone(&field);
            thread::spawn(move || {
                for _ in 0..50 {
                    code.reconnect(&mut &*field, DISCONNECTED);
                }
            })
        };
        code.succeed(&mut &*field);
        assert_eq!(code.take(&mut &*field), SUCCESS);
        attempt.join().unwrap();
    }
}

/// #8298: the start or the destroy after a stop of an idle output is told once
/// that nothing ends it. A stop of a running output, or a start, takes it back.
#[test]
fn an_idle_stop_has_no_end() {
    let stop = |answers: &Answers, idle: bool| {
        answers.ask(false);
        answers.resets_event(idle);
        assert!(!answers.settle(false, || false));
    };
    let answers = Answers::default();
    assert!(!answers.has_no_end());

    stop(&answers, true);
    // Forced again while it is in progress: it does not reset the event.
    answers.ask(true);
    assert!(!answers.settle(false, || false));
    assert!(answers.has_no_end());
    assert!(!answers.has_no_end());

    stop(&answers, true);
    answers.started();
    assert!(!answers.has_no_end());

    stop(&answers, true);
    stop(&answers, false);
    assert!(!answers.has_no_end());

    // The connection dropped, and the reconnect has not looked yet (#8048).
    answers.reconnect_coming();
    stop(&answers, true);
    assert!(!answers.has_no_end());
}
