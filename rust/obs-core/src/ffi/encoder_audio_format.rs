//! The owner of an audio encoder's format (#7706): its sample rate, its planes,
//! the bytes of one sample of a plane, and how much audio one frame takes.
//!
//! The fields stay in `struct obs_encoder`, with no copy here: the unchanged C
//! tests read and write them ("C-stored" in the ownership rules of
//! `docs/rust-port/testing-policy.md`).
//!
//! No lock guards them. Only the setup of the audio buffers
//! (`obs-output`'s `encoder_audio_buffers`) writes them, when the encoder is
//! initialized: under its `init_mutex` and without a connection. They then stay
//! the same until the next setup, and any thread may read them.

use core::ffi::c_void;
use core::ptr::NonNull;

/// `struct obs_encoder_audio_format`: where the fields of an encoder are.
#[repr(C)]
#[derive(Debug)]
struct Fields {
    samplerate: *mut u32,
    planes: *mut usize,
    blocksize: *mut usize,
    framesize: *mut usize,
    framesize_bytes: *mut usize,
}

unsafe extern "C" {
    fn obs_encoder_audio_format_of(encoder: *mut c_void) -> Fields;
}

/// The audio format of one encoder.
#[derive(Debug)]
pub struct EncoderAudioFormat(Fields);

impl EncoderAudioFormat {
    /// # Safety
    /// `encoder` is live and outlives the value. The `set_` methods are for the
    /// setup only, which holds the encoder's `init_mutex` while it has no
    /// connection. No setup runs on another thread while the value is used.
    #[must_use]
    pub unsafe fn of(encoder: NonNull<c_void>) -> Self {
        // SAFETY: a live encoder.
        Self(unsafe { obs_encoder_audio_format_of(encoder.as_ptr()) })
    }

    /// `samplerate`: samples per second.
    #[must_use]
    pub fn sample_rate(&self) -> u32 {
        todo!()
    }

    /// `planes`: how many planes carry audio.
    #[must_use]
    pub fn planes(&self) -> usize {
        todo!()
    }

    /// `blocksize`: the bytes of one sample in a plane.
    #[must_use]
    pub fn block_size(&self) -> usize {
        todo!()
    }

    /// `framesize`: the samples of one frame.
    #[must_use]
    pub fn frame_size(&self) -> usize {
        todo!()
    }

    /// `framesize_bytes`: the bytes of one frame in a plane.
    #[must_use]
    pub fn frame_bytes(&self) -> usize {
        todo!()
    }

    /// Stores what the audio output delivers.
    pub fn set_input(&mut self, sample_rate: u32, planes: usize, block_size: usize) {
        todo!()
    }

    /// Stores how much the plugin takes at once.
    pub fn set_frame(&mut self, frame_size: usize, frame_bytes: usize) {
        todo!()
    }
}
