//! Safe core of `libobs/obs-video-gpu-encode-queue.c.h` (#7707): the texture
//! frames of a mix's GPU encode.
//!
//! A mix renders into a frame it takes from the available ones
//! ([`FrameQueue::take`]) and queues it for the GPU encode thread
//! ([`FrameQueue::push`]), or adds a repeat to the newest queued frame when
//! none is available ([`FrameQueue::repeat_last`]). The thread pops the
//! oldest queued frame ([`FrameQueue::pop`]), and after encoding puts it back
//! at the front when it has repeats left ([`FrameQueue::requeue`]) or makes
//! it available again ([`FrameQueue::add`]). When the encode stops, the
//! frames come out ([`FrameQueue::drain`]), queued ones first, so their
//! textures can be destroyed.
//!
//! The C kept two `struct deque`s of `struct obs_tex_frame` in the mix; here
//! two `VecDeque`s. The caller (the mix's `gpu_encoder_mutex`) serialises
//! every call. Taking or popping from an empty side returns `None`, and the
//! entries leave the caller's frame as it was, as the C does. Difference
//! from the C: a repeat past `INT_MAX` wraps (undefined in the C); a frame
//! is never repeated that often.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use std::collections::VecDeque;
use std::ffi::{c_int, c_void};

/// `struct obs_tex_frame` (`libobs/obs-internal.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TexFrame {
    /// `gs_texture_t *tex`.
    pub tex: *mut c_void,
    /// `gs_texture_t *tex_uv`.
    pub tex_uv: *mut c_void,
    /// The shared handle.
    pub handle: u32,
    /// The frame's timestamp.
    pub timestamp: u64,
    /// The keyed-mutex key.
    pub lock_key: u64,
    /// How many times the frame is still to be encoded.
    pub count: c_int,
    /// The keyed mutex is released.
    pub released: bool,
}

impl Default for TexFrame {
    fn default() -> Self {
        Self {
            tex: std::ptr::null_mut(),
            tex_uv: std::ptr::null_mut(),
            handle: 0,
            timestamp: 0,
            lock_key: 0,
            count: 0,
            released: false,
        }
    }
}

/// The queued and available frames of one mix.
#[derive(Debug, Default)]
pub struct FrameQueue {
    queued: VecDeque<TexFrame>,
    available: VecDeque<TexFrame>,
}

impl FrameQueue {
    /// No frame.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The oldest queued frame, else the oldest available one.
    pub fn drain(&mut self) -> Option<TexFrame> {
        self.queued
            .pop_front()
            .or_else(|| self.available.pop_front())
    }

    /// Makes `frame` available, after the others.
    pub fn add(&mut self, frame: TexFrame) {
        self.available.push_back(frame);
    }

    /// The available frames.
    #[must_use]
    pub fn available(&self) -> usize {
        self.available.len()
    }

    /// The queued frames.
    #[must_use]
    pub fn queued(&self) -> usize {
        self.queued.len()
    }

    /// Adds a repeat to the newest queued frame (its `count`, a wrapping
    /// `int` sum); false when none is queued.
    pub fn repeat_last(&mut self) -> bool {
        match self.queued.back_mut() {
            Some(frame) => {
                frame.count = frame.count.wrapping_add(1);
                true
            }
            None => false,
        }
    }

    /// The oldest available frame.
    pub fn take(&mut self) -> Option<TexFrame> {
        self.available.pop_front()
    }

    /// Queues `frame` for the thread, after the others.
    pub fn push(&mut self, frame: TexFrame) {
        self.queued.push_back(frame);
    }

    /// The oldest queued frame.
    pub fn pop(&mut self) -> Option<TexFrame> {
        self.queued.pop_front()
    }

    /// Queues `frame` again, before the others.
    pub fn requeue(&mut self, frame: TexFrame) {
        self.queued.push_front(frame);
    }
}
