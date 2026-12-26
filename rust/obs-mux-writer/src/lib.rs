//! Rust port of what the ffmpeg-mux outputs of `plugins/obs-ffmpeg`
//! (`obs-ffmpeg-mux.c.h`, #7693, step 3) do with their packets.
//!
//! [`replay`] is the replay buffer: which packets it keeps, and the packets of
//! a save. The output's callbacks, its settings and signals, and the thread
//! that writes a save stay in C.

#![forbid(unsafe_code)]

pub mod packet;
pub mod replay;
