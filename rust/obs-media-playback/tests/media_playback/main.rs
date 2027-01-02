//! obs-media-playback tests: a module of the core category binary
//! (`obs-tests-core`, rust/obs-data/tests/core.rs), not a binary of its own.

mod cache_life;
mod cache_life_parity;
mod cache_thread;
mod cache_thread_parity;
mod clock;
mod clock_parity;
mod control;
mod control_parity;
mod cursor;
mod cursor_parity;
mod decode;
mod decode_layout;
mod decode_parity;
mod fake_host;
mod frame_build;
mod frame_build_parity;
mod frame_format;
mod frame_format_parity;
mod frame_pump;
mod frame_pump_parity;
mod media_glue;
mod media_glue_parity;
mod media_life;
mod media_life_parity;
mod media_thread;
mod media_thread_parity;
mod open_options;
mod open_options_parity;
mod open_seek;
mod open_seek_parity;
