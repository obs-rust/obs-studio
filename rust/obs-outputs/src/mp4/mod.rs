//! The boxes of the MP4 and MOV outputs: `plugins/obs-outputs/mp4-mux.c.h`.
//!
//! ISO/IEC 14496-12, and Apple's QuickTime File Format (QTFF) where a box says
//! so. The muxer's queues and the file stay in C: it describes the movie with
//! plain values ([`Movie`]), and these functions write the bytes in one pass.

use core::mem::MaybeUninit;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavor {
    /// ISO/IEC 14496-12
    Mp4,
    /// Apple QuickTime
    Mov,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
    Chapters,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    /// Gets a sample description without an entry.
    Unknown,
    H264,
    Hevc,
    Av1,
    ProRes,
    Aac,
    Opus,
    Flac,
    Alac,
    PcmI16,
    PcmI24,
    PcmF32,
    Text,
}

/// `struct chunk`: samples of one track that follow each other in the file.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chunk {
    pub offset: u64,
    pub size: u32,
    pub samples: u32,
}

/// `struct sample_delta`: `count` samples with the same duration.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SampleDelta {
    pub count: u32,
    pub delta: u32,
}

/// `struct sample_offset`: `count` samples with the same composition offset.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SampleOffset {
    pub count: u32,
    pub offset: i32,
}

/// `struct fragment_sample`
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FragmentSample {
    pub size: u32,
    pub offset: i32,
    pub duration: u32,
}

/// Codec configuration from the encoder.
#[derive(Clone, Copy, Debug)]
pub struct Config<'a> {
    pub data: &'a [u8],
    /// The size an `hvcC` box announces, more than `data` has if the encoder's
    /// HEVC header is not valid (#7862).
    pub size: usize,
}

/// What a video track's sample description says about the pictures.
#[derive(Clone, Copy, Debug, Default)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub primaries: u16,
    pub transfer: u16,
    pub matrix: u16,
    pub full_range: bool,
    /// The nominal peak level of PQ or HLG video in nits.
    pub hdr_peak: Option<f32>,
    /// The four characters of a ProRes variant.
    pub prores_tag: [u8; 4],
}

/// What an audio track's sample description says about the sound.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sound {
    pub channels: u32,
    /// `enum speaker_layout`
    pub speakers: i32,
    /// Of the audio output; Opus tracks can differ.
    pub sample_rate: u32,
    /// Audio frames in a packet.
    pub frame_size: u32,
    /// In bit/s, 0 if not known.
    pub bitrate: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Track<'a> {
    pub kind: Kind,
    pub codec: Codec,
    pub id: u32,
    pub samples: u64,
    /// In 1/`timebase_den` seconds.
    pub duration: u64,
    pub timebase_den: u32,
    pub timescale: u32,
    pub first_pts: i64,
    /// The composition offset of the first sample.
    pub first_offset: i64,
    /// The size of every sample, or 0 if they differ.
    pub sample_size: u32,
    pub needs_ctts: bool,

    pub sample_sizes: &'a [u32],
    pub chunks: &'a [Chunk],
    pub deltas: &'a [SampleDelta],
    pub offsets: &'a [SampleOffset],
    pub sync_samples: &'a [u32],
    /// The samples of the fragment that is written next.
    pub fragment_samples: &'a [FragmentSample],

    pub picture: Picture,
    pub sound: Sound,
    pub config: Option<Config<'a>>,
    pub name: Option<&'a [u8]>,
    pub encoder_id: Option<&'a [u8]>,
    /// The encoder's settings as JSON.
    pub settings: Option<&'a [u8]>,
}

#[derive(Clone, Copy, Debug)]
pub struct Movie<'a> {
    pub flavor: Flavor,
    /// `MP4_USE_MDTA_KEY_VALUE`
    pub use_mdta: bool,
    /// `MP4_WRITE_ENCODER_INFO`
    pub write_encoder_info: bool,
    /// `MP4_USE_NEGATIVE_CTS`
    pub negative_cts: bool,
    /// Seconds since 1904.
    pub creation_time: u64,
    pub next_track_id: u32,
    pub fragments_written: u32,
    /// The name and version of the program.
    pub tool: &'a [u8],
    pub tracks: &'a [Track<'a>],
    pub chapters: Option<&'a Track<'a>>,
}

/// What the muxer logs about a file that players may not take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warning {
    DurationTooLarge,
    SampleRateTooHigh,
    /// No ISO layout for this `enum speaker_layout`.
    NoIsoLayout(i32),
    NoMovLayout,
    /// The track with this ID.
    TooManySamples(u32),
}

pub fn file_type(_: &Movie, _: bool, _: &mut [MaybeUninit<u8>]) -> usize {
    0
}

pub fn movie_contents(_: &Movie, _: bool, _: &mut [MaybeUninit<u8>]) -> (usize, Vec<Warning>) {
    (0, Vec::new())
}

pub fn fragment_contents(_: &Movie, _: u64, _: &mut [MaybeUninit<u8>]) -> usize {
    0
}
