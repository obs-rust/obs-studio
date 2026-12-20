//! Safe core of `libobs/obs-encoder-interleave-info.c.h`:
//! `obs_encoder_interleave_info()`, an encoder's timebase, frame size and
//! encoder group, returned by value in one struct.
//!
//! The four fields are plain reads of the encoder, made once each in the
//! original's initializer order: `timebase_num`, `timebase_den`,
//! `framesize`, then `group`. No lock, no allocation, no callbacks and no
//! global state; every value passes through unchanged over its full range,
//! and the group handle stays 0 (NULL) when the encoder has no group. The
//! encoder is never NULL (the C precondition, which dereferences it), so
//! there is no NULL case to decide.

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

/// A C pointer as an address; 0 is NULL.
pub type Handle = usize;

/// `struct obs_encoder_interleave_info`: the encoder fields returned by
/// value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Info {
    /// `encoder->timebase_num`.
    pub timebase_num: u32,
    /// `encoder->timebase_den`.
    pub timebase_den: u32,
    /// `encoder->framesize`.
    pub framesize: usize,
    /// `encoder->encoder_group`; 0 (NULL) when the encoder has no group.
    pub group: Handle,
}

/// An encoder as the interleave-info query sees it: its timebase, frame
/// size and group.
pub trait Host {
    /// `encoder->timebase_num`.
    fn timebase_num(&self, encoder: Handle) -> u32;
    /// `encoder->timebase_den`.
    fn timebase_den(&self, encoder: Handle) -> u32;
    /// `encoder->framesize`.
    fn framesize(&self, encoder: Handle) -> usize;
    /// `encoder->encoder_group`, as an address; 0 is NULL.
    fn group(&self, encoder: Handle) -> Handle;
}

/// The encoder's timebase, frame size and group, by value.
pub fn encoder_interleave_info<H: Host>(host: &H, encoder: Handle) -> Info {
    let timebase_num = host.timebase_num(encoder);
    let timebase_den = host.timebase_den(encoder);
    let framesize = host.framesize(encoder);
    let group = host.group(encoder);
    Info {
        timebase_num,
        timebase_den,
        framesize,
        group,
    }
}
