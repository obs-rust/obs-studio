//! The run-time check of the graphics lock order (#7690). Every test thread
//! has its own counts, so the cases do not see each other.
use obs_util::lock_order::{Lock, Reports, Violation, locked, run_filter, unlocked, violation};
use std::ffi::c_void;
use std::ptr::NonNull;

fn held(async_mutex: bool, filter_mutex: bool, filter: Option<&str>) -> Option<Violation> {
    Some(Violation {
        async_mutex,
        filter_mutex,
        filter: filter.map(str::to_owned),
    })
}

/// A filter that is its own name.
fn filter(name: &'static &'static str) -> NonNull<c_void> {
    NonNull::from(name).cast()
}

fn name(filter: NonNull<c_void>) -> String {
    // SAFETY: `filter()` made it from a `&'static &'static str`.
    unsafe { filter.cast::<&'static str>().read() }.to_owned()
}

static OUTER: &str = "outer_filter";
static INNER: &str = "inner_filter";

#[test]
fn a_thread_without_locks_may_enter() {
    assert_eq!(violation(), None);
}

#[test]
fn each_lock_counts_until_its_last_unlock() {
    locked(Lock::Async);
    locked(Lock::Async);
    unlocked(Lock::Async);
    assert_eq!(violation(), held(true, false, None), "still held once");
    locked(Lock::Filter);
    assert_eq!(violation(), held(true, true, None));
    unlocked(Lock::Async);
    assert_eq!(violation(), held(false, true, None));
    unlocked(Lock::Filter);
    assert_eq!(violation(), None);
}

#[test]
fn an_unlock_without_a_lock_does_not_hide_the_next_lock() {
    unlocked(Lock::Filter);
    locked(Lock::Filter);
    assert_eq!(violation(), held(false, true, None));
    unlocked(Lock::Filter);
    assert_eq!(violation(), None);
}

#[test]
fn another_threads_locks_do_not_count() {
    locked(Lock::Async);
    let other = std::thread::spawn(violation).join().unwrap();
    unlocked(Lock::Async);
    assert_eq!(other, None);
}

#[test]
fn a_violation_names_the_filter_that_runs() {
    locked(Lock::Filter);
    run_filter(filter(&OUTER), name, || {
        assert_eq!(violation(), held(false, true, Some(OUTER)));
        run_filter(filter(&INNER), name, || {
            assert_eq!(violation(), held(false, true, Some(INNER)));
        });
        assert_eq!(
            violation(),
            held(false, true, Some(OUTER)),
            "the outer filter runs on"
        );
    });
    assert_eq!(violation(), held(false, true, None), "no filter runs");
    unlocked(Lock::Filter);
}

#[test]
fn a_filter_without_the_locks_may_enter() {
    run_filter(filter(&OUTER), name, || assert_eq!(violation(), None));
}

#[test]
fn a_panic_in_the_callback_does_not_leave_the_filter_behind() {
    let result =
        std::panic::catch_unwind(|| run_filter(filter(&OUTER), name, || panic!("callback")));
    assert!(result.is_err());
    locked(Lock::Filter);
    assert_eq!(violation(), held(false, true, None));
    unlocked(Lock::Filter);
}

#[test]
fn each_filter_id_is_reported_once() {
    let reports = Reports::new();
    let outer = held(true, true, Some(OUTER)).unwrap();
    let inner = held(true, true, Some(INNER)).unwrap();
    let none = held(true, false, None).unwrap();
    assert!(reports.first(&outer));
    assert!(!reports.first(&outer));
    assert!(reports.first(&inner), "another filter gets its own line");
    assert!(reports.first(&none));
    assert!(!reports.first(&held(false, true, None).unwrap()));
}

#[test]
fn the_message_names_the_filter_and_the_locks() {
    let text = held(true, true, Some(OUTER)).unwrap().to_string();
    assert!(text.contains("'outer_filter'"), "{text}");
    assert!(text.contains("async_mutex and filter_mutex"), "{text}");
    assert!(text.contains("video_tick or video_render"), "{text}");
    let text = held(true, false, None).unwrap().to_string();
    assert!(text.contains("holds async_mutex of a source"), "{text}");
    let text = held(false, true, None).unwrap().to_string();
    assert!(text.contains("holds filter_mutex of a source"), "{text}");
}
