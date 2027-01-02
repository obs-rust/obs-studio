//! The owner of an audio encoder's format
//! (`obs_core::ffi::encoder_audio_format`, #7706) on a C encoder: each side reads
//! what the other stored. What the setup and the audio callback do with it is
//! compared with the original C in `obs-output`.

use std::ffi::c_void;
use std::ptr::NonNull;

use obs_core::ffi::encoder_audio_format::EncoderAudioFormat;

/// `struct oracle_audio_format`.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Format {
    sample_rate: usize,
    planes: usize,
    block_size: usize,
    frame_size: usize,
    frame_bytes: usize,
}

unsafe extern "C" {
    fn oracle_encoder_audio_format_new(format: *const Format) -> *mut c_void;
    fn oracle_encoder_audio_format_read(encoder: *const c_void, format: *mut Format);
    fn oracle_encoder_audio_format_delete(encoder: *mut c_void);
}

/// An encoder that this thread alone reaches.
struct Encoder(NonNull<c_void>);

impl Encoder {
    fn new(format: Format) -> Self {
        // SAFETY: C copies the format; the allocation is freed in drop.
        Self(NonNull::new(unsafe { oracle_encoder_audio_format_new(&raw const format) }).unwrap())
    }
    fn own(&self) -> EncoderAudioFormat {
        // SAFETY: a live encoder without a connection, on its only thread.
        unsafe { EncoderAudioFormat::of(self.0) }
    }
    /// The format as C reads it.
    fn format(&self) -> Format {
        let mut format = Format::default();
        // SAFETY: a live encoder, and room for its format.
        unsafe { oracle_encoder_audio_format_read(self.0.as_ptr(), &raw mut format) };
        format
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: a live test encoder, freed once.
        unsafe { oracle_encoder_audio_format_delete(self.0.as_ptr()) }
    }
}

/// Values that all differ, at the ends of their types.
const FORMAT: Format = Format {
    sample_rate: u32::MAX as usize,
    planes: 8,
    block_size: usize::MAX,
    frame_size: 1024,
    frame_bytes: usize::MAX - 1,
};

#[test]
fn every_value_that_c_stored_is_read() {
    let encoder = Encoder::new(FORMAT);
    let own = encoder.own();
    assert_eq!(own.sample_rate(), u32::MAX);
    assert_eq!(own.planes(), 8);
    assert_eq!(own.block_size(), usize::MAX);
    assert_eq!(own.frame_size(), 1024);
    assert_eq!(own.frame_bytes(), usize::MAX - 1);
    assert_eq!(encoder.format(), FORMAT);
}

#[test]
fn the_input_changes_and_the_frame_stays() {
    let encoder = Encoder::new(FORMAT);
    encoder.own().set_input(48000, 2, 4);
    assert_eq!(
        encoder.format(),
        Format {
            sample_rate: 48000,
            planes: 2,
            block_size: 4,
            ..FORMAT
        }
    );
}

#[test]
fn the_frame_changes_and_the_input_stays() {
    let encoder = Encoder::new(FORMAT);
    encoder.own().set_frame(960, 3840);
    assert_eq!(
        encoder.format(),
        Format {
            frame_size: 960,
            frame_bytes: 3840,
            ..FORMAT
        }
    );
}

#[test]
fn a_later_change_is_seen() {
    let encoder = Encoder::new(Format::default());
    let (reader, mut writer) = (encoder.own(), encoder.own());
    assert_eq!(reader.planes(), 0);
    writer.set_input(44100, 6, 2);
    writer.set_frame(7, 14);
    assert_eq!((reader.sample_rate(), reader.planes()), (44100, 6));
    assert_eq!((reader.frame_size(), reader.frame_bytes()), (7, 14));
}
