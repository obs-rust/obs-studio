//! What the outputs need of a `struct encoder_packet`.

/// The tracks of an output: `MAX_AUDIO_MIXES` of `libobs/media-io/audio-io.h`.
pub const MAX_AUDIO_TRACKS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video {
        keyframe: bool,
    },
    /// `track` is below [`MAX_AUDIO_TRACKS`].
    Audio {
        track: usize,
    },
}

/// The times that a save shifts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Times {
    pub pts: i64,
    pub dts: i64,
    /// `dts` in microseconds.
    pub dts_usec: i64,
}

/// One packet. A clone is another reference to the same data, and a drop gives
/// the reference back.
pub trait Packet: Clone {
    fn kind(&self) -> Kind;
    /// Bytes of data.
    fn size(&self) -> usize;
    /// Ticks per second of `pts` and `dts`.
    fn timebase_den(&self) -> i32;
    fn times(&self) -> Times;
    fn set_times(&mut self, times: Times);
}
