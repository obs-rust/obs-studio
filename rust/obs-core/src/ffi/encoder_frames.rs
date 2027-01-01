//! The owner of what an encoder's media thread keeps from one frame to the next
//! (#7706): the audio that waits to be encoded, the buffers of the frame being
//! encoded, the pts of the next frame, the times of the video frames whose packet
//! is not out yet, and the time of the first packet.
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
use core::ptr::{self, NonNull};
use core::slice;

use obs_util::ffi::darray::{darray, darray_erase, darray_push_back};
use obs_util::ffi::deque::{deque, deque_free, deque_pop_front, deque_push_back};

/// `MAX_AV_PLANES`.
pub const PLANES: usize = 8;

/// `struct encoder_packet_time` (`obs-encoder.h`): when one video frame went
/// through the encoder.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PacketTime {
    pub pts: i64,
    pub cts: u64,
    pub fer: u64,
    pub ferc: u64,
    pub pir: u64,
}

/// `struct obs_encoder_frames`: where the fields of an encoder are.
#[repr(C)]
struct Fields {
    audio_input_buffer: *mut deque,
    audio_output_buffer: *mut *mut u8,
    cur_pts: *mut i64,
    encoder_packet_times: *mut darray,
    offset_usec: *mut i64,
}

unsafe extern "C" {
    fn obs_encoder_frames_of(encoder: *mut c_void) -> Fields;
}

/// What an encoder keeps between frames, for the thread that owns them.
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

    #[inline]
    fn fields(&self) -> Fields {
        // SAFETY: a live encoder.
        unsafe { obs_encoder_frames_of(self.encoder.as_ptr()) }
    }

    /// The deque of `plane`.
    #[inline]
    fn input(&self, plane: usize) -> *mut deque {
        assert!(plane < PLANES, "no plane {plane}");
        // SAFETY: the encoder has PLANES deques.
        unsafe { self.fields().audio_input_buffer.add(plane) }
    }

    /// `cur_pts`: the pts of the next frame.
    #[must_use]
    pub fn pts(&self) -> i64 {
        // SAFETY: a field of the live encoder, which this thread owns.
        unsafe { *self.fields().cur_pts }
    }

    /// Stores the pts of the next frame.
    pub fn set_pts(&self, pts: i64) {
        // SAFETY: as in `pts`.
        unsafe { *self.fields().cur_pts = pts };
    }

    /// `offset_usec`: the time of the first packet, 0 before it.
    #[must_use]
    pub fn offset_usec(&self) -> i64 {
        // SAFETY: as in `pts`.
        unsafe { *self.fields().offset_usec }
    }

    /// Stores the time of the first packet.
    pub fn set_offset_usec(&mut self, offset_usec: i64) {
        // SAFETY: as in `pts`.
        unsafe { *self.fields().offset_usec = offset_usec };
    }

    /// The times of the frames whose packet is not out yet, oldest first.
    #[must_use]
    pub fn packet_times(&self) -> &[PacketTime] {
        // SAFETY: a list of the live encoder, which this thread owns.
        let list = unsafe { &*self.fields().encoder_packet_times };
        if list.array.is_null() {
            return &[];
        }
        // SAFETY: the array has `num` entries, and changing the list takes the
        // value mutably.
        unsafe { slice::from_raw_parts(list.array.cast(), list.num) }
    }

    /// The newest of [`EncoderFrames::packet_times`], to write.
    #[must_use]
    pub fn last_packet_time(&mut self) -> Option<&mut PacketTime> {
        let last = self.packet_times().len().checked_sub(1)?;
        // SAFETY: as in `packet_times`; there is such an entry, borrowed from the
        // value.
        Some(unsafe {
            &mut *(*self.fields().encoder_packet_times)
                .array
                .cast::<PacketTime>()
                .add(last)
        })
    }

    /// Adds the time of a frame.
    pub fn push_packet_time(&mut self, time: PacketTime) {
        // SAFETY: as in `packet_times`; the entry is copied.
        unsafe {
            darray_push_back(
                size_of::<PacketTime>(),
                self.fields().encoder_packet_times,
                (&raw const time).cast(),
            )
        };
    }

    /// Takes the entry at `index` out of [`EncoderFrames::packet_times`], `None`
    /// when there is none.
    pub fn take_packet_time(&mut self, index: usize) -> Option<PacketTime> {
        let time = *self.packet_times().get(index)?;
        // SAFETY: as in `packet_times`; there is such an entry.
        unsafe {
            darray_erase(
                size_of::<PacketTime>(),
                self.fields().encoder_packet_times,
                index,
            )
        };
        Some(time)
    }

    /// Forgets the times and keeps their allocation.
    pub fn clear_packet_times(&mut self) {
        // SAFETY: as in `packet_times`.
        unsafe { (*self.fields().encoder_packet_times).num = 0 };
    }

    /// How many bytes of plane 0 wait to be encoded.
    #[must_use]
    pub fn buffered(&self) -> usize {
        // SAFETY: a deque of the live encoder, which this thread owns.
        unsafe { (*self.input(0)).size }
    }

    /// Frees what waits in `plane`.
    pub fn free_input(&self, plane: usize) {
        // SAFETY: as in `buffered`.
        unsafe { deque_free(self.input(plane)) };
    }

    /// Takes the block of memory of `plane`'s deque, which is empty then. The
    /// caller frees it with `bfree()`; NULL when the deque never had one. What
    /// waited starts at the block's start only if nothing was popped before.
    #[must_use]
    pub fn take_input(&self, plane: usize) -> *mut u8 {
        let empty = deque {
            data: ptr::null_mut(),
            size: 0,
            start_pos: 0,
            end_pos: 0,
            capacity: 0,
        };
        // SAFETY: as in `buffered`; the old block goes to the caller.
        unsafe { ptr::replace(self.input(plane), empty) }
            .data
            .cast()
    }

    /// Adds `size` bytes to what waits in `plane`.
    ///
    /// # Safety
    /// `data` has `size` readable bytes, which are not in the deque itself.
    pub unsafe fn push_input(&self, plane: usize, data: *const u8, size: usize) {
        // SAFETY: as in `buffered`, and the caller's bytes.
        unsafe { deque_push_back(self.input(plane), data.cast(), size) };
    }

    /// Moves the next `bytes` bytes of `plane` into its output buffer.
    ///
    /// # Safety
    /// As many wait in `plane`, and its output buffer holds as many.
    pub unsafe fn pop_frame(&self, plane: usize, bytes: usize) {
        // SAFETY: as in `buffered`, and the caller's sizes.
        unsafe { deque_pop_front(self.input(plane), self.output(plane).cast(), bytes) };
    }

    /// The output buffer of `plane`, NULL for none.
    #[must_use]
    pub fn output(&self, plane: usize) -> *mut u8 {
        assert!(plane < PLANES, "no plane {plane}");
        // SAFETY: the encoder has PLANES output buffers.
        unsafe { *self.fields().audio_output_buffer.add(plane) }
    }
}
