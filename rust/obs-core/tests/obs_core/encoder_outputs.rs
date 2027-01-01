//! The owner of an encoder's output list (`obs_core::ffi::encoder_outputs`, #7706)
//! on a C encoder: each side reads what the other stored, and the encoder's own
//! mutex is held for exactly as long as the value lives. What the callers do with
//! the list is compared with the original C in `obs-encoder` and `obs-output`.

use std::ffi::c_void;
use std::ptr::{NonNull, null_mut};

use obs_core::ffi::encoder_outputs::{EncoderOutputs, OutputPtr};

unsafe extern "C" {
    fn oracle_encoder_outputs_new() -> *mut c_void;
    fn oracle_encoder_outputs_delete(encoder: *mut c_void);
    fn oracle_encoder_outputs_push(encoder: *mut c_void, output: *mut c_void);
    fn oracle_encoder_outputs_get(
        encoder: *mut c_void,
        outputs: *mut *mut c_void,
        max: usize,
    ) -> usize;
    fn oracle_encoder_outputs_is_locked(encoder: *mut c_void) -> bool;
}

struct Encoder(NonNull<c_void>);

// SAFETY: the tests change the list under the mutex, or from one thread.
unsafe impl Sync for Encoder {}

/// Output number `n`: an address that nobody reads.
fn output(n: usize) -> OutputPtr {
    NonNull::new(std::ptr::without_provenance_mut(16 * (n + 1))).unwrap()
}

impl Encoder {
    fn new() -> Self {
        // SAFETY: a plain allocation, freed in drop.
        Self(NonNull::new(unsafe { oracle_encoder_outputs_new() }).unwrap())
    }
    fn lock(&self) -> EncoderOutputs {
        // SAFETY: a live encoder; no test locks twice on one thread.
        unsafe { EncoderOutputs::lock(self.0) }
    }
    fn try_lock(&self) -> Result<EncoderOutputs, i32> {
        // SAFETY: a live encoder whose mutex the calling thread does not hold.
        unsafe { EncoderOutputs::try_lock(self.0) }
    }
    fn c_push(&self, output: OutputPtr) {
        // SAFETY: a live encoder that nobody else uses; the output is only stored.
        unsafe { oracle_encoder_outputs_push(self.0.as_ptr(), output.as_ptr()) };
    }
    /// The list as C reads it.
    fn c_outputs(&self) -> Vec<*mut c_void> {
        let mut outputs = [null_mut(); 64];
        // SAFETY: a live encoder, and room for 64 outputs.
        let len = unsafe { oracle_encoder_outputs_get(self.0.as_ptr(), outputs.as_mut_ptr(), 64) };
        outputs[..len].to_vec()
    }
    /// Whether any thread holds the mutex, asked on a thread of its own.
    fn is_locked(&self) -> bool {
        std::thread::scope(|scope| {
            scope
                // SAFETY: a live encoder.
                .spawn(|| unsafe { oracle_encoder_outputs_is_locked(self.0.as_ptr()) })
                .join()
                .unwrap()
        })
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: a live test encoder whose mutex nobody holds, freed once.
        unsafe { oracle_encoder_outputs_delete(self.0.as_ptr()) }
    }
}

fn pointers(numbers: &[usize]) -> Vec<*mut c_void> {
    numbers.iter().map(|&n| output(n).as_ptr()).collect()
}

#[test]
fn the_owner_reads_what_c_stored() {
    let encoder = Encoder::new();
    assert!(encoder.lock().is_empty());
    for n in [0, 1, 0] {
        encoder.c_push(output(n));
    }
    let outputs = encoder.lock();
    assert_eq!(outputs.len(), 3);
    assert!(!outputs.is_empty());
    assert_eq!(outputs.get(0), Some(output(0)));
    assert_eq!(outputs.get(1), Some(output(1)));
    assert_eq!(outputs.get(2), Some(output(0)));
    assert_eq!(outputs.get(3), None);
    assert_eq!(outputs.get(usize::MAX), None);
}

#[test]
fn c_reads_what_the_owner_stored() {
    let encoder = Encoder::new();
    let mut outputs = encoder.lock();
    // Past several growths of the array.
    for n in 0..40 {
        outputs.push(output(n));
    }
    drop(outputs);
    // C can add to the array that Rust allocated.
    encoder.c_push(output(40));
    assert_eq!(
        encoder.c_outputs(),
        pointers(&(0..41).collect::<Vec<usize>>())
    );
}

#[test]
fn a_removal_keeps_the_order_of_the_rest() {
    let encoder = Encoder::new();
    let mut outputs = encoder.lock();
    for n in [0, 1, 2, 3] {
        outputs.push(output(n));
    }
    outputs.remove(4);
    outputs.remove(usize::MAX);
    assert_eq!(outputs.len(), 4);
    outputs.remove(1);
    assert_eq!(encoder.c_outputs(), pointers(&[0, 2, 3]));
    outputs.remove(2);
    outputs.remove(0);
    assert_eq!(encoder.c_outputs(), pointers(&[2]));
    outputs.remove(0);
    assert!(outputs.is_empty());
    outputs.remove(0);
    assert!(outputs.is_empty());
}

#[test]
fn the_mutex_is_held_while_the_value_lives() {
    let encoder = Encoder::new();
    assert!(!encoder.is_locked());
    let outputs = encoder.lock();
    assert!(encoder.is_locked());
    drop(outputs);
    assert!(!encoder.is_locked());
}

#[test]
fn a_try_takes_only_a_free_mutex() {
    let encoder = Encoder::new();
    let outputs = encoder.try_lock().expect("nobody holds it");
    assert!(encoder.is_locked());
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let error = encoder.try_lock().map(drop);
            assert_ne!(error.expect_err("the other thread holds it"), 0);
        });
    });
    // The failed try did not unlock it.
    assert!(encoder.is_locked());
    drop(outputs);
    assert!(!encoder.is_locked());
}

/// Four threads add their output and remove it again: with the mutex, the list
/// keeps exactly the one that stays.
#[test]
fn threads_take_turns() {
    let encoder = Encoder::new();
    encoder.lock().push(output(9));
    std::thread::scope(|scope| {
        for n in 0..4 {
            let encoder = &encoder;
            scope.spawn(move || {
                for _ in 0..500 {
                    encoder.lock().push(output(n));
                    let mut outputs = encoder.lock();
                    let index = (0..outputs.len()).find(|&i| outputs.get(i) == Some(output(n)));
                    outputs.remove(index.expect("this thread added it"));
                }
            });
        }
    });
    assert_eq!(encoder.c_outputs(), pointers(&[9]));
}
