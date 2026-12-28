//! The HEVC decoder configuration record: `plugins/obs-outputs/rtmp-hevc.c.h`,
//! which adapts FFmpeg's `libavformat/hevc.c`.
//!
//! The record holds a few fields of the parameter sets and the sets
//! themselves, so most of this reads fields only to step over them.

use std::borrow::Cow;

const VPS: u8 = 32;
const SPS: u8 = 33;
const PPS: u8 = 34;
/// The units a record keeps, in its order: VPS, SPS, PPS, prefix and suffix SEI.
const KEPT: [u8; 5] = [VPS, SPS, PPS, 39, 40];
/// `OBS_HEVC_MAX_{VPS,SPS,PPS}_COUNT`.
const MAX_SETS: [u16; 3] = [16, 16, 64];

/// The zeros the C puts behind a unit it parses.
const PADDING: usize = 64;
/// `HEVC_MAX_SHORT_TERM_REF_PIC_SETS`.
const MAX_SHORT_TERM_SETS: usize = 64;

/// The most a record adds to its input: 23 bytes of fields and 3 for each
/// array. A unit does not grow, since 2 bytes of size replace a start code.
pub const OVERHEAD: usize = 23 + 3 * KEPT.len();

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

type Parsed<T> = Result<T, Refusal>;

/// `HevcGetBitContext`: reads from a unit and the zeros behind it.
struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    /// Read the HRD parameters as the C does (#7863).
    original_hrd: bool,
}

impl Bits<'_> {
    /// The next `count` (1 to 32) bits, not consumed. The C reads whole 32-bit
    /// words, so its last read can end up to 3 bytes behind the last bit.
    fn peek(&self, count: u32) -> Parsed<u32> {
        let end = self.pos + count as usize;
        if end.div_ceil(32) * 4 > self.data.len() + PADDING {
            return Err(Refusal::Undefined);
        }
        let first = self.pos / 8;
        let window = (first..first + 5).fold(0u64, |window, at| {
            window << 8 | u64::from(self.data.get(at).copied().unwrap_or(0))
        });
        let value = window << (24 + self.pos % 8) >> (64 - count);
        Ok(value as u32)
    }

    fn get(&mut self, count: u32) -> Parsed<u32> {
        let value = self.peek(count)?;
        self.pos += count as usize;
        Ok(value)
    }

    fn flag(&mut self) -> Parsed<bool> {
        Ok(self.get(1)? != 0)
    }

    fn skip(&mut self, mut count: u32) -> Parsed<()> {
        while count > 0 {
            let step = count.min(32);
            self.get(step)?;
            count -= step;
        }
        Ok(())
    }

    /// `get_ue_golomb_long`
    fn ue(&mut self) -> Parsed<u32> {
        // 32 zeros count as 31, as in the C
        let zeros = (self.peek(32)? | 1).leading_zeros();
        self.skip(zeros)?;
        Ok(self.get(zeros + 1)?.wrapping_sub(1))
    }

    fn skip_ue(&mut self, count: usize) -> Parsed<()> {
        (0..count).try_for_each(|_| self.ue().map(drop))
    }

    /// `get_bits_left`, which can be negative.
    fn left(&self) -> i64 {
        self.data.len() as i64 * 8 - self.pos as i64
    }
}

/// The fields of `HEVCDecoderConfigurationRecord` that the units decide.
struct Fields {
    profile_space: u8,
    tier_flag: u8,
    profile_idc: u8,
    compatibility_flags: u32,
    constraint_flags: u64,
    level_idc: u8,
    min_spatial_segmentation_idc: u16,
    parallelism_type: u8,
    chroma_format: u8,
    bit_depth_luma_minus8: u8,
    bit_depth_chroma_minus8: u8,
    temporal_layers: u8,
    temporal_id_nested: u8,
}

impl Fields {
    fn new() -> Self {
        Self {
            profile_space: 0,
            tier_flag: 0,
            profile_idc: 0,
            compatibility_flags: u32::MAX,
            constraint_flags: 0xffff_ffff_ffff,
            level_idc: 0,
            // above the maximum: not set
            min_spatial_segmentation_idc: 4096 + 1,
            parallelism_type: 0,
            chroma_format: 0,
            bit_depth_luma_minus8: 0,
            bit_depth_chroma_minus8: 0,
            temporal_layers: 0,
            temporal_id_nested: 0,
        }
    }

    /// `hvcc_parse_ptl` and `hvcc_update_ptl`
    fn profile_tier_level(&mut self, bits: &mut Bits, max_sub_layers_minus1: u32) -> Parsed<()> {
        let profile_space = bits.get(2)? as u8;
        let tier_flag = bits.get(1)? as u8;
        let profile_idc = bits.get(5)? as u8;
        let compatibility_flags = bits.get(32)?;
        let constraint_flags = u64::from(bits.get(16)?) << 32 | u64::from(bits.get(32)?);
        let level_idc = bits.get(8)? as u8;

        self.profile_space = profile_space;
        // a level of the main tier says nothing about the high tier
        self.level_idc = if self.tier_flag < tier_flag {
            level_idc
        } else {
            self.level_idc.max(level_idc)
        };
        self.tier_flag = self.tier_flag.max(tier_flag);
        self.profile_idc = self.profile_idc.max(profile_idc);
        self.compatibility_flags &= compatibility_flags;
        self.constraint_flags &= constraint_flags;

        let mut present = [(false, false); 7];
        let present = &mut present[..max_sub_layers_minus1 as usize];
        for (profile, level) in present.iter_mut() {
            *profile = bits.flag()?;
            *level = bits.flag()?;
        }
        if max_sub_layers_minus1 > 0 {
            bits.skip(2 * (8 - max_sub_layers_minus1))?;
        }
        for &(profile, level) in present.iter() {
            if profile {
                bits.skip(88)?;
            }
            if level {
                bits.skip(8)?;
            }
        }
        Ok(())
    }

    fn vps(&mut self, bits: &mut Bits) -> Parsed<()> {
        bits.skip(12)?;
        let max_sub_layers_minus1 = bits.get(3)?;
        self.temporal_layers = self.temporal_layers.max(max_sub_layers_minus1 as u8 + 1);
        bits.skip(17)?;
        self.profile_tier_level(bits, max_sub_layers_minus1)
    }

    fn sps(&mut self, bits: &mut Bits) -> Parsed<()> {
        bits.skip(4)?; // sps_video_parameter_set_id
        let max_sub_layers_minus1 = bits.get(3)?;
        self.temporal_layers = self.temporal_layers.max(max_sub_layers_minus1 as u8 + 1);
        self.temporal_id_nested = bits.get(1)? as u8;
        self.profile_tier_level(bits, max_sub_layers_minus1)?;

        bits.ue()?; // sps_seq_parameter_set_id
        self.chroma_format = bits.ue()? as u8;
        if self.chroma_format == 3 {
            bits.skip(1)?; // separate_colour_plane_flag
        }
        bits.skip_ue(2)?; // width and height
        if bits.flag()? {
            bits.skip_ue(4)?; // conformance window
        }
        self.bit_depth_luma_minus8 = bits.ue()? as u8;
        self.bit_depth_chroma_minus8 = bits.ue()? as u8;
        let log2_max_pic_order_cnt_lsb_minus4 = bits.ue()?;

        // sps_sub_layer_ordering_info_present_flag
        let layers = if bits.flag()? {
            max_sub_layers_minus1 + 1
        } else {
            1
        };
        bits.skip_ue(3 * layers as usize)?;

        bits.skip_ue(6)?; // coding and transform block sizes and depths
        if bits.flag()? && bits.flag()? {
            scaling_list_data(bits)?;
        }
        bits.skip(2)?; // amp_enabled_flag, sample_adaptive_offset_enabled_flag
        if bits.flag()? {
            bits.skip(8)?; // pcm sample bit depths
            bits.skip_ue(2)?; // pcm coding block sizes
            bits.skip(1)?; // pcm_loop_filter_disabled_flag
        }

        short_term_ref_pic_sets(bits)?;
        if bits.flag()? {
            long_term_ref_pics(bits, log2_max_pic_order_cnt_lsb_minus4)?;
        }
        // sps_temporal_mvp_enabled_flag, strong_intra_smoothing_enabled_flag
        bits.skip(2)?;
        if bits.flag()? {
            self.vui(bits, max_sub_layers_minus1)?;
        }
        Ok(())
    }

    fn vui(&mut self, bits: &mut Bits, max_sub_layers_minus1: u32) -> Parsed<()> {
        // aspect_ratio_idc 255: the sample aspect ratio follows
        if bits.flag()? && bits.get(8)? == 255 {
            bits.skip(32)?;
        }
        if bits.flag()? {
            bits.skip(1)?; // overscan_appropriate_flag
        }
        if bits.flag()? {
            bits.skip(4)?; // video_format, video_full_range_flag
            if bits.flag()? {
                bits.skip(24)?; // colour description
            }
        }
        if bits.flag()? {
            bits.skip_ue(2)?; // chroma sample locations
        }
        bits.skip(3)?; // neutral_chroma, field_seq, frame_field_info
        if bits.flag()? {
            bits.skip_ue(4)?; // default display window
        }
        if bits.flag()? {
            bits.skip(64)?; // num_units_in_tick, time_scale
            if bits.flag()? {
                bits.ue()?; // num_ticks_poc_diff_one_minus1
            }
            if bits.flag()? {
                hrd_parameters(bits, max_sub_layers_minus1)?;
            }
        }
        if bits.flag()? {
            bits.skip(3)?;
            let min_spatial_segmentation_idc = bits.ue()? as u16;
            self.min_spatial_segmentation_idc = self
                .min_spatial_segmentation_idc
                .min(min_spatial_segmentation_idc);
            bits.skip_ue(4)?;
        }
        Ok(())
    }

    fn pps(&mut self, bits: &mut Bits) -> Parsed<()> {
        bits.skip_ue(2)?; // parameter set ids
        bits.skip(7)?;
        bits.skip_ue(3)?; // default reference counts, init_qp_minus26
        bits.skip(2)?;
        if bits.flag()? {
            bits.ue()?; // diff_cu_qp_delta_depth
        }
        bits.skip_ue(2)?; // chroma qp offsets
        bits.skip(4)?;
        let tiles = bits.flag()?;
        let entropy_coding_sync = bits.flag()?;
        self.parallelism_type = match (entropy_coding_sync, tiles) {
            (true, true) => 0, // mixed
            (true, false) => 3,
            (false, true) => 2,
            (false, false) => 1, // slices
        };
        Ok(())
    }
}

fn scaling_list_data(bits: &mut Bits) -> Parsed<()> {
    for size in 0..4 {
        for _ in 0..if size == 3 { 2 } else { 6 } {
            if bits.flag()? {
                // the DC coefficient of the larger sizes
                let coefficients = 64.min(1 << (4 + 2 * size)) + usize::from(size > 1);
                bits.skip_ue(coefficients)?;
            } else {
                bits.ue()?;
            }
        }
    }
    Ok(())
}

/// `parse_rps` for each set. A set can be predicted from the one before.
fn short_term_ref_pic_sets(bits: &mut Bits) -> Parsed<()> {
    let sets = bits.ue()? as usize;
    if sets > MAX_SHORT_TERM_SETS {
        return Err(Refusal::Malformed);
    }
    let mut previous = 0;
    for set in 0..sets {
        let mut delta_pocs = 0u32;
        if set > 0 && bits.flag()? {
            bits.skip(1)?; // delta_rps_sign
            bits.ue()?; // abs_delta_rps_minus1
            for _ in 0..=previous {
                // used_by_curr_pic_flag, else use_delta_flag
                if bits.flag()? || bits.flag()? {
                    delta_pocs += 1;
                }
            }
        } else {
            let negative = bits.ue()?;
            let positive = bits.ue()?;
            // A negative rest is a huge number in the C, which then reads on
            // until it leaves its buffer.
            if (u64::from(negative) + u64::from(positive)) * 2 > bits.left() as u64 {
                return Err(Refusal::Malformed);
            }
            delta_pocs = negative.wrapping_add(positive);
            for _ in 0..u64::from(negative) + u64::from(positive) {
                bits.ue()?;
                bits.skip(1)?;
            }
        }
        previous = delta_pocs;
    }
    Ok(())
}

fn long_term_ref_pics(bits: &mut Bits, log2_max_pic_order_cnt_lsb_minus4: u32) -> Parsed<()> {
    let pictures = bits.ue()?;
    if pictures > 31 {
        return Err(Refusal::Malformed);
    }
    let width = (log2_max_pic_order_cnt_lsb_minus4 as i32)
        .checked_add(4)
        .map_or(0, |width| width.min(16));
    for _ in 0..pictures {
        if width < 1 {
            return Err(Refusal::Undefined);
        }
        bits.skip(width as u32 + 1)?;
    }
    Ok(())
}

/// `skip_hrd_parameters`. Its result does not matter: the C goes on after a
/// `cpb_cnt_minus1` out of range too.
fn hrd_parameters(bits: &mut Bits, max_sub_layers_minus1: u32) -> Parsed<()> {
    let nal = bits.flag()?;
    let vcl = bits.flag()?;
    let mut sub_picture = false;
    if nal || vcl {
        sub_picture = bits.flag()?;
        if sub_picture {
            bits.skip(19)?;
        }
        bits.skip(8)?;
        if sub_picture {
            bits.skip(4)?;
        }
        bits.skip(15)?;
    }
    for _ in 0..=max_sub_layers_minus1 {
        // fixed_pic_rate_general_flag implies fixed_pic_rate_within_cvs_flag
        // (H.265 E.3.2); the C reads the second flag only without the first,
        // and leaves it 0 otherwise (#7863).
        let general = bits.flag()?;
        let fixed_within_cvs = if general {
            !bits.original_hrd
        } else {
            bits.flag()?
        };
        let low_delay = if fixed_within_cvs {
            bits.ue()?; // elemental_duration_in_tc_minus1
            false
        } else {
            bits.flag()?
        };
        let mut cpb_cnt_minus1 = 0;
        if !low_delay {
            cpb_cnt_minus1 = bits.ue()?;
            if cpb_cnt_minus1 > 31 {
                return Ok(());
            }
        }
        for _ in 0..usize::from(nal) + usize::from(vcl) {
            for _ in 0..=cpb_cnt_minus1 {
                bits.skip_ue(if sub_picture { 4 } else { 2 })?;
                bits.skip(1)?; // cbr_flag
            }
        }
    }
    Ok(())
}

/// `HVCCNALUnitArray`: the units of one type, each behind its 16-bit size.
#[derive(Default)]
struct Array {
    count: u16,
    units: Vec<u8>,
}

/// `ff_nal_unit_extract_rbsp`, without its padding: the unit less the
/// `emulation_prevention_three_byte`s behind its 2-byte header.
fn unescape(unit: &[u8]) -> Vec<u8> {
    let (header, mut rest) = unit.split_at(unit.len().min(2));
    let mut out = Vec::with_capacity(unit.len());
    out.extend_from_slice(header);
    while let Some(&byte) = rest.first() {
        if let [0, 0, 3, after @ ..] = rest {
            out.extend_from_slice(&[0, 0]);
            rest = after;
        } else {
            out.push(byte);
            rest = &rest[1..];
        }
    }
    out
}

/// The offset of the first `00 00 01` with a byte behind it, one less if a
/// zero is in front, or the length of `data`: `obs_nal_find_startcode`.
///
/// `obs_codec::nal::find_startcode` does the same, but that crate also has the
/// exports of libobs, which must not get into the plugin's archive.
fn find_startcode(data: &[u8]) -> usize {
    let code = data.windows(4).position(|bytes| bytes[..3] == [0, 0, 1]);
    match code {
        Some(at) if at > 0 && data[at - 1] == 0 => at - 1,
        Some(at) => at,
        None => data.len(),
    }
}

/// The units of an Annex B stream, without their start codes.
fn units(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = &data[find_startcode(data)..];
    core::iter::from_fn(move || {
        let zeros = rest.iter().take_while(|&&byte| byte == 0).count();
        // the zeros and the 1 behind them
        let unit = rest.get(zeros + 1..).filter(|unit| !unit.is_empty())?;
        let (unit, next) = unit.split_at(find_startcode(unit));
        rest = next;
        Some(unit)
    })
}

/// `has_start_code`
fn starts_with_startcode(data: &[u8]) -> bool {
    matches!(data, [0, 0, 1, _, ..] | [0, 0, 0, 1, _, ..])
}

/// `obs_parse_hevc_header`: the record of the parameter sets and SEI in
/// `data`. Data that does not begin with a start code is a record already.
///
/// # Errors
///
/// A parameter set is missing, there are too many, or one is not valid.
pub fn configuration_record(data: &[u8]) -> Result<Cow<'_, [u8]>, NoRecord> {
    configuration_record_reading(data, false)
}

/// [`configuration_record`] as the C makes it: there
/// `fixed_pic_rate_general_flag` does not imply
/// `fixed_pic_rate_within_cvs_flag`, and the rest of the HRD parameters is
/// read one field off (#7863). Only for the differential tests, which compare
/// the C with this where the two differ.
///
/// # Errors
///
/// As [`configuration_record`].
#[doc(hidden)]
pub fn original_configuration_record(data: &[u8]) -> Result<Cow<'_, [u8]>, NoRecord> {
    configuration_record_reading(data, true)
}

fn configuration_record_reading(
    data: &[u8],
    original_hrd: bool,
) -> Result<Cow<'_, [u8]>, NoRecord> {
    if !starts_with_startcode(data) {
        return Ok(Cow::Borrowed(data));
    }
    if data.len() < 6 {
        return Err(NoRecord {
            size: 0,
            refusal: Refusal::Malformed,
        });
    }
    record(data, original_hrd)
        .map(Cow::Owned)
        .map_err(|refusal| NoRecord {
            size: units(data).map(|unit| 4 + unit.len()).sum(),
            refusal,
        })
}

fn record(data: &[u8], original_hrd: bool) -> Parsed<Vec<u8>> {
    let mut fields = Fields::new();
    let mut arrays: [Array; KEPT.len()] = Default::default();
    let mut used_arrays = 0u8;

    for unit in units(data) {
        let Some(&header) = unit.first() else {
            continue;
        };
        let kind = header >> 1 & 0x3f;
        let Some(index) = KEPT.iter().position(|&kept| kept == kind) else {
            continue;
        };
        let array = &mut arrays[index];
        array
            .units
            .extend_from_slice(&(unit.len() as u16).to_be_bytes());
        array.units.extend_from_slice(unit);
        array.count = array.count.wrapping_add(1);
        if array.count == 1 {
            used_arrays = used_arrays.wrapping_add(1);
        }

        let unescaped = unescape(unit);
        // Too large for the C's reader, which then reads through NULL.
        if unescaped.len() >= (i32::MAX as usize - 64 * 8) / 8 {
            return Err(Refusal::Undefined);
        }
        let mut bits = Bits {
            data: &unescaped,
            pos: 16, // behind the header
            original_hrd,
        };
        match kind {
            VPS => fields.vps(&mut bits)?,
            SPS => fields.sps(&mut bits)?,
            PPS => fields.pps(&mut bits)?,
            _ => {}
        }
    }

    if arrays
        .iter()
        .zip(MAX_SETS)
        .any(|(array, max)| array.count == 0 || array.count > max)
    {
        return Err(Refusal::Malformed);
    }
    Ok(serialize(&fields, &arrays, used_arrays))
}

fn serialize(fields: &Fields, arrays: &[Array; KEPT.len()], used_arrays: u8) -> Vec<u8> {
    let mut min_spatial_segmentation_idc = fields.min_spatial_segmentation_idc;
    if min_spatial_segmentation_idc > 4096 {
        min_spatial_segmentation_idc = 0;
    }
    let parallelism_type = if min_spatial_segmentation_idc == 0 {
        0
    } else {
        fields.parallelism_type
    };

    let units: usize = arrays.iter().map(|array| array.units.len()).sum();
    let mut out = Vec::with_capacity(OVERHEAD + units);
    out.push(1); // configurationVersion
    out.push(fields.profile_space << 6 | fields.tier_flag << 5 | fields.profile_idc);
    out.extend_from_slice(&fields.compatibility_flags.to_be_bytes());
    out.extend_from_slice(&fields.constraint_flags.to_be_bytes()[2..]);
    out.push(fields.level_idc);
    out.extend_from_slice(&(min_spatial_segmentation_idc | 0xf000).to_be_bytes());
    out.push(parallelism_type | 0xfc);
    out.push(fields.chroma_format | 0xfc);
    out.push(fields.bit_depth_luma_minus8 | 0xf8);
    out.push(fields.bit_depth_chroma_minus8 | 0xf8);
    out.extend_from_slice(&[0, 0]); // avgFrameRate
    // constantFrameRate 0, and lengthSizeMinusOne 3: 4 bytes
    out.push(fields.temporal_layers << 3 | fields.temporal_id_nested << 2 | 3);

    out.push(used_arrays);
    for (array, kind) in arrays.iter().zip(KEPT) {
        if array.count == 0 {
            continue;
        }
        let complete = matches!(kind, VPS | SPS | PPS);
        out.push(u8::from(complete) << 7 | kind);
        out.extend_from_slice(&array.count.to_be_bytes());
        out.extend_from_slice(&array.units);
    }
    out
}
