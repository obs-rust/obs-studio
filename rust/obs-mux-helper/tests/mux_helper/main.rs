//! Tier 1 for `obs-mux-helper` (#7693, step 2), against a stand-in for FFmpeg
//! and the C library. The cases that run the built helper process and compare
//! its files with the C helper's are in
//! `obs-studio-rust/tests/cli/ffmpeg_mux_helper.rs`.

mod args;
mod queue;
mod recording;
mod run;
mod stand_in;
mod uploads;
mod writer;
