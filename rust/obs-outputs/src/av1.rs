//! AV1 for the FLV and MP4 outputs: `plugins/obs-outputs/rtmp-av1.c.h`, which
//! adapts FFmpeg's `libavformat/av1.c`.
//!
//! The walk over the OBUs is not the one in `obs_codec::av1`: that one cuts an
//! OBU to what the buffer holds, this one stops there.

const OBU_SEQUENCE_HEADER: u8 = 1;
const OBU_TEMPORAL_DELIMITER: u8 = 2;
const OBU_FRAME_HEADER: u8 = 3;
const OBU_METADATA: u8 = 5;
const OBU_FRAME: u8 = 6;
const OBU_REDUNDANT_FRAME_HEADER: u8 = 7;
const OBU_TILE_LIST: u8 = 8;

/// `MAX_OBU_HEADER_SIZE`: 2 bytes and a size of up to 8.
const MAX_OBU_HEADER_SIZE: usize = 2 + 8;

/// The size of the record in front of the OBUs, all a record adds.
pub const RECORD_SIZE: usize = 4;

/// `Av1GetBitContext`. A read past the end is `None`: the C reads on, but
/// every caller then refuses the data.
struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    end: usize,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            end: data.len() * 8,
        }
    }

    fn get(&mut self, count: u32) -> Option<u32> {
        let mut value = 0;
        for _ in 0..count {
            if self.pos == self.end {
                return None;
            }
            let bit = self.data[self.pos / 8] >> (7 - self.pos % 8) & 1;
            value = value << 1 | u32::from(bit);
            self.pos += 1;
        }
        Some(value)
    }

    fn flag(&mut self) -> Option<bool> {
        Some(self.get(1)? != 0)
    }

    fn skip(&mut self, count: u32) -> Option<()> {
        self.get(count).map(drop)
    }

    /// At most 8 bytes, also if the last one says that more follow.
    fn leb128(&mut self) -> Option<u64> {
        let mut value = 0;
        for i in 0..8 {
            let byte = self.get(8)?;
            value |= u64::from(byte & 0x7f) << (i * 7);
            if byte & 0x80 == 0 {
                break;
            }
        }
        Some(value)
    }

    /// Steps over a `uvlc()`.
    fn skip_uvlc(&mut self) -> Option<()> {
        let mut leading_zeros = 0;
        while self.pos < self.end && !self.flag()? {
            leading_zeros += 1;
        }
        if leading_zeros < 32 {
            self.skip(leading_zeros)?;
        }
        Some(())
    }
}

struct Obu<'a> {
    kind: u8,
    /// The header, the size field and the payload.
    bytes: &'a [u8],
    header_len: usize,
}

impl<'a> Obu<'a> {
    /// `parse_obu_header`: the OBU at the start of `data`, if all of it is there.
    fn first(data: &'a [u8]) -> Option<Self> {
        let mut bits = Bits::new(&data[..data.len().min(MAX_OBU_HEADER_SIZE)]);
        if bits.flag()? {
            return None; // obu_forbidden_bit
        }
        let kind = bits.get(4)? as u8;
        let has_extension = bits.flag()?;
        let has_size = bits.flag()?;
        bits.skip(1)?;
        if has_extension {
            bits.skip(8)?;
        }
        let size = if has_size { Some(bits.leb128()?) } else { None };
        let header_len = bits.pos / 8;
        let len = match size {
            Some(size) => header_len.checked_add(usize::try_from(size).ok()?)?,
            None => data.len(),
        };
        Some(Self {
            kind,
            bytes: data.get(..len)?,
            header_len,
        })
    }

    fn payload(&self) -> &'a [u8] {
        &self.bytes[self.header_len..]
    }
}

/// The fields of a sequence header that a record repeats.
#[derive(Default)]
struct Sequence {
    profile: u8,
    level: u8,
    tier: bool,
    bit_depth: u8,
    monochrome: bool,
    subsampling_x: bool,
    subsampling_y: bool,
    chroma_sample_position: u8,
}

impl Sequence {
    /// `parse_sequence_header`. The header must end where its trailing bits
    /// begin.
    fn parse(payload: &[u8]) -> Option<Self> {
        let last = payload.iter().rposition(|&byte| byte != 0)?;
        let mut bits = Bits::new(&payload[..=last]);
        // less the trailing one bit and the zeros behind it
        bits.end -= payload[last].trailing_zeros() as usize + 1;
        if bits.end >= i32::MAX as usize - 64 * 8 {
            return None;
        }

        let mut sequence = Self {
            profile: bits.get(3)? as u8,
            ..Self::default()
        };
        bits.skip(1)?; // still_picture
        let reduced_still_picture_header = bits.flag()?;
        if reduced_still_picture_header {
            sequence.level = bits.get(5)? as u8;
        } else {
            sequence.operating_points(&mut bits)?;
        }

        let width_bits = bits.get(4)? + 1;
        let height_bits = bits.get(4)? + 1;
        bits.skip(width_bits)?;
        bits.skip(height_bits)?;
        if !reduced_still_picture_header && bits.flag()? {
            bits.skip(7)?; // frame id lengths
        }
        // use_128x128_superblock, enable_filter_intra, enable_intra_edge_filter
        bits.skip(3)?;
        if !reduced_still_picture_header {
            bits.skip(4)?;
            let enable_order_hint = bits.flag()?;
            if enable_order_hint {
                bits.skip(2)?;
            }
            // seq_choose_screen_content_tools, else seq_force_screen_content_tools
            if (bits.flag()? || bits.flag()?) && !bits.flag()? {
                bits.skip(1)?; // seq_force_integer_mv
            }
            if enable_order_hint {
                bits.skip(3)?; // order_hint_bits_minus_1
            }
        }
        bits.skip(3)?; // enable_superres, enable_cdef, enable_restoration
        sequence.color_config(&mut bits)?;
        bits.skip(1)?; // film_grain_params_present
        (bits.pos == bits.end).then_some(sequence)
    }

    /// The timing and decoder model, and the level and tier of the first
    /// operating point.
    fn operating_points(&mut self, bits: &mut Bits) -> Option<()> {
        let mut buffer_delay_length = None;
        if bits.flag()? {
            bits.skip(64)?; // num_units_in_display_tick, time_scale
            if bits.flag()? {
                bits.skip_uvlc()?; // num_ticks_per_picture_minus_1
            }
            if bits.flag()? {
                buffer_delay_length = Some(bits.get(5)? + 1);
                bits.skip(42)?;
            }
        }
        let initial_display_delay_present = bits.flag()?;
        let points = bits.get(5)? + 1;
        for point in 0..points {
            bits.skip(12)?; // operating_point_idc
            let level = bits.get(5)? as u8;
            let tier = level > 7 && bits.flag()?;
            if let Some(length) = buffer_delay_length
                && bits.flag()?
            {
                bits.skip(2 * length + 1)?;
            }
            if initial_display_delay_present && bits.flag()? {
                bits.skip(4)?;
            }
            if point == 0 {
                self.level = level;
                self.tier = tier;
            }
        }
        Some(())
    }

    /// `parse_color_config`
    fn color_config(&mut self, bits: &mut Bits) -> Option<()> {
        const MAIN: u8 = 0;
        const HIGH: u8 = 1;
        const PROFESSIONAL: u8 = 2;
        /// Primaries, transfer and matrix of sRGB, which has no subsampling.
        const SRGB: [u32; 3] = [1, 13, 0];

        let high_bit_depth = bits.flag()?;
        let twelve_bit = self.profile == PROFESSIONAL && high_bit_depth && bits.flag()?;
        self.bit_depth = 8 + 2 * u8::from(high_bit_depth) + 2 * u8::from(twelve_bit);
        self.monochrome = self.profile != HIGH && bits.flag()?;
        let color = if bits.flag()? {
            [bits.get(8)?, bits.get(8)?, bits.get(8)?]
        } else {
            [2; 3] // unspecified
        };

        if self.monochrome {
            bits.skip(1)?; // color_range
            self.subsampling_x = true;
            self.subsampling_y = true;
            return Some(());
        }
        if color != SRGB {
            bits.skip(1)?; // color_range
            (self.subsampling_x, self.subsampling_y) = match self.profile {
                MAIN => (true, true),
                HIGH => (false, false),
                _ if twelve_bit => {
                    let x = bits.flag()?;
                    (x, x && bits.flag()?)
                }
                _ => (true, false),
            };
            if self.subsampling_x && self.subsampling_y {
                self.chroma_sample_position = bits.get(2)? as u8;
            }
        }
        bits.skip(1) // separate_uv_delta_q
    }

    fn record(&self) -> [u8; RECORD_SIZE] {
        [
            1 << 7 | 1, // marker and version
            self.profile << 5 | self.level,
            u8::from(self.tier) << 7
                | u8::from(self.bit_depth > 8) << 6
                | u8::from(self.bit_depth == 12) << 5
                | u8::from(self.monochrome) << 4
                | u8::from(self.subsampling_x) << 3
                | u8::from(self.subsampling_y) << 2
                | self.chroma_sample_position,
            0,
        ]
    }
}

/// `obs_parse_av1_header`: the parts of the AV1 codec configuration record of
/// the OBUs in `data`: the record, the sequence header and the last metadata
/// OBU, which can be empty. Data that is a record already is the first part.
///
/// `None` if there is not exactly one sequence header, or something in `data`
/// is not valid.
#[must_use]
pub fn configuration_record(data: &[u8]) -> Option<Record<'_>> {
    if let [first, ..] = data
        && first & 0x80 != 0
    {
        let is_record = first & 0x7f == 1 && data.len() >= 4;
        return is_record.then_some(Record::Copy(data));
    }

    let mut sequence = None;
    let mut metadata: &[u8] = &[];
    let mut rest = data;
    while !rest.is_empty() {
        let obu = Obu::first(rest)?;
        rest = &rest[obu.bytes.len()..];
        match obu.kind {
            OBU_SEQUENCE_HEADER => {
                if sequence.is_some() {
                    return None;
                }
                sequence = Some((Sequence::parse(obu.payload())?.record(), obu.bytes));
            }
            OBU_METADATA => {
                if obu.payload().is_empty() {
                    return None;
                }
                metadata = obu.bytes;
            }
            _ => {}
        }
    }
    let (record, sequence) = sequence?;
    Some(Record::New {
        record,
        sequence,
        metadata,
    })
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

impl Rating {
    /// `compute_av1_keyframe_priority`, for the first byte of a frame header.
    /// A priority that is set already stays, and `keyframe` with it.
    fn update(&mut self, header: u8) {
        let show_existing_frame = header & 0x80 != 0;
        if self.priority != 0 || show_existing_frame {
            return;
        }
        let show_frame = header & 0x10 != 0;
        self.priority = match header >> 5 & 3 {
            0 => {
                self.keyframe = true;
                3
            }
            1 if show_frame => 1,
            1 => 2,
            2 => 3, // intra only
            _ => 2, // switch frame
        };
    }
}

/// `serialize_av1_data`: the OBUs of `data` that an output keeps, in order.
/// Temporal delimiters, redundant frame headers and tile lists are left out,
/// and so is everything from an OBU that is not valid.
pub fn kept_obus(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    walk(data).map(|(_, obu)| obu.bytes)
}

/// `rating` after the frames in `data`.
#[must_use]
pub fn rate(data: &[u8], mut rating: Rating) -> Rating {
    for (at, obu) in walk(data) {
        if obu.kind == OBU_FRAME || obu.kind == OBU_FRAME_HEADER {
            // As in the C, a frame without a payload is rated by the byte
            // behind it. At the end of the packet the C reads one too far;
            // that frame changes nothing here.
            if let Some(&header) = data.get(at + obu.header_len) {
                rating.update(header);
            }
        }
    }
    rating
}

/// The kept OBUs with their offsets.
fn walk(data: &[u8]) -> impl Iterator<Item = (usize, Obu<'_>)> {
    let mut at = 0;
    core::iter::from_fn(move || {
        let obu = Obu::first(&data[at..])?;
        let start = at;
        at += obu.bytes.len();
        Some((start, obu))
    })
    .filter(|(_, obu)| {
        !matches!(
            obu.kind,
            OBU_TEMPORAL_DELIMITER | OBU_REDUNDANT_FRAME_HEADER | OBU_TILE_LIST
        )
    })
}
