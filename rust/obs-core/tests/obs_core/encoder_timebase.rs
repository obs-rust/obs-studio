//! The owner of an encoder's timebase and frame rate divisor
//! (`obs_core::ffi::encoder_timebase`, #7706) on a C encoder: each side reads what
//! the other stored. What its users do with it is compared with the original C in
//! `obs-output`.

use std::ffi::c_void;
use std::ptr::NonNull;

use obs_core::ffi::encoder_timebase::EncoderTimebase;

unsafe extern "C" {
    fn oracle_encoder_timebase_new(values: *const u32) -> *mut c_void;
    fn oracle_encoder_timebase_read(encoder: *const c_void, values: *mut u32);
    fn oracle_encoder_timebase_delete(encoder: *mut c_void);
}

/// An encoder that this thread alone reaches.
struct Encoder(NonNull<c_void>);

impl Encoder {
    /// Its `timebase_num`, `timebase_den` and `frame_rate_divisor`.
    fn new(values: [u32; 3]) -> Self {
        // SAFETY: C reads the three values; the allocation is freed in drop.
        Self(NonNull::new(unsafe { oracle_encoder_timebase_new(values.as_ptr()) }).unwrap())
    }
    fn own(&self) -> EncoderTimebase {
        // SAFETY: a live encoder on its only thread.
        unsafe { EncoderTimebase::of(self.0) }
    }
    /// The three values as C reads them.
    fn values(&self) -> [u32; 3] {
        let mut values = [0; 3];
        // SAFETY: a live encoder, and room for three values.
        unsafe { oracle_encoder_timebase_read(self.0.as_ptr(), values.as_mut_ptr()) };
        values
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: a live test encoder, freed once.
        unsafe { oracle_encoder_timebase_delete(self.0.as_ptr()) }
    }
}

#[test]
fn every_value_that_c_stored_is_read() {
    let encoder = Encoder::new([1001, 60000, u32::MAX]);
    let own = encoder.own();
    assert_eq!((own.num(), own.den()), (1001, 60000));
    assert_eq!(own.divisor(), u32::MAX);
    assert_eq!(encoder.values(), [1001, 60000, u32::MAX]);
}

#[test]
fn the_timebase_changes_and_the_divisor_stays() {
    let encoder = Encoder::new([1, 2, 3]);
    encoder.own().set(u32::MAX, 48000);
    assert_eq!(encoder.values(), [u32::MAX, 48000, 3]);
}

#[test]
fn the_divisor_changes_and_the_timebase_stays() {
    let encoder = Encoder::new([1, 2, 3]);
    encoder.own().set_divisor(7);
    assert_eq!(encoder.values(), [1, 2, 7]);
}
