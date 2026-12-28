//! The C ABI of the decoder (`shared/media-playback/media-playback/decode.h`)
//! and the playback clock (`clock.h`), which `media.c.h` calls in the hybrid
//! build.

pub mod clock;
pub mod decode;
pub mod ffmpeg;
