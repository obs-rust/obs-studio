//! The C ABI of the decoder (`shared/media-playback/media-playback/decode.h`),
//! the playback clock (`clock.h`) and the frame description
//! (`frame-format.h`), which `media.c.h` calls in the hybrid build.

pub mod clock;
pub mod decode;
pub mod ffmpeg;
pub mod frame_format;
