//! Rust port of `shared/media-playback/`, which plays every media source and
//! stinger (Phase 11 of the testing policy, #7691).
//!
//! Ported so far: [`decode`], the decoder and packet queue of one stream
//! (`decode.c.h`); [`clock`], the playback clock of the media thread and the
//! preload cache (`clock.c.h`); [`frame_format`], what a decoded frame's
//! format and color values become in the frames the media thread sends
//! (`frame-format.c.h`); [`control`], the requests to the media thread and
//! what each of its turns takes from them (`control.c.h`);
//! [`open_options`], what the media thread asks of FFmpeg when it opens and
//! seeks (`open-options.c.h`); [`cursor`], the playback cursor of the
//! preload cache's thread (`cursor.c.h`); [`cache_thread`], that thread's
//! loop (`cache-thread.c.h`), which calls the cache through a C table of its
//! steps; [`media_thread`], the media thread's loop (`media-thread.c.h`),
//! which calls the media through such a table; [`frame_pump`], the order
//! in which the media reads and decodes its next frames and the preload
//! cache decodes the whole media (`frame-pump.c.h`), through two more;
//! [`frame_build`], how the media turns a decoded frame into the audio or
//! video frame OBS takes and where it sends it (`frame-build.c.h`), through
//! two more; [`open_seek`], the order in which the media opens its input
//! and seeks (`open-seek.c.h`), through two more; [`media_glue`], the
//! order of the media's FFmpeg glue: the packet read, the scaler check, the
//! duration measurement and the interrupt throttle (`media-glue.c.h`),
//! through four more; [`media_life`], the media's public lifecycle: its
//! init, free, requests and getters (`media-life.c.h`), through one more;
//! and [`cache_life`], the preload cache's public lifecycle and send glue:
//! its init, free, requests and getters, the dispatch of its next frames and
//! the plane layout of its audio (`cache-life.c.h`), through one more.
//! The media thread's FFmpeg calls are still C and use them through
//! `decode.h`, `clock.h`, `frame-format.h`, `control.h`, `open-options.h`,
//! `media-thread.h`, `frame-pump.h`, `frame-build.h`, `open-seek.h`,
//! `media-glue.h`, `media-life.h` and `cache-life.h`.
//!
//! No crate links FFmpeg. As in the media-remux port, its calls and struct
//! layouts stay in a private C file (`decode-ffmpeg.c.h`), which [`ffi`] puts
//! behind owned Rust types.

#![deny(unsafe_code)]

pub mod cache_life;
pub mod cache_thread;
pub mod clock;
pub mod control;
pub mod cursor;
pub mod decode;
#[allow(unsafe_code)] // the C ABI shim
pub mod ffi;
pub mod frame_build;
pub mod frame_format;
pub mod frame_pump;
pub mod media_glue;
pub mod media_life;
pub mod media_thread;
pub mod open_options;
pub mod open_seek;
pub mod queue;
