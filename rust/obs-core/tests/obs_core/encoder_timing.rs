//! The owner of an encoder's pairing and start times
//! (`obs_core::ffi::encoder_timing`, #7706) on a C encoder: each side reads what
//! the other stored, and a paired encoder gets a start time only once its flag is
//! set. What the media threads, the shutdown and the pairing do with them is
//! compared with the original C in `obs-output` and `obs-encoder`.

use std::cell::Cell;
use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicBool, Ordering};

use obs_core::ffi::encoder_timing::{EncoderTiming, PairedTiming, read_announced};

unsafe extern "C" {
    fn oracle_encoder_timing_new() -> *mut c_void;
    fn oracle_encoder_timing_delete(encoder: *mut c_void);
    fn oracle_encoder_timing_values(encoder: *mut c_void, values: *mut u64, write: bool);
    fn oracle_encoder_timing_push(encoder: *mut c_void, weak: *mut c_void);
    fn oracle_encoder_timing_num(encoder: *const c_void) -> usize;
    fn oracle_encoder_timing_has_array(encoder: *const c_void) -> bool;
    fn oracle_encoder_timing_at(encoder: *const c_void, idx: usize) -> *mut c_void;
}

/// An encoder that this thread alone reaches.
struct Encoder(NonNull<c_void>);

impl Encoder {
    fn new() -> Self {
        // SAFETY: a plain allocation, freed in drop.
        Self(NonNull::new(unsafe { oracle_encoder_timing_new() }).unwrap())
    }
    fn own(&self) -> EncoderTiming {
        // SAFETY: a live encoder without a connection, on its only thread.
        unsafe { EncoderTiming::of(self.0) }
    }
    fn paired(&self) -> PairedTiming {
        // SAFETY: a live encoder that outlives the value in every test.
        unsafe { PairedTiming::of(self.0) }
    }
    /// `first_received`, `first_raw_ts`, `start_ts_set`, `start_ts` as C reads
    /// them.
    fn values(&self) -> [u64; 4] {
        let mut values = [0; 4];
        // SAFETY: a live encoder, and four values for C to fill.
        unsafe { oracle_encoder_timing_values(self.0.as_ptr(), values.as_mut_ptr(), false) };
        values
    }
    fn set_values(&self, mut values: [u64; 4]) {
        // SAFETY: a live encoder, and four values for C to read.
        unsafe { oracle_encoder_timing_values(self.0.as_ptr(), values.as_mut_ptr(), true) };
    }
    fn list(&self) -> Vec<usize> {
        // SAFETY: a live encoder, and indexes below its count.
        unsafe {
            (0..oracle_encoder_timing_num(self.0.as_ptr()))
                .map(|idx| oracle_encoder_timing_at(self.0.as_ptr(), idx).addr())
                .collect()
        }
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: a live test encoder, freed once.
        unsafe { oracle_encoder_timing_delete(self.0.as_ptr()) }
    }
}

/// A weak reference that is only stored and compared.
fn weak(id: usize) -> NonNull<c_void> {
    NonNull::new(ptr::without_provenance_mut(id * 8)).unwrap()
}

const RAW: u64 = u64::MAX - 1;
const START: u64 = u64::MAX - 2;

#[test]
fn the_owner_reads_what_c_stored() {
    let encoder = Encoder::new();
    let own = encoder.own();
    assert!(!own.first_received());
    encoder.set_values([1, RAW, 1, START]);
    assert!(own.first_received());
    assert_eq!(own.first_raw_ts(), RAW);
    assert_eq!(own.start_ts(), START);
}

#[test]
fn c_reads_each_stored_value_and_no_other_changes() {
    let encoder = Encoder::new();
    let own = encoder.own();
    own.set_first_raw_ts(RAW);
    assert_eq!(encoder.values(), [0, RAW, 0, 0]);
    own.mark_first_received();
    assert_eq!(encoder.values(), [1, RAW, 0, 0]);
    own.set_start_ts(START);
    assert_eq!(encoder.values(), [1, RAW, 0, START]);
    own.mark_start_ts_set();
    assert_eq!(encoder.values(), [1, RAW, 1, START]);
}

#[test]
fn a_paired_encoder_gets_a_start_time_only_with_its_flag() {
    let encoder = Encoder::new();
    let paired = encoder.paired();
    encoder.set_values([0, RAW, 0, START]);
    assert_eq!((paired.first_raw_ts(), paired.start_ts()), (None, None));
    encoder.set_values([1, RAW, 0, START]);
    assert_eq!(
        (paired.first_raw_ts(), paired.start_ts()),
        (Some(RAW), None)
    );
    encoder.set_values([0, RAW, 1, START]);
    assert_eq!(
        (paired.first_raw_ts(), paired.start_ts()),
        (None, Some(START))
    );
    // A first frame can come at 0; a start at 0 is none.
    encoder.set_values([1, 0, 1, 0]);
    assert_eq!((paired.first_raw_ts(), paired.start_ts()), (Some(0), None));
}

#[test]
fn a_reset_clears_the_flags_and_the_start_and_keeps_the_rest() {
    let encoder = Encoder::new();
    encoder.set_values([1, RAW, 1, START]);
    let own = encoder.own();
    // SAFETY: no connection, and this thread alone reaches the encoder.
    unsafe { own.push_paired(weak(1)) };
    own.reset();
    assert_eq!(encoder.values(), [0, RAW, 0, 0]);
    assert_eq!(own.paired_count(), 1);
}

#[test]
fn both_sides_share_the_list_of_paired_encoders() {
    let encoder = Encoder::new();
    let own = encoder.own();
    assert_eq!((own.paired_count(), own.paired(0)), (0, None));
    // SAFETY: C stores the pointer only; then as above.
    unsafe {
        oracle_encoder_timing_push(encoder.0.as_ptr(), weak(1).as_ptr());
        own.push_paired(weak(2));
        own.push_paired(weak(3));
    }
    assert_eq!(encoder.list(), [8, 16, 24]);
    assert_eq!(own.paired_count(), 3);
    assert_eq!(own.paired(0), Some(weak(1)));
    assert_eq!(own.paired(2), Some(weak(3)));
    assert_eq!(own.paired(3), None);
    // SAFETY: as above; the references are not real.
    unsafe { own.free_paired() };
    assert_eq!((own.paired_count(), own.paired(0)), (0, None));
    // SAFETY: a live test encoder.
    assert!(!unsafe { oracle_encoder_timing_has_array(encoder.0.as_ptr()) });
}

/// #7094: the encoder shuts down while a paired one reads its start. The time
/// it read is from before the shutdown, so it does not count.
#[test]
fn a_shutdown_during_the_read_counts_as_no_start() {
    let set = Cell::new(true);
    let checks = Cell::new(0);
    let flag = || {
        checks.set(checks.get() + 1);
        set.get()
    };
    assert_eq!(read_announced(flag, || START), Some(START));
    assert_eq!(checks.get(), 2, "before and after the read");
    assert_eq!(
        read_announced(flag, || {
            set.set(false);
            START
        }),
        None
    );
    checks.set(0);
    assert_eq!(
        read_announced(flag, || panic!("read without the flag")),
        None
    );
    assert_eq!(checks.get(), 1);
}

/// An encoder that starts and shuts down over and over, and a paired one that
/// asks for its start on another thread: it only ever gets a time that was set.
#[test]
fn a_paired_encoder_never_gets_a_time_that_was_not_set() {
    const STARTS: u64 = 20_000;
    let encoder = Encoder::new();
    let paired = encoder.paired();
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let done = &done;
        let reader = scope.spawn(move || {
            while !done.load(Ordering::Relaxed) {
                if let Some(start) = paired.start_ts() {
                    assert!((1..=STARTS).contains(&start), "{start}");
                }
            }
        });
        let own = encoder.own();
        for start in 1..=STARTS {
            own.set_start_ts(start);
            own.mark_start_ts_set();
            own.reset();
        }
        done.store(true, Ordering::Relaxed);
        reader.join().unwrap();
    });
}
