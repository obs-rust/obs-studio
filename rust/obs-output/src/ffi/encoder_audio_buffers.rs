//! Private C view adapter. Storage stays allocated with libobs bmalloc/bfree.
use crate::encoder_audio_buffers::{self as core, Host};
use obs_core::ffi::encoder_audio_format::EncoderAudioFormat;
use obs_util::ffi::{
    darray::{bfree, bmalloc},
    deque::{deque, deque_free},
};
use std::{ffi::c_void, ptr::NonNull};

/// Borrowed pointers into the real private C encoder, valid for one call.
#[repr(C)]
pub struct View {
    pub input: *mut deque,
    pub output: *mut *mut u8,
    pub encoder: NonNull<c_void>,
    pub frame_size: Option<unsafe extern "C" fn(*mut c_void) -> usize>,
    pub context: *mut c_void,
}
struct Borrowed<'a>(&'a mut View, EncoderAudioFormat);
impl<'a> Borrowed<'a> {
    /// # Safety
    /// `view` exclusively borrows a live encoder, whose setup this thread runs.
    unsafe fn new(view: &'a mut View) -> Self {
        // SAFETY: the caller's promise.
        let format = unsafe { EncoderAudioFormat::of(view.encoder) };
        Self(view, format)
    }
}
impl Host for Borrowed<'_> {
    fn free_plane(&mut self, plane: usize) {
        // SAFETY: the C caller lends MAX_AV_PLANES initialized slots exclusively.
        unsafe {
            deque_free(self.0.input.add(plane));
            let output = self.0.output.add(plane);
            bfree((*output).cast());
            *output = std::ptr::null_mut();
        }
    }
    fn allocate_plane(&mut self, plane: usize, bytes: usize) {
        // SAFETY: active planes fit the borrowed array; bmalloc owns this memory.
        unsafe {
            *self.0.output.add(plane) = bmalloc(bytes).cast();
        }
    }
    fn planes(&self) -> usize {
        self.1.planes()
    }
    fn bytes(&self) -> usize {
        self.1.frame_bytes()
    }
    fn set_format(&mut self, rate: u32, planes: usize, blocksize: usize) {
        self.1.set_input(rate, planes, blocksize);
    }
    fn frame_size(&mut self) -> usize {
        // SAFETY: C supplies the encoder's valid callback and original context.
        unsafe { (self.0.frame_size.unwrap_unchecked())(self.0.context) }
    }
    fn blocksize(&self) -> usize {
        self.1.block_size()
    }
    fn set_frame_size(&mut self, frames: usize, bytes: usize) {
        self.1.set_frame(frames, bytes);
    }
}
/// Release all audio slots.
/// # Safety
/// `view` and its fields must exclusively borrow a live encoder with eight slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_audio_buffers_free(view: *mut View) {
    crate::ffi::audio_encoder_worker::reap_pending_joins();
    // SAFETY: caller guarantees a valid exclusive view.
    core::free(&mut unsafe { Borrowed::new(&mut *view) });
}
/// Reset output storage for the active planes.
/// # Safety
/// Same as free; active planes must not exceed eight.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_audio_buffers_reset(view: *mut View) {
    // SAFETY: caller guarantees a valid exclusive view.
    core::reset(&mut unsafe { Borrowed::new(&mut *view) });
}
/// Initialize from negotiated audio information.
/// # Safety
/// Same as free; the frame-size callback and context must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_audio_buffers_initialize(
    view: *mut View,
    rate: u32,
    format: i32,
    speakers: i32,
) {
    // SAFETY: caller guarantees a valid exclusive view.
    core::initialize(
        &mut unsafe { Borrowed::new(&mut *view) },
        rate,
        format,
        speakers,
    );
}
