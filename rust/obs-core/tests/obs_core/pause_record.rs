//! The owner of a pause record (`obs_core::ffi::pause_record`, #7706) on a C
//! encoder and a C output: each side reads what the other stored, and the record's
//! own mutex is held for exactly as long as the value lives. What the pause checks
//! and the pause bodies do with the times is compared with the original C in
//! `obs-output`.

use std::ffi::c_void;
use std::ptr::NonNull;

use obs_core::ffi::pause_record::{PausePtr, PauseRecord};

unsafe extern "C" {
    fn oracle_pause_record_owner_new(output: bool) -> *mut c_void;
    fn oracle_pause_record_owner_delete(owner: *mut c_void, output: bool);
    fn oracle_pause_record_in(owner: *mut c_void, output: bool) -> *mut c_void;
    fn oracle_pause_record_values(pause: *mut c_void, values: *mut u64, write: bool);
    fn oracle_pause_record_is_locked(pause: *mut c_void) -> bool;
}

/// An encoder, or an output, with a pause record.
struct Owner {
    ptr: NonNull<c_void>,
    output: bool,
}

// SAFETY: the tests touch the record under its mutex, or from one thread.
unsafe impl Sync for Owner {}

impl Owner {
    fn new(output: bool) -> Self {
        Self {
            // SAFETY: a plain allocation, freed in drop.
            ptr: NonNull::new(unsafe { oracle_pause_record_owner_new(output) }).unwrap(),
            output,
        }
    }
    fn lock(&self) -> PauseRecord {
        // SAFETY: a live owner; no test locks twice on one thread.
        unsafe {
            PauseRecord::lock(if self.output {
                PausePtr::of_output(self.ptr)
            } else {
                PausePtr::of_encoder(self.ptr)
            })
        }
    }
    /// The record as C finds it in the struct.
    fn record(&self) -> *mut c_void {
        // SAFETY: a live owner of this kind.
        unsafe { oracle_pause_record_in(self.ptr.as_ptr(), self.output) }
    }
    /// `last_video_ts`, `ts_start`, `ts_end`, `ts_offset` as C reads them.
    fn values(&self) -> [u64; 4] {
        let mut values = [0; 4];
        // SAFETY: a live record, and four values for C to fill.
        unsafe { oracle_pause_record_values(self.record(), values.as_mut_ptr(), false) };
        values
    }
    fn set_values(&self, mut values: [u64; 4]) {
        // SAFETY: a live record, and four values for C to read.
        unsafe { oracle_pause_record_values(self.record(), values.as_mut_ptr(), true) };
    }
    /// Whether any thread holds the mutex, asked on a thread of its own.
    fn is_locked(&self) -> bool {
        std::thread::scope(|scope| {
            scope
                // SAFETY: a live record.
                .spawn(|| unsafe { oracle_pause_record_is_locked(self.record()) })
                .join()
                .unwrap()
        })
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: a live test owner whose mutex nobody holds, freed once.
        unsafe { oracle_pause_record_owner_delete(self.ptr.as_ptr(), self.output) }
    }
}

const TIMES: [u64; 4] = [u64::MAX - 1, u64::MAX - 2, u64::MAX - 3, u64::MAX - 4];

#[test]
fn the_owner_reads_what_c_stored() {
    for output in [false, true] {
        let owner = Owner::new(output);
        owner.set_values(TIMES);
        let pause = owner.lock();
        assert_eq!(
            [
                pause.last_video_ts(),
                pause.start(),
                pause.end(),
                pause.offset()
            ],
            TIMES
        );
    }
}

#[test]
fn c_reads_each_stored_time_and_no_other_changes() {
    for output in [false, true] {
        let owner = Owner::new(output);
        let mut pause = owner.lock();
        pause.set_last_video_ts(1);
        assert_eq!(owner.values(), [1, 0, 0, 0]);
        pause.set_start(2);
        assert_eq!(owner.values(), [1, 2, 0, 0]);
        pause.set_end(3);
        assert_eq!(owner.values(), [1, 2, 3, 0]);
        pause.set_offset(4);
        assert_eq!(owner.values(), [1, 2, 3, 4]);
    }
}

#[test]
fn the_mutex_is_held_while_the_value_lives() {
    for output in [false, true] {
        let owner = Owner::new(output);
        assert!(!owner.is_locked());
        let pause = owner.lock();
        assert!(owner.is_locked());
        drop(pause);
        assert!(!owner.is_locked());
    }
}

/// Four threads add to the same time: with the mutex, no step gets lost.
#[test]
fn threads_take_turns() {
    const STEPS: u64 = 2_000;
    let owner = Owner::new(false);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..STEPS {
                    let mut pause = owner.lock();
                    let offset = pause.offset();
                    pause.set_offset(offset + 1);
                }
            });
        }
    });
    assert_eq!(owner.values()[3], 4 * STEPS);
}
