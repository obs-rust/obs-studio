//! The sample description of a track, `stsd`, with the codec configuration.

use super::{Codec, Config, Flavor, Kind, Movie, Picture, Sound, Track, Warning, Writer};

/// `enum speaker_layout`
mod speakers {
    pub const UNKNOWN: i32 = 0;
    pub const MONO: i32 = 1;
    pub const STEREO: i32 = 2;
    pub const LAYOUT_2_1: i32 = 3;
    pub const LAYOUT_4_0: i32 = 4;
    pub const LAYOUT_4_1: i32 = 5;
    pub const LAYOUT_5_1: i32 = 6;
    pub const LAYOUT_7_1: i32 = 8;
}

/// `TEXT_STUB_HEADER`: FFmpeg's description of a chapter track.
const TEXT_ENTRY: [u8; 43] = [
    0, 0, 0, 1, // display flags
    0, 0, // justification
    0, 0, 0, 0, // background color
    0, 0, 0, 0, 0, 0, 0, 0, // text box
    0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, // style
    0, 0, 0, 13, b'f', b't', b'a', b'b', 0, 1, // font table with one entry
    0, 1, 0, // font 1 without a name
];

/// 8.5.2
///
/// ISO/IEC 14496-12:2022 wants version 1 for more than two channels, but older
/// readers (VLC 3 among them) take a version 1 sound entry for a QuickTime one
/// and miss the configuration behind it. Codecs with a configuration of their
/// own get version 0, as from FFmpeg. Only PCM has none and uses version 1.
pub(super) fn sample_description(w: &mut Writer, movie: &Movie, track: &Track) {
    let version = u8::from(
        track.kind == Kind::Audio
            && movie.flavor != Flavor::Mov
            && track.codec.is_pcm()
            && track.sound.channels > 2,
    );
    w.full_box(b"stsd", version, 0, |w| {
        w.u32(1);
        match (track.kind, movie.flavor) {
            (Kind::Video, _) => video(w, movie, track),
            (Kind::Audio, Flavor::Mov) => mov_audio(w, track),
            (Kind::Audio, Flavor::Mp4) => mp4_audio(w, track, version),
            (Kind::Chapters, _) => w.full_box(b"text", 0, 0, |w| {
                w.u32(1);
                w.put(&TEXT_ENTRY);
            }),
        }
    });
}

fn video(w: &mut Writer, movie: &Movie, track: &Track) {
    let picture = &track.picture;
    let (name, config_name) = match track.codec {
        Codec::H264 => (b"avc1", Some(b"avcC")),
        Codec::Hevc => (b"hvc1", Some(b"hvcC")),
        Codec::Av1 => (b"av01", Some(b"av1C")),
        Codec::ProRes => (&picture.prores_tag, None),
        _ => return,
    };
    w.boxed(name, |w| {
        visual_sample_entry(w, movie, track);
        if let (Some(name), Some(config)) = (config_name, track.config) {
            configuration(w, name, config);
        }
        // 12.1.5
        w.boxed(b"colr", |w| {
            w.put(b"nclx");
            w.u16s(&[picture.primaries, picture.transfer, picture.matrix]);
            w.u8(u8::from(picture.full_range) << 7);
        });
        if track.codec != Codec::H264 {
            hdr(w, picture);
        }
        // 12.1.4
        w.boxed(b"pasp", |w| w.u32s(&[1, 1]));
    });
}

/// ISO/IEC 14496-15, 5.4.2.1 and 8.4.1.1, and AV1 ISOBMFF 2.3
fn configuration(w: &mut Writer, name: &[u8; 4], config: Config) {
    let start = w.len();
    w.boxed(name, |w| w.put(config.data));
    w.patch(start, (config.size + 8) as u32);
}

/// 12.1.3
fn visual_sample_entry(w: &mut Writer, movie: &Movie, track: &Track) {
    w.put(&[0; 6]);
    w.u16(1); // data reference
    w.u32(0);
    if movie.flavor == Flavor::Mov {
        w.put(b"OBSS"); // vendor
        w.u32s(&[0x200, 0x200]); // normal temporal and spatial quality
    } else {
        w.put(&[0; 12]);
    }
    w.u16(track.picture.width as u16);
    w.u16(track.picture.height as u16);
    w.u32s(&[0x0048_0000, 0x0048_0000]); // 72 dpi
    w.u32(0);
    w.u16(1); // frames in a sample

    // the encoder's name: its length, the text, and zeros
    let id = track.encoder_id.unwrap_or_default();
    let id = &id[..id.len().min(31)];
    let mut name = [0; 32];
    name[0] = id.len() as u8;
    name[1..=id.len()].copy_from_slice(id);
    w.put(&name);

    w.u16(0x18); // depth
    w.u16(0xffff);
}

/// 12.1.6, 12.1.7: what OBS says about all HDR video
fn hdr(w: &mut Writer, picture: &Picture) {
    let Some(peak) = picture.hdr_peak else {
        return;
    };
    w.boxed(b"clli", |w| w.u16s(&[peak as u16, peak as u16]));
    w.boxed(b"mdcv", |w| {
        // the primaries and white point of Display P3
        w.u16s(&[13250, 34500, 7500, 3000, 34000, 16000, 15635, 16450]);
        w.u32((peak as u32).wrapping_mul(10_000));
        w.u32(0);
    });
}

fn mp4_audio(w: &mut Writer, track: &Track, version: u8) {
    let config = track.config.map(|config| config.data);
    let name = match track.codec {
        Codec::Aac => b"mp4a",
        Codec::Opus => b"Opus",
        Codec::Flac => b"fLaC",
        // its entry needs the encoder's data
        Codec::Alac if config.is_some() => b"alac",
        Codec::PcmF32 => b"fpcm",
        Codec::PcmI16 | Codec::PcmI24 => b"ipcm",
        _ => return,
    };
    w.boxed(name, |w| {
        audio_sample_entry(w, Flavor::Mp4, track, version);
        match (track.codec, config) {
            (Codec::Aac, config) => elementary_stream(w, track, config.unwrap_or_default()),
            (Codec::Opus, Some(config)) => opus_configuration(w, config),
            (Codec::Flac, Some(config)) => w.full_box(b"dfLa", 0, 0, |w| {
                // the last metadata block, STREAMINFO, with a 24-bit size
                w.u32(1 << 31 | config.len() as u32 & 0xff_ffff);
                w.put(config);
            }),
            (Codec::Alac, Some(config)) => w.put(config),
            _ => {}
        }
        if track.codec.is_pcm() || track.sound.channels > 2 {
            channel_layout(w, track.sound.speakers);
        }
        // ISO/IEC 23003-5, 5.1
        if track.codec.is_pcm() {
            w.full_box(b"pcmC", 0, 0, |w| {
                w.u8(1); // little endian
                w.u8(match track.codec {
                    Codec::PcmI16 => 16,
                    Codec::PcmI24 => 24,
                    _ => 32,
                });
            });
        }
    });
}

/// QTFF: sound sample description, version 1 and 2
fn mov_audio(w: &mut Writer, track: &Track) {
    let (name, version) = match track.codec {
        codec if codec.is_pcm() => (b"lpcm", 2),
        Codec::Aac | Codec::Alac => {
            let Sound {
                channels,
                sample_rate,
                ..
            } = track.sound;
            let version = if channels > 2 || sample_rate > u16::MAX.into() {
                2
            } else {
                1
            };
            let name = if track.codec == Codec::Aac {
                b"mp4a"
            } else {
                b"alac"
            };
            (name, version)
        }
        _ => return,
    };
    w.boxed(name, |w| {
        audio_sample_entry(w, Flavor::Mov, track, version);
        if version == 1 {
            let config = track.config.map(|config| config.data).unwrap_or_default();
            w.boxed(b"wave", |w| {
                w.boxed(b"frma", |w| w.put(name));
                if track.codec == Codec::Aac {
                    elementary_stream(w, track, config);
                } else {
                    w.put(config);
                }
                w.u32s(&[8, 0]); // the terminator
            });
        }
        mov_channel_layout(w, track);
    });
}

/// 12.2.3
fn audio_sample_entry(w: &mut Writer, flavor: Flavor, track: &Track, version: u8) {
    let is_mov = flavor == Flavor::Mov;
    let is_pcm = track.codec.is_pcm();
    let channels = track.sound.channels;
    let sample_rate = track.timescale;
    let pcm = |value: u32| if is_pcm { value } else { 0 };
    let bytes_per_channel = track.sample_size.checked_div(channels).unwrap_or(0);

    w.put(&[0; 6]);
    w.u16(1); // data reference
    w.u16(version.into());
    w.put(&[0; 6]);

    if version == 2 {
        w.u16s(&[3, 16, 0xfffe, 0]);
        w.u32(0x0001_0000);
        w.u32(72); // the size of this structure
        w.put(&f64::from(sample_rate).to_be_bytes());
        w.u32(channels);
        w.u32(0x7f00_0000);
        w.u32(pcm(bytes_per_channel.wrapping_mul(8)));
        // QTFF's LPCM flags: 1 float, 4 signed integer, 8 packed
        w.u32(match track.codec {
            Codec::PcmF32 => 1 | 8,
            Codec::PcmI16 | Codec::PcmI24 => 4 | 8,
            _ => 0,
        });
        w.u32(pcm(track.sample_size)); // bytes in a packet
        w.u32(pcm(1)); // frames in a packet
        return;
    }

    w.u16(channels as u16);
    // FLAC has 16 bits and ALAC 24, but both describe themselves
    w.u16(if !is_mov && track.codec == Codec::Alac {
        24
    } else {
        16
    });
    w.u16(if is_mov && !is_pcm { 0xfffe } else { 0 }); // compression ID
    w.u16(0);

    // The field has 16 bits. Version 1 could add an "srat" box, which most
    // software does not read. Codecs have the rate in their data, and FFmpeg
    // takes the timescale for PCM.
    let sample_rate = if sample_rate > u16::MAX.into() {
        w.warnings.push(Warning::SampleRateTooHigh);
        0
    } else {
        sample_rate
    };
    w.u32(sample_rate << 16);

    if is_mov && version == 1 {
        w.u32(if is_pcm { 1 } else { track.sound.frame_size });
        w.u32(pcm(bytes_per_channel));
        w.u32(pcm(track.sample_size));
        w.u32(2); // bytes in a sample, for all but 8 bits
    }
}

/// The header of an ISO/IEC 14496-1 descriptor.
fn descriptor(w: &mut Writer, tag: u8, size: usize) {
    let seven_bits = |shift: u32| (size >> shift) as u8;
    w.put(&[
        tag,
        seven_bits(21) | 0x80,
        seven_bits(14) | 0x80,
        seven_bits(7) | 0x80,
        seven_bits(0) & 0x7f,
    ]);
}

/// ISO/IEC 14496-14, 5.6
fn elementary_stream(w: &mut Writer, track: &Track, config: &[u8]) {
    const HEADER: usize = 5;
    let specific_info = if config.is_empty() {
        0
    } else {
        HEADER + config.len()
    };
    w.full_box(b"esds", 0, 0, |w| {
        // ES_Descriptor
        descriptor(w, 3, 3 + HEADER + 13 + specific_info + HEADER + 1);
        w.u16(track.id as u16);
        w.u8(0);
        // DecoderConfigDescriptor
        descriptor(w, 4, 13 + specific_info);
        w.u8(0x40); // AAC
        w.u8(0x15); // an audio stream
        w.put(&[0; 3]); // buffer size
        w.u32s(&[track.sound.bitrate, track.sound.bitrate]); // maximum, average
        // DecoderSpecificInfo
        if !config.is_empty() {
            descriptor(w, 5, config.len());
            w.put(config);
        }
        // SLConfigDescriptor: predefined for MP4
        descriptor(w, 6, 1);
        w.u8(2);
    });
}

/// Encapsulation of Opus in ISO Base Media File Format 4.3.2, from an
/// `OpusHead`, whose values are little endian.
///
/// Data that is too short gives no box: the C reads past it.
fn opus_configuration(w: &mut Writer, head: &[u8]) {
    let Some((fixed, mapping)) = head.split_at_checked(19) else {
        return;
    };
    let channels = fixed[9];
    let family = fixed[18];
    let mapping = if family == 0 {
        &[]
    } else {
        let Some(mapping) = mapping.get(..2 + usize::from(channels)) else {
            return;
        };
        mapping
    };
    w.boxed(b"dOps", |w| {
        w.u8(0); // version
        w.u8(channels);
        w.put(&[fixed[11], fixed[10]]); // pre-skip
        w.put(&[fixed[15], fixed[14], fixed[13], fixed[12]]); // sample rate
        w.put(&[fixed[17], fixed[16]]); // gain
        w.u8(family);
        w.put(mapping);
    });
}

/// 12.2.4
fn channel_layout(w: &mut Writer, layout: i32) {
    // ISO/IEC 23001-8 speaker positions: 0 front left, 1 front right, 2 front
    // center, 3 LFE, 8 and 9 rear, 10 rear center, 13 and 14 side
    let (positions, defined): (&[u8], u8) = match layout {
        speakers::MONO => (&[2], 1),
        speakers::UNKNOWN | speakers::STEREO => (&[0, 1], 2),
        speakers::LAYOUT_2_1 => (&[0, 1, 3], 0),
        speakers::LAYOUT_4_0 => (&[0, 1, 2, 10], 4),
        speakers::LAYOUT_4_1 => (&[0, 1, 2, 3, 10], 0),
        speakers::LAYOUT_5_1 => (&[0, 1, 2, 3, 8, 9], 0),
        speakers::LAYOUT_7_1 => (&[0, 1, 2, 3, 8, 9, 13, 14], 12),
        _ => (&[], 0),
    };
    w.full_box(b"chnl", 0, 0, |w| {
        w.u8(1); // the stream has channels
        w.u8(defined);
        if defined == 0 {
            w.warnings.push(Warning::NoIsoLayout(layout));
            w.put(positions);
        } else {
            w.u64(0); // no channel left out
        }
    });
}

/// QTFF: audio channel layout atom, with the values of `CoreAudioTypes.h`
fn mov_channel_layout(w: &mut Writer, track: &Track) {
    const USE_BITMAP: u32 = 1 << 16;
    const MONO: u32 = 100 << 16 | 1;
    const STEREO: u32 = 101 << 16 | 2;
    const DVD_4: u32 = 133 << 16 | 3; // 2.1, for AAC only

    const FRONT: u32 = 0b11;
    const CENTER: u32 = 1 << 2;
    const LFE: u32 = 1 << 3;
    const REAR: u32 = 0b11 << 4;
    const REAR_CENTER: u32 = 1 << 8;
    const SIDE: u32 = 0b11 << 9;

    let (layout, bitmap) = match track.sound.speakers {
        speakers::MONO => (MONO, 0),
        speakers::STEREO => (STEREO, 0),
        speakers::LAYOUT_2_1 if track.codec == Codec::Aac => (DVD_4, 0),
        speakers::LAYOUT_2_1 => (USE_BITMAP, FRONT | LFE),
        speakers::LAYOUT_4_0 => (USE_BITMAP, FRONT | CENTER | REAR_CENTER),
        speakers::LAYOUT_4_1 => (USE_BITMAP, FRONT | CENTER | LFE | REAR_CENTER),
        speakers::LAYOUT_5_1 => (USE_BITMAP, FRONT | CENTER | LFE | REAR),
        speakers::LAYOUT_7_1 => (USE_BITMAP, FRONT | CENTER | LFE | REAR | SIDE),
        _ => {
            w.warnings.push(Warning::NoMovLayout);
            return;
        }
    };
    w.full_box(b"chan", 0, 0, |w| w.u32s(&[layout, bitmap, 0]));
}
