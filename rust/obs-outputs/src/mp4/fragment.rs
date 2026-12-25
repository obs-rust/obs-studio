//! The header of a fragment, `moof`.

use super::{Kind, Movie, Track, Writer};
use core::mem::MaybeUninit;

const BASE_DATA_OFFSET_PRESENT: u32 = 0x1;
const DEFAULT_SAMPLE_DURATION_PRESENT: u32 = 0x8;
const DEFAULT_SAMPLE_SIZE_PRESENT: u32 = 0x10;
const DEFAULT_SAMPLE_FLAGS_PRESENT: u32 = 0x20;

const DATA_OFFSET_PRESENT: u32 = 0x1;
const FIRST_SAMPLE_FLAGS_PRESENT: u32 = 0x4;
const SAMPLE_DURATION_PRESENT: u32 = 0x100;
const SAMPLE_SIZE_PRESENT: u32 = 0x200;
const SAMPLE_COMPOSITION_TIME_OFFSETS_PRESENT: u32 = 0x800;

const SAMPLE_IS_NON_SYNC: u32 = 0x0001_0000;
const SAMPLE_DEPENDS_ON_OTHERS: u32 = 0x0100_0000;
const SAMPLE_IS_INDEPENDENT: u32 = 0x0200_0000;

/// The header of the `moof` box, which the caller writes, and of the `mdat`
/// behind it.
const BOX_HEADER: usize = 8;

/// 8.8.4: writes the contents of a `moof` that starts at `moof_start` in the
/// file, and returns their size. The samples follow in one `mdat`, in the order
/// of the tracks.
pub fn fragment_contents(movie: &Movie, moof_start: u64, out: &mut [MaybeUninit<u8>]) -> usize {
    let mut w = Writer::new(out);

    // 8.8.5
    w.full_box(b"mfhd", 0, 0, |w| w.u32(movie.fragments_written));

    // Where each data_offset is, and where the track's samples are in the mdat.
    let mut data_offsets = Vec::with_capacity(movie.tracks.len());
    let mut mdat_offset = 0u64;
    for track in movie.tracks {
        let samples = track.fragment_samples;
        if samples.is_empty() {
            continue;
        }
        w.boxed(b"traf", |w| {
            track_header(w, track, moof_start);
            decode_time(w, track);
            let position = run(w, movie, track);
            data_offsets.push((position, mdat_offset));
        });
        mdat_offset += samples.iter().map(|s| u64::from(s.size)).sum::<u64>();
    }

    let samples_start = BOX_HEADER + w.len() + BOX_HEADER;
    for (position, mdat_offset) in data_offsets {
        w.patch(position, (samples_start as u64 + mdat_offset) as u32);
    }
    w.len()
}

/// Whether `tfhd` can give the duration of every sample. If not, `trun` does.
fn durations_match(track: &Track) -> bool {
    // samples of a fixed size (PCM) all have a duration of 1
    let samples = track.fragment_samples;
    track.sample_size != 0 || samples.iter().all(|s| s.duration == samples[0].duration)
}

/// 8.8.7
fn track_header(w: &mut Writer, track: &Track, moof_start: u64) {
    let samples = track.fragment_samples;
    let durations_match = durations_match(track);
    let (duration, size, sizes_match) = if track.sample_size != 0 {
        (1, track.sample_size, true)
    } else {
        // As in the C, the last sample decides. `trun` has every size.
        let last = samples[samples.len() - 1];
        let first = samples[0];
        (first.duration, first.size, last.size == first.size)
    };

    let mut flags = BASE_DATA_OFFSET_PRESENT | DEFAULT_SAMPLE_FLAGS_PRESENT;
    if durations_match {
        flags |= DEFAULT_SAMPLE_DURATION_PRESENT;
    }
    if sizes_match {
        flags |= DEFAULT_SAMPLE_SIZE_PRESENT;
    }
    w.full_box(b"tfhd", 0, flags, |w| {
        w.u32(track.id);
        w.u64(moof_start);
        if durations_match {
            w.u32(track.scaled(duration.into()) as u32);
        }
        if sizes_match {
            w.u32(size);
        }
        w.u32(match track.kind {
            Kind::Video => SAMPLE_DEPENDS_ON_OTHERS | SAMPLE_IS_NON_SYNC,
            Kind::Audio | Kind::Chapters => SAMPLE_IS_INDEPENDENT,
        });
    });
}

/// 8.8.12
fn decode_time(w: &mut Writer, track: &Track) {
    // the track's duration has the samples of this fragment already
    let written = track
        .fragment_samples
        .iter()
        .fold(track.duration, |rest, s| {
            rest.wrapping_sub(s.duration.into())
        });
    w.full_box(b"tfdt", 1, 0, |w| w.u64(track.scaled(written)));
}

/// 8.8.8. Returns the position of the `data_offset`.
fn run(w: &mut Writer, movie: &Movie, track: &Track) -> usize {
    let samples = track.fragment_samples;
    let is_video = track.kind == Kind::Video;
    let write_durations = !durations_match(track);

    let mut flags = DATA_OFFSET_PRESENT;
    if track.sample_size == 0 {
        flags |= SAMPLE_SIZE_PRESENT;
    }
    if write_durations {
        flags |= SAMPLE_DURATION_PRESENT;
    }
    if is_video {
        flags |= FIRST_SAMPLE_FLAGS_PRESENT | SAMPLE_COMPOSITION_TIME_OFFSETS_PRESENT;
    }

    let mut data_offset = 0;
    w.full_box(b"trun", movie.negative_cts.into(), flags, |w| {
        let count = if track.sample_size == 0 {
            samples.len()
        } else {
            let size: usize = samples.iter().map(|s| s.size as usize).sum();
            size / track.sample_size as usize
        };
        w.u32(count as u32);
        data_offset = w.len();
        w.u32(0);
        if track.sample_size != 0 {
            return;
        }

        if is_video {
            w.u32(SAMPLE_IS_INDEPENDENT); // the first sample
        }
        for sample in samples {
            if write_durations {
                w.u32(track.scaled(sample.duration.into()) as u32);
            }
            w.u32(sample.size);
            if is_video {
                w.u32(track.scaled_offset(sample.offset));
            }
        }
    });
    data_offset
}
