//! The HEVC decoder configuration record: `plugins/obs-outputs/rtmp-hevc.c.h`,
//! which adapts FFmpeg's `libavformat/hevc.c`.
//!
//! The record holds a few fields of the parameter sets and the sets
//! themselves, so most of this reads fields only to step over them.

use std::borrow::Cow;

/// The most a record adds to its input.
pub const OVERHEAD: usize = 0;

/// Why a unit was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A value or a number of parameter sets that the C refuses too.
    Malformed,
    /// The C has undefined behavior here: it reads past its padded copy of the
    /// unit, or shifts by a width out of range.
    Undefined,
}

/// No record for this input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoRecord {
    /// What `obs_parse_hevc_header()` returns although it sets no header: the
    /// size of all units with a 4-byte length each.
    pub size: usize,
    pub refusal: Refusal,
}

/// `obs_parse_hevc_header`: the record of the parameter sets and SEI in
/// `data`. Data that does not begin with a start code is a record already.
///
/// # Errors
///
/// A parameter set is missing, there are too many, or one is not valid.
pub fn configuration_record(_data: &[u8]) -> Result<Cow<'_, [u8]>, NoRecord> {
    // RED stub (#7692)
    Err(NoRecord {
        size: 0,
        refusal: Refusal::Malformed,
    })
}
