//! AV1 for the FLV and MP4 outputs: `plugins/obs-outputs/rtmp-av1.c.h`, which
//! adapts FFmpeg's `libavformat/av1.c`.
//!
//! The walk over the OBUs is not the one in `obs_codec::av1`: that one cuts an
//! OBU to what the buffer holds, this one stops there.

/// The size of the record in front of the OBUs, all a record adds.
pub const RECORD_SIZE: usize = 4;

/// `obs_parse_av1_header`: the parts of the AV1 codec configuration record of
/// the OBUs in `data`: the record, the sequence header and the last metadata
/// OBU, which can be empty. Data that is a record already is the first part.
///
/// `None` if there is not exactly one sequence header, or something in `data`
/// is not valid.
#[must_use]
pub fn configuration_record(_data: &[u8]) -> Option<Record<'_>> {
    // RED stub (#7692)
    None
}

/// What [`configuration_record`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Record<'a> {
    Copy(&'a [u8]),
    New {
        record: [u8; RECORD_SIZE],
        sequence: &'a [u8],
        metadata: &'a [u8],
    },
}

impl Record<'_> {
    /// The bytes, one part after the other.
    #[must_use]
    pub fn parts(&self) -> [&[u8]; 3] {
        match self {
            Self::Copy(data) => [data, &[], &[]],
            Self::New {
                record,
                sequence,
                metadata,
            } => [record, sequence, metadata],
        }
    }
}

/// What a packet's frames say about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rating {
    pub keyframe: bool,
    pub priority: i32,
}

/// `serialize_av1_data`: the OBUs of `data` that an output keeps, in order.
/// Temporal delimiters, redundant frame headers and tile lists are left out,
/// and so is everything from an OBU that is not valid.
pub fn kept_obus(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    // RED stub (#7692)
    core::iter::once(data)
}

/// `rating` after the frames in `data`.
#[must_use]
pub fn rate(_data: &[u8], rating: Rating) -> Rating {
    // RED stub (#7692)
    rating
}
