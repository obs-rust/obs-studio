//! Tier 1 for `apply_monitoring_deduplication()` /
//! `set_monitoring_duplication_source()` (#6459): the safe core over a
//! recorder, and the shim bodies over recording [`Calls`] on real calldata.
//! The handler queues exactly one audio task with the calldata's source
//! (NULL when there is none, or it has another size), never waiting; the
//! task stores its parameter, NULL included, and queues nothing.
use core::ffi::{c_int, c_void};
use core::ptr;

use obs_callback::ffi::calldata::{calldata, calldata_set_data};
use obs_core::audio_monitoring_dedup::{Dedup, apply, store};
use obs_core::ffi::audio_monitoring_dedup::{
    Calls, apply_monitoring_deduplication_with, calldata_source,
    set_monitoring_duplication_source_with,
};
use obs_core::ffi::task_queue::ObsTask;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Queue(u8),
    Store(u8),
}

#[derive(Default)]
struct Recorder(Vec<Event>);

impl Dedup for Recorder {
    type Source = u8;
    fn queue_store(&mut self, source: u8) {
        self.0.push(Event::Queue(source));
    }
    fn store(&mut self, source: u8) {
        self.0.push(Event::Store(source));
    }
}

#[test]
fn apply_queues_the_store_once() {
    for source in [0, 1, 7, u8::MAX] {
        let mut r = Recorder::default();
        apply(&mut r, source);
        assert_eq!(r.0, [Event::Queue(source)]);
    }
}

#[test]
fn store_stores_and_queues_nothing() {
    for source in [0, 1, 7, u8::MAX] {
        let mut r = Recorder::default();
        store(&mut r, source);
        assert_eq!(r.0, [Event::Store(source)]);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    Queued(c_int, usize, usize, bool),
    Set(usize),
}

#[derive(Default)]
struct Calling(Vec<Call>);

impl Calls for Calling {
    unsafe fn queue_task(
        &mut self,
        task_type: c_int,
        task: ObsTask,
        param: *mut c_void,
        wait: bool,
    ) {
        let task = task.map_or(0, |f| f as usize);
        self.0
            .push(Call::Queued(task_type, task, param as usize, wait));
    }
    unsafe fn set_source(&mut self, source: *mut c_void) {
        self.0.push(Call::Set(source as usize));
    }
}

unsafe extern "C" fn marker_task(_param: *mut c_void) {}

/// A fixed calldata, as `calldata_init_fixed()` leaves it, over `stack`.
fn fixed(stack: &mut [u8; 128]) -> calldata {
    calldata {
        stack: stack.as_mut_ptr(),
        size: size_of::<usize>(),
        capacity: stack.len(),
        fixed: true,
    }
}

fn set(data: &mut calldata, name: &core::ffi::CStr, bytes: &[u8]) {
    // SAFETY: a live fixed calldata; the name is NUL-terminated and the
    // value readable for its length.
    unsafe { calldata_set_data(data, name.as_ptr(), bytes.as_ptr().cast(), bytes.len()) };
}

fn with_source(stack: &mut [u8; 128], source: usize) -> calldata {
    let mut data = fixed(stack);
    set(&mut data, c"source", &source.to_ne_bytes());
    data
}

fn task() -> ObsTask {
    Some(marker_task)
}

fn queued(source: usize) -> Call {
    Call::Queued(2, marker_task as *const () as usize, source, false)
}

#[test]
fn handler_queues_the_calldata_source_on_the_audio_thread() {
    for source in [0x1000_usize, 0x5a5a, usize::MAX, 0] {
        let mut stack = [0_u8; 128];
        let data = with_source(&mut stack, source);
        let mut calls = Calling::default();
        // SAFETY: a live calldata; the recorder needs no core.
        unsafe { apply_monitoring_deduplication_with(&mut calls, task(), &data) };
        assert_eq!(calls.0, [queued(source)], "source {source:#x}");
    }
}

#[test]
fn handler_reads_the_source_among_other_parameters() {
    let mut stack = [0_u8; 128];
    let mut data = fixed(&mut stack);
    set(&mut data, c"mixers", &3_i64.to_ne_bytes());
    set(&mut data, c"source", &0x2000_usize.to_ne_bytes());
    set(&mut data, c"other", &0x3000_usize.to_ne_bytes());
    let mut calls = Calling::default();
    // SAFETY: as above.
    unsafe { apply_monitoring_deduplication_with(&mut calls, task(), &data) };
    assert_eq!(calls.0, [queued(0x2000)]);
}

#[test]
fn handler_queues_null_without_a_pointer_sized_source() {
    let mut empty_stack = [0_u8; 128];
    let empty = fixed(&mut empty_stack);
    let mut short_stack = [0_u8; 128];
    let mut short = fixed(&mut short_stack);
    set(&mut short, c"source", &7_u16.to_ne_bytes());
    let mut other_stack = [0_u8; 128];
    let mut other = fixed(&mut other_stack);
    set(&mut other, c"sources", &0x4000_usize.to_ne_bytes());
    for data in [&empty, &short, &other] {
        let mut calls = Calling::default();
        // SAFETY: as above.
        unsafe { apply_monitoring_deduplication_with(&mut calls, task(), data) };
        assert_eq!(calls.0, [queued(0)]);
    }
    let mut calls = Calling::default();
    // SAFETY: a NULL calldata reads as no parameters.
    unsafe { apply_monitoring_deduplication_with(&mut calls, task(), ptr::null()) };
    assert_eq!(calls.0, [queued(0)]);
}

#[test]
fn calldata_source_reads_the_pointer() {
    let mut stack = [0_u8; 128];
    let data = with_source(&mut stack, 0x6000);
    // SAFETY: a live calldata.
    assert_eq!(unsafe { calldata_source(&data) } as usize, 0x6000);
    // SAFETY: NULL is allowed.
    assert!(unsafe { calldata_source(ptr::null()) }.is_null());
}

#[test]
fn task_stores_its_parameter() {
    for source in [0x1000_usize, usize::MAX, 0] {
        let mut calls = Calling::default();
        // SAFETY: the recorder needs no core.
        unsafe { set_monitoring_duplication_source_with(&mut calls, source as *mut c_void) };
        assert_eq!(calls.0, [Call::Set(source)]);
    }
}
