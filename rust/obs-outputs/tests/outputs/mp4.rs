//! Tier 1 for the MP4 and MOV boxes, through the C ABI, and the ABI's own
//! rules. The existing cmocka tests `test_mp4_mux_buffers.c` and
//! `test_mp4_mux_multichannel.c` check whole files.

use core::ffi::{c_char, c_void};
use core::ptr;
use obs_outputs::ffi::mp4::{
    Mp4Movie, Mp4Table, Mp4Track, obs_outputs_mp4_ftyp, obs_outputs_mp4_moof, obs_outputs_mp4_moov,
};
use obs_outputs::mp4::{Chunk, FragmentSample, SampleDelta, SampleOffset};
use std::ffi::CString;

/// `enum mp4_codec`
const H264: i32 = 1;
const HEVC: i32 = 2;
const PRORES: i32 = 4;
const AAC: i32 = 5;
const OPUS: i32 = 6;
const PCM_I16: i32 = 9;
const PCM_I24: i32 = 10;
const PCM_F32: i32 = 11;
const TEXT: i32 = 12;

/// A track that owns what `struct obs_outputs_mp4_track` points to.
#[derive(Clone, Debug)]
pub struct Item {
    pub kind: i32,
    pub codec: i32,
    pub timebase_den: u32,
    pub timescale: u32,
    pub sample_size: u32,
    pub samples: u64,
    pub duration: u64,
    pub first_pts: i64,
    pub first_offset: i64,
    pub needs_ctts: bool,
    pub sample_sizes: Vec<u32>,
    pub chunks: Vec<Chunk>,
    pub deltas: Vec<SampleDelta>,
    pub offsets: Vec<SampleOffset>,
    pub sync_samples: Vec<u32>,
    pub fragment_samples: Vec<FragmentSample>,
    pub width: u32,
    pub height: u32,
    pub color: (u16, u16, u16),
    pub full_range: bool,
    pub hdr_peak: f32,
    pub prores_tag: u32,
    pub channels: u32,
    pub speakers: i32,
    pub config: Option<Vec<u8>>,
    name: Option<CString>,
    encoder_id: Option<CString>,
    settings: Option<CString>,
}

/// Three frames with a B-frame, one second each in two chunks.
fn item(kind: i32, codec: i32) -> Item {
    Item {
        kind,
        codec,
        timebase_den: 1000,
        timescale: 1000,
        sample_size: 0,
        samples: 3,
        duration: 3000,
        first_pts: 0,
        first_offset: 0,
        needs_ctts: false,
        sample_sizes: vec![10, 20, 30],
        chunks: vec![
            Chunk {
                offset: 100,
                size: 30,
                samples: 2,
            },
            Chunk {
                offset: 200,
                size: 30,
                samples: 1,
            },
        ],
        deltas: vec![SampleDelta {
            count: 3,
            delta: 1000,
        }],
        offsets: vec![],
        sync_samples: vec![],
        fragment_samples: vec![
            FragmentSample {
                size: 10,
                offset: 1000,
                duration: 1000,
            },
            FragmentSample {
                size: 20,
                offset: 2000,
                duration: 1000,
            },
        ],
        width: 0,
        height: 0,
        color: (1, 1, 1),
        full_range: false,
        hdr_peak: 1000.0,
        prores_tag: u32::from_be_bytes(*b"apch"),
        channels: 0,
        speakers: 0,
        // as an Opus header: 10 channels with a mapping
        config: Some((1..=31).collect()),
        name: Some(c"track name".into()),
        encoder_id: Some(c"an_encoder".into()),
        settings: Some(c"{\"bitrate\":160}".into()),
    }
}

pub fn video(codec: i32) -> Item {
    Item {
        first_offset: 1000,
        needs_ctts: true,
        offsets: vec![
            SampleOffset {
                count: 1,
                offset: 1000,
            },
            SampleOffset {
                count: 2,
                offset: 2000,
            },
        ],
        sync_samples: vec![1],
        width: 1920,
        height: 1080,
        ..item(1, codec)
    }
}

pub fn audio(codec: i32, speakers: i32) -> Item {
    let channels = [2, 1, 2, 3, 4, 5, 6, 7, 8, 1][speakers as usize];
    let bytes = match codec {
        PCM_I16 => 2,
        PCM_I24 => 3,
        PCM_F32 => 4,
        _ => 0,
    };
    Item {
        timebase_den: 48_000,
        timescale: 48_000,
        sample_size: bytes * channels,
        channels,
        speakers,
        first_pts: -1024,
        ..item(2, codec)
    }
}

pub fn chapters() -> Item {
    Item {
        config: None,
        name: None,
        encoder_id: None,
        settings: None,
        ..item(3, TEXT)
    }
}

impl Item {
    pub fn set_name(&mut self, name: &str) {
        let name = CString::new(name).unwrap();
        self.name = Some(name.clone());
        self.encoder_id = Some(name);
    }

    fn raw(&self, id: u32) -> Mp4Track {
        fn table<T>(values: &[T]) -> Mp4Table {
            Mp4Table {
                array: values.as_ptr().cast(),
                num: values.len(),
            }
        }
        fn text(text: &Option<CString>) -> *const c_char {
            text.as_ref().map_or(ptr::null(), |text| text.as_ptr())
        }
        let is_video = self.kind == 1;
        Mp4Track {
            kind: self.kind,
            codec: self.codec,
            id,
            timebase_den: self.timebase_den,
            timescale: self.timescale,
            sample_size: self.sample_size,
            samples: self.samples,
            duration: self.duration,
            first_pts: self.first_pts,
            first_offset: self.first_offset,
            needs_ctts: self.needs_ctts,
            sample_sizes: table(&self.sample_sizes),
            chunks: table(&self.chunks),
            deltas: table(&self.deltas),
            offsets: table(&self.offsets),
            sync_samples: table(&self.sync_samples),
            fragment_samples: table(&self.fragment_samples),
            width: self.width,
            height: self.height,
            primaries: self.color.0,
            transfer: self.color.1,
            matrix: self.color.2,
            full_range: self.full_range,
            hdr: is_video && matches!(self.color.1, 16 | 18),
            hdr_peak: self.hdr_peak,
            prores_tag: self.prores_tag,
            channels: self.channels,
            speakers: self.speakers,
            sample_rate: 48_000,
            frame_size: 1024,
            bitrate: if self.settings.is_some() { 160_000 } else { 0 },
            has_config: self.config.is_some(),
            config: self.config.as_ref().map_or(ptr::null(), |c| c.as_ptr()),
            config_size: self.config.as_ref().map_or(0, Vec::len),
            name: text(&self.name),
            encoder_id: text(&self.encoder_id),
            settings: text(&self.settings),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Description {
    pub mov: bool,
    pub use_mdta: bool,
    pub write_encoder_info: bool,
    pub negative_cts: bool,
    pub creation_time: u64,
    pub fragments_written: u32,
    pub tracks: Vec<Item>,
    pub chapters: Option<Item>,
}

unsafe extern "C" fn record_warning(param: *mut c_void, warning: i32, value: u32) {
    // SAFETY: `param` is the vector of `Description::write`.
    unsafe { &mut *param.cast::<Vec<(i32, u32)>>() }.push((warning, value));
}

impl Description {
    pub fn new(tracks: impl IntoIterator<Item = Item>) -> Self {
        Self {
            mov: false,
            use_mdta: false,
            write_encoder_info: false,
            negative_cts: false,
            creation_time: 0x1234_5678,
            fragments_written: 7,
            tracks: tracks.into_iter().collect(),
            chapters: None,
        }
    }

    /// The bytes and warnings of `write`, after checking that it returns the
    /// same size without a buffer, and writes no more than that.
    pub fn write(
        &self,
        write: impl Fn(*const Mp4Movie, *mut u8, usize) -> usize,
    ) -> (Vec<u8>, Vec<(i32, u32)>) {
        let mut warnings: Vec<(i32, u32)> = Vec::new();
        let tracks: Vec<_> = (1..)
            .zip(&self.tracks)
            .map(|(id, track)| track.raw(id))
            .collect();
        let chapters = self
            .chapters
            .as_ref()
            .map(|track| track.raw(tracks.len() as u32 + 1));
        let mut movie = Mp4Movie {
            mov: self.mov,
            use_mdta: self.use_mdta,
            write_encoder_info: self.write_encoder_info,
            negative_cts: self.negative_cts,
            creation_time: self.creation_time,
            next_track_id: (tracks.len() + 1 + usize::from(chapters.is_some())) as u32,
            fragments_written: self.fragments_written,
            tool: c"OBS Studio (1.2.3)".as_ptr(),
            tracks: tracks.as_ptr(),
            num_tracks: tracks.len(),
            chapters: chapters.as_ref().map_or(ptr::null(), ptr::from_ref),
            warn: None,
            warn_param: (&raw mut warnings).cast(),
        };
        let size = write(&raw const movie, ptr::null_mut(), 0);
        movie.warn = Some(record_warning);
        let mut out = vec![0xee; size + 1];
        assert_eq!(write(&raw const movie, out.as_mut_ptr(), size), size);
        assert_eq!(out.pop(), Some(0xee), "wrote past the buffer");
        (out, warnings)
    }

    fn moov(&self, fragmented: bool) -> Vec<u8> {
        // SAFETY: `write` passes a valid movie and buffer.
        self.write(|movie, out, capacity| unsafe {
            obs_outputs_mp4_moov(movie, fragmented, out, capacity)
        })
        .0
    }

    fn moof(&self, start: u64) -> Vec<u8> {
        // SAFETY: as above.
        self.write(|movie, out, capacity| unsafe {
            obs_outputs_mp4_moof(movie, start, out, capacity)
        })
        .0
    }

    fn ftyp(&self, fragmented: bool) -> Vec<u8> {
        // SAFETY: as above.
        self.write(|movie, out, capacity| unsafe {
            obs_outputs_mp4_ftyp(movie, fragmented, out, capacity)
        })
        .0
    }
}

/// The contents of the box at `path`, whose steps are a box type and how many
/// bytes precede its first inner box.
fn find<'a>(mut data: &'a [u8], path: &[(&[u8; 4], usize)]) -> &'a [u8] {
    for (i, (name, skip)) in path.iter().enumerate() {
        data = boxes(data)
            .into_iter()
            .find(|(found, _)| found == *name)
            .unwrap_or_else(|| panic!("no box {i} of the path"))
            .1;
        data = &data[*skip..];
    }
    data
}

/// The boxes in `data`, which must fill it.
fn boxes(mut data: &[u8]) -> Vec<(&[u8], &[u8])> {
    let mut out = Vec::new();
    while !data.is_empty() {
        let size = u32::from_be_bytes(data[..4].try_into().unwrap()) as usize;
        let (first, rest) = data.split_at(size);
        out.push((&first[4..8], &first[8..]));
        data = rest;
    }
    out
}

const STSD: &[(&[u8; 4], usize)] = &[
    (b"trak", 0),
    (b"mdia", 0),
    (b"minf", 0),
    (b"stbl", 0),
    (b"stsd", 8),
];

#[test]
fn file_types() {
    let brands = |codec, mov, negative_cts, fragmented| {
        let mut description = Description::new([video(codec)]);
        description.mov = mov;
        description.negative_cts = negative_cts;
        let ftyp = description.ftyp(fragmented);
        assert_eq!(boxes(&ftyp).len(), 1);
        String::from_utf8_lossy(&ftyp[8..]).into_owned()
    };
    let version = "\0\0\0\0";
    assert_eq!(
        brands(H264, false, false, true),
        format!("isom{version}isomiso6iso2avc1mp41")
    );
    assert_eq!(
        brands(H264, false, false, false),
        format!("isom{version}isomobs1iso2avc1mp41")
    );
    assert_eq!(
        brands(HEVC, false, true, true),
        format!("iso6{version}iso6isomobs1iso2mp41")
    );
    assert_eq!(
        brands(HEVC, false, true, false),
        format!("iso4{version}iso4isomobs1iso2mp41")
    );
    assert_eq!(brands(PRORES, true, false, true), "qt  \x20\x14\x02\0qt  ");
}

/// Every box but the sample description's entries, which `sample_entries`
/// checks, in its place.
#[test]
fn movie_structure() {
    let names = |data| -> Vec<String> {
        boxes(data)
            .into_iter()
            .map(|(name, _)| String::from_utf8_lossy(name).into_owned())
            .collect()
    };
    let mut description = Description::new([video(H264), audio(AAC, 2)]);
    description.chapters = Some(chapters());

    let moov = description.moov(false);
    assert_eq!(names(&moov), ["mvhd", "trak", "trak", "trak", "udta"]);
    let trak = find(&moov, &[(b"trak", 0)]);
    assert_eq!(names(trak), ["tkhd", "edts", "tref", "mdia", "udta"]);
    let stbl = find(trak, &[(b"mdia", 0), (b"minf", 0), (b"stbl", 0)]);
    assert_eq!(
        names(stbl),
        ["stsd", "stts", "stss", "ctts", "stsc", "stsz", "stco"]
    );

    let fragmented = description.moov(true);
    assert_eq!(names(&fragmented), ["mvhd", "trak", "trak", "mvex", "udta"]);
    // empty tables
    let stbl = &STSD[..4];
    for name in [b"stts", b"stsc", b"stco"] {
        let path = [stbl, &[(name, 0)]].concat();
        assert_eq!(find(&fragmented, &path), [0; 8]);
    }
}

/// The version 1 `mdhd` box keeps all 64 duration bits (#7875).
#[test]
fn mdhd_duration_is_not_truncated() {
    fn mdhd(moov: &[u8]) -> (u8, &[u8]) {
        let contents = find(moov, &[(b"trak", 0), (b"mdia", 0), (b"mdhd", 0)]);
        (contents[0], &contents[4..])
    }

    let moov = Description::new([audio(AAC, 2)]).moov(false);
    let (version, body) = mdhd(&moov);
    assert_eq!(version, 0);
    assert_eq!(u32::from_be_bytes(body[12..16].try_into().unwrap()), 3000);

    let long = (1_u64 << 32) + 5;
    let moov = Description::new([Item {
        duration: long,
        ..audio(AAC, 2)
    }])
    .moov(false);
    let (version, body) = mdhd(&moov);
    assert_eq!(version, 1);
    assert_eq!(
        u64::from_be_bytes(body[20..28].try_into().unwrap()),
        4_294_967_301
    );

    let mut by_creation = Description::new([audio(AAC, 2)]);
    by_creation.creation_time = 1 << 32;
    let moov = by_creation.moov(false);
    let (version, body) = mdhd(&moov);
    assert_eq!(version, 1);
    assert_eq!(u64::from_be_bytes(body[20..28].try_into().unwrap()), 3000);
}

/// The tables of `item()`: three frames of a second, two of them in the first
/// chunk.
#[test]
fn sample_tables() {
    let moov = Description::new([video(H264)]).moov(false);
    let table = |name| {
        let path = [&STSD[..4], &[(name, 4)]].concat();
        find(&moov, &path)
            .chunks(4)
            .map(|word| u32::from_be_bytes(word.try_into().unwrap()))
            .collect::<Vec<_>>()
    };
    assert_eq!(table(b"stts"), [1, 3, 1000]);
    assert_eq!(table(b"stss"), [1, 1]);
    assert_eq!(table(b"ctts"), [2, 1, 1000, 2, 2000]);
    assert_eq!(table(b"stsc"), [2, 1, 2, 1, 2, 1, 1]);
    assert_eq!(table(b"stsz"), [0, 3, 10, 20, 30]);
    assert_eq!(table(b"stco"), [2, 100, 200]);
}

/// The `data_offset` of each `trun` leads to the track's samples in the `mdat`.
#[test]
fn fragment_offsets() {
    let description = Description::new([video(H264), audio(AAC, 2)]);
    let moof = description.moof(5000);
    let trafs: Vec<_> = boxes(&moof)
        .into_iter()
        .filter(|(name, _)| name == b"traf")
        .collect();
    assert_eq!(trafs.len(), 2);
    // both have samples of 10 and 20 bytes
    for (i, (_, traf)) in trafs.iter().enumerate() {
        let tfhd = find(traf, &[(b"tfhd", 4)]);
        assert_eq!(tfhd[..4], (i as u32 + 1).to_be_bytes());
        assert_eq!(tfhd[4..12], 5000u64.to_be_bytes());
        let trun = find(traf, &[(b"trun", 4)]);
        let samples = 8 + moof.len() + 8 + i * 30;
        assert_eq!(trun[..4], 2u32.to_be_bytes());
        assert_eq!(trun[4..8], (samples as u32).to_be_bytes());
    }
}

/// A track without samples is not in the fragment.
#[test]
fn empty_track_has_no_fragment() {
    let mut silent = audio(AAC, 2);
    silent.fragment_samples.clear();
    let moof = Description::new([silent]).moof(0);
    assert_eq!(boxes(&moof).len(), 1); // mfhd
}

#[test]
fn sample_entries() {
    let entry = |item: Item, mov| {
        let is_video = item.kind == 1;
        let mut description = Description::new([item]);
        description.mov = mov;
        let moov = description.moov(false);
        let (name, contents) = boxes(find(&moov, STSD))[0];
        // the fixed fields of a video or a version 0 or 1 sound entry
        let fixed = if is_video { 78 } else { 28 };
        let inner = if mov && !is_video {
            vec![]
        } else {
            boxes(&contents[fixed..])
                .into_iter()
                .map(|(name, _)| String::from_utf8_lossy(name).into_owned())
                .collect()
        };
        (String::from_utf8_lossy(name).into_owned(), inner)
    };
    let hdr = |codec| Item {
        color: (9, 16, 9),
        ..video(codec)
    };
    let expect = |name: &str, inner: &[&str]| {
        let inner: Vec<_> = inner.iter().map(|name| (*name).to_owned()).collect();
        (name.to_owned(), inner)
    };
    assert_eq!(
        entry(video(H264), false),
        expect("avc1", &["avcC", "colr", "pasp"])
    );
    assert_eq!(
        entry(hdr(H264), false), // odd: no HDR boxes for H.264
        expect("avc1", &["avcC", "colr", "pasp"])
    );
    assert_eq!(
        entry(hdr(HEVC), false),
        expect("hvc1", &["hvcC", "colr", "clli", "mdcv", "pasp"])
    );
    assert_eq!(
        entry(video(PRORES), true),
        expect("apch", &["colr", "pasp"])
    );
    assert_eq!(entry(audio(AAC, 2), false), expect("mp4a", &["esds"]));
    assert_eq!(
        entry(audio(AAC, 6), false),
        expect("mp4a", &["esds", "chnl"])
    );
    assert_eq!(
        entry(audio(PCM_I24, 2), false),
        expect("ipcm", &["chnl", "pcmC"])
    );
    assert_eq!(entry(audio(PCM_F32, 2), true), expect("lpcm", &[]));
}

/// The setting of the encoder is a number with the first character in its high
/// byte, whatever the byte order of the host.
#[test]
fn prores_tags() {
    for (tag, name) in [
        (0x6170_636f, b"apco"),
        (0x6170_6373, b"apcs"),
        (0x6170_636e, b"apcn"),
        (0x6170_6368, b"apch"),
        (0x6170_3468, b"ap4h"),
        (0x6170_3478, b"ap4x"),
    ] {
        let mut description = Description::new([Item {
            prores_tag: tag,
            ..video(PRORES)
        }]);
        description.mov = true;
        assert_eq!(boxes(find(&description.moov(false), STSD))[0].0, name);
    }
}

/// Opus data that ends early gets no box. The C reads past it.
#[test]
fn short_opus_header() {
    let has_box = |config: &[u8]| {
        let item = Item {
            config: Some(config.to_vec()),
            ..audio(OPUS, 2)
        };
        let moov = Description::new([item]).moov(false);
        let entry = boxes(find(&moov, STSD))[0].1;
        !boxes(&entry[28..]).is_empty()
    };
    let mut head = [0; 23];
    head[9] = 2;
    assert!(has_box(&head[..19]));
    assert!(!has_box(&head[..18]));
    // a channel mapping: 2 bytes and one for each channel
    head[18] = 1;
    assert!(has_box(&head));
    assert!(!has_box(&head[..22]));
}

/// A NULL config announces its size, but has no bytes (#7862).
#[test]
fn config_without_data() {
    let description = Description::new([video(HEVC)]);
    let track = Mp4Track {
        config: ptr::null(),
        config_size: 100,
        ..description.tracks[0].raw(1)
    };
    let write = |track: &Mp4Track| {
        description.write(|movie, out, capacity| {
            // SAFETY: `write` passes a valid movie.
            let movie = Mp4Movie {
                tracks: track,
                ..unsafe { *movie }
            };
            // SAFETY: as above.
            unsafe { obs_outputs_mp4_moov(&raw const movie, false, out, capacity) }
        })
    };
    let moov = write(&track).0;
    let at = moov.windows(4).position(|name| name == b"hvcC").unwrap();
    assert_eq!(moov[at - 4..at], 108u32.to_be_bytes());
    assert_eq!(moov[at + 8..at + 12], *b"colr");
}

/// Warnings come in the order of the boxes, and only once the buffer fits.
#[test]
fn warnings() {
    let mut description = Description::new([
        audio(AAC, 5), // 4.1 has no ISO layout
        Item {
            timescale: 96_000,
            samples: 1 << 32,
            ..audio(PCM_I16, 2)
        },
    ]);
    let warnings = |description: &Description| {
        description
            .write(|movie, out, capacity| unsafe {
                obs_outputs_mp4_moov(movie, false, out, capacity)
            })
            .1
    };
    assert_eq!(warnings(&description), [(2, 5), (1, 0), (4, 2)]);

    description.mov = true;
    description.creation_time = 1 << 32;
    description.tracks[0].speakers = 0;
    assert_eq!(warnings(&description), [(0, 0), (3, 0), (0, 0), (4, 2)]);
}

#[test]
fn metadata() {
    let mut description = Description::new([video(H264)]);
    description.write_encoder_info = true;
    let moov = description.moov(false);
    let user_data = find(&moov, &[(b"trak", 0), (b"udta", 0)]);
    let expected: [(&[u8], &[u8]); 3] = [
        (b"name", b"track name"),
        (b"\xa9enc", b"an_encoder"),
        (b"json", b"{\"bitrate\":160}"),
    ];
    assert_eq!(boxes(user_data), expected);

    let tool = c"OBS Studio (1.2.3)";
    let path = [
        (b"udta", 0),
        (b"meta", 4),
        (b"ilst", 0),
        (b"\xa9too", 0),
        (b"data", 8),
    ];
    assert_eq!(find(&moov, &path), tool.to_bytes());

    description.mov = true;
    let moov = description.moov(false);
    let text = find(&moov, &[(b"udta", 0), (b"\xa9swr", 4)]);
    assert_eq!(text, tool.to_bytes());
}
