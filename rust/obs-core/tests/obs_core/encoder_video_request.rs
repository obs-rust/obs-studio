//! The owner of the video that an encoder asks for
//! (`obs_core::ffi::encoder_video_request`, #7706) on a C encoder: each side reads
//! what the other stored. The public setters and getters are compared with the
//! original C in `obs-output`.

use std::ffi::{c_int, c_void};
use std::ptr::{self, NonNull};

use obs_core::ffi::encoder_video_request::EncoderVideoRequest;

/// `struct oracle_video_request`.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Request {
    kind: c_int,
    width: u32,
    height: u32,
    gpu_scale_type: c_int,
    format: u32,
    space: u32,
    range: u32,
}

unsafe extern "C" {
    fn oracle_encoder_video_request_new(request: *const Request) -> *mut c_void;
    fn oracle_encoder_video_request_read(encoder: *const c_void, request: *mut Request);
    fn oracle_encoder_video_request_delete(encoder: *mut c_void);
}

/// An encoder that this thread alone reaches.
struct Encoder(NonNull<c_void>);

impl Encoder {
    fn new(request: Request) -> Self {
        // SAFETY: C copies the request; the allocation is freed in drop.
        Self(NonNull::new(unsafe { oracle_encoder_video_request_new(&raw const request) }).unwrap())
    }
    fn own(&self) -> EncoderVideoRequest {
        // SAFETY: a live encoder on its only thread.
        unsafe { EncoderVideoRequest::of(self.0) }
    }
    /// The request as C reads it.
    fn request(&self) -> Request {
        let mut request = Request::default();
        // SAFETY: a live encoder, and room for its request.
        unsafe { oracle_encoder_video_request_read(self.0.as_ptr(), &raw mut request) };
        request
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: a live test encoder, freed once.
        unsafe { oracle_encoder_video_request_delete(self.0.as_ptr()) }
    }
}

/// Values that all differ.
const REQUEST: Request = Request {
    kind: 1,
    width: u32::MAX,
    height: 1080,
    gpu_scale_type: 5,
    format: 2,
    space: 4,
    range: 3,
};

#[test]
fn every_value_that_c_stored_is_read() {
    let encoder = Encoder::new(REQUEST);
    let own = encoder.own();
    assert_eq!(own.kind(), 1);
    assert_eq!(own.scaled_size(), (u32::MAX, 1080));
    assert_eq!(own.gpu_scale_type(), 5);
    assert_eq!(own.format(), 2);
    assert_eq!(own.color_space(), 4);
    assert_eq!(own.range(), 3);
    assert_eq!(encoder.request(), REQUEST);
}

#[test]
fn each_setter_changes_its_own_value_only() {
    let changed = |change: fn(&mut EncoderVideoRequest)| {
        let encoder = Encoder::new(REQUEST);
        change(&mut encoder.own());
        encoder.request()
    };
    assert_eq!(
        changed(|own| own.set_scaled_size(1280, 720)),
        Request {
            width: 1280,
            height: 720,
            ..REQUEST
        }
    );
    assert_eq!(
        changed(|own| own.set_gpu_scale_type(7)),
        Request {
            gpu_scale_type: 7,
            ..REQUEST
        }
    );
    assert_eq!(
        changed(|own| own.set_format(9)),
        Request {
            format: 9,
            ..REQUEST
        }
    );
    assert_eq!(
        changed(|own| own.set_color_space(8)),
        Request {
            space: 8,
            ..REQUEST
        }
    );
    assert_eq!(
        changed(|own| own.set_range(6)),
        Request {
            range: 6,
            ..REQUEST
        }
    );
}

#[test]
fn a_pointer_from_c_may_be_null() {
    // SAFETY: NULL, then a live encoder on its only thread.
    unsafe {
        assert!(EncoderVideoRequest::of_ptr(ptr::null()).is_none());
        let encoder = Encoder::new(REQUEST);
        let own = EncoderVideoRequest::of_ptr(encoder.0.as_ptr()).unwrap();
        assert_eq!(own.format(), REQUEST.format);
    }
}
