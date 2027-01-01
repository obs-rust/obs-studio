//! The owner of an encoder's frame rate override
//! (`obs_core::ffi::encoder_fps_override`, #7706) on a C encoder, with stand-ins for
//! the two video output calls. What its users do with it is compared with the
//! original C in `obs-output`, `obs-encoder` and the view tests here.

use std::ffi::{c_int, c_void};
use std::ptr::{self, NonNull};

use obs_core::ffi::encoder_fps_override::EncoderFpsOverride;

unsafe extern "C" {
    fn oracle_encoder_fps_override_new() -> *mut c_void;
    fn oracle_encoder_fps_override_delete(encoder: *mut c_void);
    fn oracle_encoder_fps_override_number(video: *const c_void) -> c_int;
    fn oracle_encoder_fps_override_stored(encoder: *const c_void) -> c_int;
    fn oracle_encoder_fps_override_log(log: *mut i64) -> usize;
}

/// An encoder that this thread alone reaches.
struct Encoder(NonNull<c_void>);

impl Encoder {
    fn new() -> Self {
        // SAFETY: a plain allocation, freed in drop.
        Self(NonNull::new(unsafe { oracle_encoder_fps_override_new() }).unwrap())
    }
    fn own(&self) -> EncoderFpsOverride {
        // SAFETY: a live encoder on its only thread.
        unsafe { EncoderFpsOverride::of(self.0) }
    }
    /// The number of the override that C sees in the field, 0 for none.
    fn stored(&self) -> c_int {
        // SAFETY: a live encoder.
        unsafe { oracle_encoder_fps_override_stored(self.0.as_ptr()) }
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: a live test encoder, freed once.
        unsafe { oracle_encoder_fps_override_delete(self.0.as_ptr()) }
    }
}

/// The calls so far: a create is its divisor, a free is minus the override's number.
fn calls() -> Vec<i64> {
    let mut log = [0; 16];
    // SAFETY: room for the whole log.
    let len = unsafe { oracle_encoder_fps_override_log(log.as_mut_ptr()) };
    log[..len].to_vec()
}

fn create(own: &mut EncoderFpsOverride, divisor: u32) {
    let mut video = 0_u8;
    // SAFETY: the stand-in only checks that the video is not NULL.
    unsafe { own.create((&raw mut video).cast(), divisor) };
}

#[test]
fn a_created_override_is_the_encoders() {
    let encoder = Encoder::new();
    let mut own = encoder.own();
    assert!(own.get().is_none());
    create(&mut own, 2);
    assert_eq!(encoder.stored(), 1);
    // SAFETY: the stand-in compares the address only.
    let read = unsafe { oracle_encoder_fps_override_number(own.get().unwrap().as_ptr()) };
    assert_eq!(read, 1);
    assert_eq!(calls(), [2]);
}

#[test]
fn a_freed_override_leaves_the_field() {
    let encoder = Encoder::new();
    let mut own = encoder.own();
    create(&mut own, 3);
    own.free();
    assert_eq!(encoder.stored(), 0);
    assert!(own.get().is_none());
    own.free();
    encoder.own().free();
    assert_eq!(calls(), [3, -1], "freed once");
}

#[test]
fn a_new_override_replaces_the_old_one() {
    let encoder = Encoder::new();
    let mut own = encoder.own();
    create(&mut own, 2);
    create(&mut own, 4);
    assert_eq!(encoder.stored(), 2);
    assert_eq!(calls(), [2, -1, 4], "the old one is freed first");
}

#[test]
fn there_may_be_no_override_to_make() {
    let encoder = Encoder::new();
    let mut own = encoder.own();
    create(&mut own, 2);
    create(&mut own, 1);
    assert_eq!(encoder.stored(), 0);
    // SAFETY: a NULL video is allowed.
    unsafe { own.create(ptr::null_mut(), 5) };
    assert!(own.get().is_none());
    assert_eq!(calls(), [2, -1, 1, 5]);
}
