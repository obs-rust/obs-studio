//! The C ABI of the decoder (`shared/media-playback/media-playback/decode.h`),
//! the playback clock (`clock.h`), the frame description (`frame-format.h`),
//! the requests to the media thread (`control.h`) and what it asks of FFmpeg
//! when it opens and seeks (`open-options.h`), which `media.c.h` calls in the
//! hybrid build.

pub mod clock;
pub mod control;
pub mod decode;
pub mod ffmpeg;
pub mod frame_format;
pub mod open_options;
