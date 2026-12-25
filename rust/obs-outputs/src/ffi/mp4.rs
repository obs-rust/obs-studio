//! The C ABI of `plugins/obs-outputs/outputs-mux.h`, which `mp4-mux.c.h` calls
//! in the hybrid build.

use super::{buffer, input};
use crate::mp4::{
    self, Chunk, Codec, Config, Flavor, FragmentSample, Kind, Movie, Picture, SampleDelta,
    SampleOffset, Sound, Track, Warning,
};
use core::ffi::{CStr, c_char, c_void};
use core::ptr;

/// `struct obs_outputs_mp4_table`
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Mp4Table {
    pub array: *const c_void,
    pub num: usize,
}

/// `struct obs_outputs_mp4_track`
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Mp4Track {
    pub kind: i32,
    pub codec: i32,
    pub id: u32,
    pub timebase_den: u32,
    pub timescale: u32,
    pub sample_size: u32,
    pub samples: u64,
    pub duration: u64,
    pub first_pts: i64,
    pub first_offset: i64,
    pub needs_ctts: bool,

    pub sample_sizes: Mp4Table,
    pub chunks: Mp4Table,
    pub deltas: Mp4Table,
    pub offsets: Mp4Table,
    pub sync_samples: Mp4Table,
    pub fragment_samples: Mp4Table,

    pub width: u32,
    pub height: u32,
    pub primaries: u16,
    pub transfer: u16,
    pub matrix: u16,
    pub full_range: bool,
    pub hdr: bool,
    pub hdr_peak: f32,
    pub prores_tag: u32,

    pub channels: u32,
    pub speakers: i32,
    pub sample_rate: u32,
    pub frame_size: u32,
    pub bitrate: u32,

    pub has_config: bool,
    pub config: *const u8,
    pub config_size: usize,

    pub name: *const c_char,
    pub encoder_id: *const c_char,
    pub settings: *const c_char,
}

/// `obs_outputs_mp4_warn_t`
pub type Mp4Warn = Option<unsafe extern "C" fn(param: *mut c_void, warning: i32, value: u32)>;

/// `struct obs_outputs_mp4_movie`
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Mp4Movie {
    pub mov: bool,
    pub use_mdta: bool,
    pub write_encoder_info: bool,
    pub negative_cts: bool,
    pub creation_time: u64,
    pub next_track_id: u32,
    pub fragments_written: u32,
    pub tool: *const c_char,
    pub tracks: *const Mp4Track,
    pub num_tracks: usize,
    pub chapters: *const Mp4Track,
    pub warn: Mp4Warn,
    pub warn_param: *mut c_void,
}

/// # Safety
///
/// `table.array` is NULL or points to `table.num` values of type `T` that stay
/// readable and unchanged during `'a`.
unsafe fn slice<'a, T>(table: Mp4Table) -> &'a [T] {
    if table.array.is_null() {
        return &[];
    }
    // SAFETY: the caller's contract.
    unsafe { core::slice::from_raw_parts(table.array.cast(), table.num) }
}

/// # Safety
///
/// `text` is NULL or a NUL-terminated string that stays readable and unchanged
/// during `'a`.
unsafe fn string<'a>(text: *const c_char) -> Option<&'a [u8]> {
    // SAFETY: the caller's contract.
    (!text.is_null()).then(|| unsafe { CStr::from_ptr(text) }.to_bytes())
}

/// `enum mp4_track_type`
pub(super) fn kind(kind: i32) -> Kind {
    match kind {
        1 => Kind::Video,
        3 => Kind::Chapters,
        _ => Kind::Audio,
    }
}

/// `enum mp4_codec`
pub(super) fn codec(codec: i32) -> Codec {
    match codec {
        1 => Codec::H264,
        2 => Codec::Hevc,
        3 => Codec::Av1,
        4 => Codec::ProRes,
        5 => Codec::Aac,
        6 => Codec::Opus,
        7 => Codec::Flac,
        8 => Codec::Alac,
        9 => Codec::PcmI16,
        10 => Codec::PcmI24,
        11 => Codec::PcmF32,
        12 => Codec::Text,
        _ => Codec::Unknown,
    }
}

/// # Safety
///
/// Every pointer in `raw` is as `outputs-mux.h` says, during `'a`.
unsafe fn track<'a>(raw: &Mp4Track) -> Track<'a> {
    Track {
        kind: kind(raw.kind),
        codec: codec(raw.codec),
        id: raw.id,
        samples: raw.samples,
        duration: raw.duration,
        timebase_den: raw.timebase_den,
        timescale: raw.timescale,
        first_pts: raw.first_pts,
        first_offset: raw.first_offset,
        sample_size: raw.sample_size,
        needs_ctts: raw.needs_ctts,
        // SAFETY: the caller's contract; the header names the element types.
        sample_sizes: unsafe { slice::<u32>(raw.sample_sizes) },
        // SAFETY: as above.
        chunks: unsafe { slice::<Chunk>(raw.chunks) },
        // SAFETY: as above.
        deltas: unsafe { slice::<SampleDelta>(raw.deltas) },
        // SAFETY: as above.
        offsets: unsafe { slice::<SampleOffset>(raw.offsets) },
        // SAFETY: as above.
        sync_samples: unsafe { slice::<u32>(raw.sync_samples) },
        // SAFETY: as above.
        fragment_samples: unsafe { slice::<FragmentSample>(raw.fragment_samples) },
        picture: Picture {
            width: raw.width,
            height: raw.height,
            primaries: raw.primaries,
            transfer: raw.transfer,
            matrix: raw.matrix,
            full_range: raw.full_range,
            hdr_peak: raw.hdr.then_some(raw.hdr_peak),
            prores_tag: raw.prores_tag.to_be_bytes(),
        },
        sound: Sound {
            channels: raw.channels,
            speakers: raw.speakers,
            sample_rate: raw.sample_rate,
            frame_size: raw.frame_size,
            bitrate: raw.bitrate,
        },
        config: raw.has_config.then(|| Config {
            // SAFETY: the caller's contract.
            data: unsafe { input(raw.config, raw.config_size) },
            size: raw.config_size,
        }),
        // SAFETY: the caller's contract.
        name: unsafe { string(raw.name) },
        // SAFETY: the caller's contract.
        encoder_id: unsafe { string(raw.encoder_id) },
        // SAFETY: the caller's contract.
        settings: unsafe { string(raw.settings) },
    }
}

/// Calls `write` with the movie that `raw` describes.
///
/// # Safety
///
/// `raw` and every pointer in it are as `outputs-mux.h` says.
unsafe fn with_movie<R>(raw: *const Mp4Movie, write: impl FnOnce(&Movie) -> R) -> R {
    // SAFETY: the caller's contract.
    let raw = unsafe { &*raw };
    let tracks = Mp4Table {
        array: raw.tracks.cast(),
        num: raw.num_tracks,
    };
    // SAFETY: the caller's contract.
    let tracks: Vec<Track> = unsafe { slice::<Mp4Track>(tracks) }
        .iter()
        // SAFETY: the caller's contract.
        .map(|raw| unsafe { track(raw) })
        .collect();
    // SAFETY: the caller's contract.
    let chapters = unsafe { raw.chapters.as_ref().map(|raw| track(raw)) };
    write(&Movie {
        flavor: if raw.mov { Flavor::Mov } else { Flavor::Mp4 },
        use_mdta: raw.use_mdta,
        write_encoder_info: raw.write_encoder_info,
        negative_cts: raw.negative_cts,
        creation_time: raw.creation_time,
        next_track_id: raw.next_track_id,
        fragments_written: raw.fragments_written,
        // SAFETY: the caller's contract.
        tool: unsafe { string(raw.tool) }.unwrap_or_default(),
        tracks: &tracks,
        chapters: chapters.as_ref(),
    })
}

/// `size_t obs_outputs_mp4_ftyp(...)`.
///
/// # Safety
///
/// `movie` and every pointer in it are as `outputs-mux.h` says, and `out` is
/// NULL or points to `capacity` writable bytes that nothing in `movie` points
/// to.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_ftyp(
    movie: *const Mp4Movie,
    fragmented: bool,
    out: *mut u8,
    capacity: usize,
) -> usize {
    // SAFETY: the caller's contract.
    unsafe {
        let out = buffer(out, capacity);
        with_movie(movie, |movie| mp4::file_type(movie, fragmented, out))
    }
}

/// `size_t obs_outputs_mp4_moov(...)`.
///
/// # Safety
///
/// As [`obs_outputs_mp4_ftyp`]. `movie.warn` is NULL or can be called with
/// `movie.warn_param`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_moov(
    movie: *const Mp4Movie,
    fragmented: bool,
    out: *mut u8,
    capacity: usize,
) -> usize {
    // SAFETY: the caller's contract.
    let (size, warnings) = unsafe {
        let out = buffer(out, capacity);
        with_movie(movie, |movie| mp4::movie_contents(movie, fragmented, out))
    };
    // SAFETY: the caller's contract.
    let raw = unsafe { &*movie };
    // The caller tries again if the buffer was too small.
    if let Some(warn) = raw.warn
        && size <= capacity
    {
        for warning in warnings {
            let (warning, value) = match warning {
                Warning::DurationTooLarge => (0, 0),
                Warning::SampleRateTooHigh => (1, 0),
                Warning::NoIsoLayout(speakers) => (2, speakers as u32),
                Warning::NoMovLayout => (3, 0),
                Warning::TooManySamples(track) => (4, track),
            };
            // SAFETY: the caller's contract.
            unsafe { warn(raw.warn_param, warning, value) };
        }
    }
    size
}

/// `size_t obs_outputs_mp4_moof(...)`.
///
/// # Safety
///
/// As [`obs_outputs_mp4_ftyp`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_moof(
    movie: *const Mp4Movie,
    moof_start: u64,
    out: *mut u8,
    capacity: usize,
) -> usize {
    // SAFETY: the caller's contract.
    unsafe {
        let out = buffer(out, capacity);
        with_movie(movie, |movie| {
            mp4::fragment_contents(movie, moof_start, out)
        })
    }
}

impl Default for Mp4Table {
    fn default() -> Self {
        Self {
            array: ptr::null(),
            num: 0,
        }
    }
}
