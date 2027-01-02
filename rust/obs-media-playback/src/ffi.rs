//! The C ABI of the decoder (`shared/media-playback/media-playback/decode.h`),
//! the playback clock (`clock.h`), the frame description (`frame-format.h`),
//! the requests to the media thread (`control.h`), what it asks of FFmpeg
//! when it opens and seeks (`open-options.h`), the preload cache's
//! playback cursor (`cursor.h`), its thread's loop (`cache-thread.h`), the
//! media thread's loop (`media-thread.h`), the frame pump (`frame-pump.h`),
//! the frame build (`frame-build.h`), the open and the seek
//! (`open-seek.h`), the FFmpeg glue's order (`media-glue.h`), the
//! public lifecycle (`media-life.h`) and the preload cache's public
//! lifecycle and send glue (`cache-life.h`), which
//! `media.c.h` and `cache.c.h` call in the hybrid build.

pub mod cache_life;
pub mod cache_thread;
pub mod clock;
pub mod control;
pub mod cursor;
pub mod decode;
pub mod ffmpeg;
pub mod frame_build;
pub mod frame_format;
pub mod frame_pump;
pub mod media_glue;
pub mod media_life;
pub mod media_thread;
pub mod open_options;
pub mod open_seek;
