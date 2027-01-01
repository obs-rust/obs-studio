//! The owner of the outputs that an encoder is bound to
//! (`obs_core::ffi::encoder_media`, #7706) on a C encoder: each side reads what the
//! other stored. What its users do with them is compared with the original C in
//! `obs-output`, `obs-encoder` and the view tests here.

use std::ffi::c_void;
use std::ptr::{NonNull, null_mut, without_provenance_mut};

use obs_core::ffi::encoder_media::EncoderMedia;

unsafe extern "C" {
    fn oracle_encoder_media_owner_new(media: *mut c_void, original: *mut c_void) -> *mut c_void;
    fn oracle_encoder_media_owner_read(encoder: *const c_void, pointers: *mut *mut c_void);
    fn oracle_encoder_media_owner_delete(encoder: *mut c_void);
}

struct Encoder(NonNull<c_void>);

impl Encoder {
    fn new([media, original]: [*mut c_void; 2]) -> Self {
        // SAFETY: C only stores the pointers; the allocation is freed in drop.
        Self(NonNull::new(unsafe { oracle_encoder_media_owner_new(media, original) }).unwrap())
    }
    fn own(&self) -> EncoderMedia {
        // SAFETY: a live encoder.
        unsafe { EncoderMedia::of(self.0) }
    }
    /// `media` and `original_video` as C reads them.
    fn pointers(&self) -> [*mut c_void; 2] {
        let mut pointers = [null_mut(); 2];
        // SAFETY: a live encoder, and room for two pointers.
        unsafe { oracle_encoder_media_owner_read(self.0.as_ptr(), pointers.as_mut_ptr()) };
        pointers
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: a live test encoder, freed once.
        unsafe { oracle_encoder_media_owner_delete(self.0.as_ptr()) }
    }
}

/// NULL and two outputs, which are never dereferenced.
fn outputs() -> [*mut c_void; 3] {
    [
        null_mut(),
        without_provenance_mut(64),
        without_provenance_mut(128),
    ]
}

#[test]
fn the_outputs_that_c_stored_are_read() {
    for media in outputs() {
        for original in outputs() {
            let encoder = Encoder::new([media, original]);
            let own = encoder.own();
            assert_eq!([own.media(), own.original_video()], [media, original]);
        }
    }
}

#[test]
fn each_setter_changes_its_own_output_only() {
    for before in outputs() {
        for value in outputs() {
            let encoder = Encoder::new([before, before]);
            encoder.own().set_media(value);
            assert_eq!(encoder.pointers(), [value, before]);

            let encoder = Encoder::new([before, before]);
            encoder.own().set_original_video(value);
            assert_eq!(encoder.pointers(), [before, value]);
        }
    }
}
