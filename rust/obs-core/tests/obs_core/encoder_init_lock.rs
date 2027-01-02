//! The guard of an encoder's `init_mutex` (`obs_core::ffi::encoder_init_lock`, #7706)
//! on a C encoder with a real recursive mutex. What the callers do under it is compared
//! with the original C in `obs-encoder` and `obs-output`.

use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::ptr::NonNull;

use obs_core::ffi::encoder_init_lock::EncoderInitLock;

unsafe extern "C" {
    fn oracle_encoder_init_lock_new() -> *mut c_void;
    fn oracle_encoder_init_lock_delete(encoder: *mut c_void);
    fn oracle_encoder_init_lock_is_held(encoder: *mut c_void) -> bool;
}

struct Encoder {
    encoder: NonNull<c_void>,
    /// Changed only under the encoder's mutex.
    count: UnsafeCell<u32>,
}

// SAFETY: the mutex may be used from any thread, and the count is used under it.
unsafe impl Sync for Encoder {}

impl Encoder {
    fn new() -> Self {
        Self {
            // SAFETY: a plain allocation, freed in drop.
            encoder: NonNull::new(unsafe { oracle_encoder_init_lock_new() }).unwrap(),
            count: UnsafeCell::new(0),
        }
    }
    fn lock(&self) -> EncoderInitLock {
        // SAFETY: a live encoder, which every test drops last.
        unsafe { EncoderInitLock::lock(self.encoder) }
    }
    fn try_lock(&self) -> Result<EncoderInitLock, i32> {
        // SAFETY: as in lock().
        unsafe { EncoderInitLock::try_lock(self.encoder) }
    }
    /// Whether any thread holds the mutex, asked on a thread of its own.
    fn is_held(&self) -> bool {
        std::thread::scope(|scope| {
            scope
                // SAFETY: a live encoder.
                .spawn(|| unsafe { oracle_encoder_init_lock_is_held(self.encoder.as_ptr()) })
                .join()
                .unwrap()
        })
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: a live test encoder whose mutex nobody holds, freed once.
        unsafe { oracle_encoder_init_lock_delete(self.encoder.as_ptr()) }
    }
}

#[test]
fn the_mutex_is_held_while_the_value_lives() {
    let encoder = Encoder::new();
    assert!(!encoder.is_held());
    let lock = encoder.lock();
    assert!(encoder.is_held());
    drop(lock);
    assert!(!encoder.is_held());
}

/// A start that initializes the encoder takes the mutex twice: the inner release must
/// not let another thread in.
#[test]
fn a_thread_can_take_it_again_and_releases_it_with_the_last_value() {
    let encoder = Encoder::new();
    let outer = encoder.lock();
    let inner = encoder.lock();
    let tried = encoder.try_lock().expect("this thread holds it");
    drop(tried);
    assert!(encoder.is_held());
    drop(inner);
    assert!(encoder.is_held());
    drop(outer);
    assert!(!encoder.is_held());
}

#[test]
fn a_try_takes_only_a_mutex_no_other_thread_holds() {
    let encoder = Encoder::new();
    let lock = encoder.try_lock().expect("nobody holds it");
    assert!(encoder.is_held());
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let error = encoder.try_lock().map(drop);
            assert_ne!(error.expect_err("the other thread holds it"), 0);
        });
    });
    // The failed try did not release it.
    assert!(encoder.is_held());
    drop(lock);
    assert!(!encoder.is_held());
}

#[test]
fn a_lock_knows_its_encoder() {
    let (one, other) = (Encoder::new(), Encoder::new());
    let lock = one.lock();
    assert!(lock.is_of(one.encoder));
    assert!(!lock.is_of(other.encoder));
    assert!(!other.is_held());
}

#[test]
fn threads_take_turns() {
    let encoder = Encoder::new();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..500 {
                    let _lock = encoder.lock();
                    let count = encoder.count.get();
                    // SAFETY: the mutex is held.
                    unsafe { *count += 1 };
                }
            });
        }
    });
    let _lock = encoder.lock();
    // SAFETY: the threads are gone.
    assert_eq!(unsafe { *encoder.count.get() }, 2000);
}
