//! The owner of what an encoder's media thread keeps from one frame to the next
//! (#7706): the audio that waits to be encoded, the buffers of the frame being
//! encoded, and the pts of the next frame.
//!
//! The fields stay in `struct obs_encoder`, with no copy here: the unchanged C
//! tests read and write them ("C-stored" in the ownership rules of
//! `docs/rust-port/testing-policy.md`).
//!
//! No lock guards them. The encoder's media thread has them while the encoder is
//! connected; without a connection, the thread that starts it or shuts it down
//! has them, under its `init_mutex`. Setting the buffers up and freeing them is
//! `obs-output`'s `encoder_audio_buffers`.

use core::ffi::c_void;
use core::marker::PhantomData;
use core::ptr::NonNull;

/// `MAX_AV_PLANES`.
pub const PLANES: usize = 8;

/// An encoder's audio buffers and pts, for the thread that owns them.
#[derive(Debug)]
pub struct EncoderFrames {
    encoder: NonNull<c_void>,
    /// The value belongs to one thread: neither `Send` nor `Sync`.
    thread: PhantomData<*mut ()>,
}

impl EncoderFrames {
    /// # Safety
    /// `encoder` is live and outlives the value. This thread is its media thread
    /// while it is connected, or holds its `init_mutex` while it is not. An audio
    /// encoder with a worker has two: the audio thread only frees the input, before
    /// it hands the worker its first packet.
    #[must_use]
    pub unsafe fn of(encoder: NonNull<c_void>) -> Self {
        Self {
            encoder,
            thread: PhantomData,
        }
    }

    /// `cur_pts`: the pts of the next frame.
    #[must_use]
    pub fn pts(&self) -> i64 {
        todo!("{:?}", self.encoder)
    }

    /// Stores the pts of the next frame.
    pub fn set_pts(&self, _pts: i64) {
        todo!()
    }

    /// How many bytes of plane 0 wait to be encoded.
    #[must_use]
    pub fn buffered(&self) -> usize {
        todo!()
    }

    /// Frees what waits in `plane`.
    pub fn free_input(&self, _plane: usize) {
        todo!()
    }

    /// Takes the block of memory of `plane`'s deque, which is empty then. The
    /// caller frees it with `bfree()`; NULL when the deque never had one.
    #[must_use]
    pub fn take_input(&self, _plane: usize) -> *mut u8 {
        todo!()
    }

    /// Adds `size` bytes to what waits in `plane`.
    ///
    /// # Safety
    /// `data` has `size` readable bytes, which are not in the deque itself.
    pub unsafe fn push_input(&self, _plane: usize, _data: *const u8, _size: usize) {
        todo!()
    }

    /// Moves the next `bytes` bytes of `plane` into its output buffer.
    ///
    /// # Safety
    /// As many wait in `plane`, and its output buffer holds as many.
    pub unsafe fn pop_frame(&self, _plane: usize, _bytes: usize) {
        todo!()
    }

    /// The output buffer of `plane`, NULL for none.
    #[must_use]
    pub fn output(&self, _plane: usize) -> *mut u8 {
        todo!()
    }
}
