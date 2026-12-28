//! `plugins/obs-outputs`, #7692: what the outputs do for every AV1 packet
//! (`rtmp-av1.c.h`), and the boxes of a Hybrid MP4 file (`mp4-mux.c.h`): the
//! `moof` of a fragment, and the `moov` at the end of an hour.

use std::cell::RefCell;

use criterion::Criterion;
use obs_outputs::ffi::mp4::{Mp4Movie, obs_outputs_mp4_moof, obs_outputs_mp4_moov};
use obs_outputs::ffi::obs_outputs_av1_packet;
use obs_outputs::mp4::{Chunk, FragmentSample, SampleDelta, SampleOffset};
use obs_util::ffi::bmem::{bfree, bmalloc};

#[expect(dead_code, reason = "the tests beside it use the rest")]
#[path = "../../../obs-outputs/tests/outputs/mp4.rs"]
mod mp4;

use mp4::{Description, audio, video};

unsafe extern "C" {
    fn oracle_outputs_av1_packet(
        data: *const u8,
        size: usize,
        keyframe: *mut bool,
        priority: *mut i32,
        out: *mut u8,
        capacity: usize,
    ) -> usize;
    fn oracle_outputs_mp4_moov(
        movie: *const Mp4Movie,
        fragmented: bool,
        out: *mut u8,
        capacity: usize,
    ) -> usize;
    fn oracle_outputs_mp4_moof(
        movie: *const Mp4Movie,
        moof_start: u64,
        out: *mut u8,
        capacity: usize,
    ) -> usize;
}

/// A temporal delimiter and a frame OBU of `size` bytes.
fn temporal_unit(size: usize) -> Vec<u8> {
    let mut data = vec![0x12, 0, 0x32];
    let mut rest = size;
    while rest > 0x7f {
        data.push(rest as u8 | 0x80);
        rest >>= 7;
    }
    data.push(rest as u8);
    data.push(0x30); // an inter frame that is shown
    data.resize(data.len() + size - 1, 0x5a);
    data
}

/// `obs_parse_av1_packet()` of the plugin: a reference count and the OBUs.
fn rust_packet(data: &[u8]) -> (usize, bool, i32) {
    let (mut keyframe, mut priority) = (false, 0);
    // SAFETY: the buffer holds the count and as many bytes as the packet has.
    let size = unsafe {
        let buffer = bmalloc(8 + data.len()).cast::<u8>();
        buffer.cast::<i64>().write_unaligned(1);
        let size = obs_outputs_av1_packet(
            data.as_ptr(),
            data.len(),
            &raw mut keyframe,
            &raw mut priority,
            buffer.add(8),
            data.len(),
        );
        bfree(buffer.cast());
        size
    };
    (size, keyframe, priority)
}

/// The original does the same itself. Without a buffer, the oracle's entry
/// point does not copy its result again.
fn original_packet(data: &[u8]) -> (usize, bool, i32) {
    let (mut keyframe, mut priority) = (false, 0);
    // SAFETY: `data` is live, and nothing is written without a buffer.
    let size = unsafe {
        oracle_outputs_av1_packet(
            data.as_ptr(),
            data.len(),
            &raw mut keyframe,
            &raw mut priority,
            std::ptr::null_mut(),
            0,
        )
    };
    (size, keyframe, priority)
}

/// `frames` of 60 fps H.264 with B-frames, and two AAC tracks as long.
fn movie(frames: u32) -> Description {
    let mut picture = video(1);
    picture.timebase_den = 60;
    picture.timescale = 60;
    picture.samples = frames.into();
    picture.duration = frames.into();
    picture.sample_sizes = (0..frames).map(|i| 20_000 + i * 37 % 9000).collect();
    picture.deltas = vec![SampleDelta {
        count: frames,
        delta: 1,
    }];
    picture.offsets = (0..frames)
        .map(|i| SampleOffset {
            count: 1,
            offset: [2, 4, 1, 0][i as usize % 4],
        })
        .collect();
    picture.sync_samples = (0..frames).step_by(120).map(|i| i + 1).collect();

    let packets = frames * 800 / 1024;
    let mut sound = audio(5, 2);
    sound.samples = packets.into();
    sound.duration = u64::from(packets) * 1024;
    sound.sample_sizes = (0..packets).map(|i| 400 + i * 13 % 90).collect();
    sound.deltas = vec![SampleDelta {
        count: packets,
        delta: 1024,
    }];

    let mut tracks = [picture, sound.clone(), sound];
    for track in &mut tracks {
        let per_chunk = track.sample_sizes.len() as u32 / frames.div_ceil(120);
        track.chunks = (0..u64::from(frames.div_ceil(120)))
            .map(|i| Chunk {
                offset: i * 3_000_000,
                size: 2_900_000,
                samples: per_chunk,
            })
            .collect();
        let duration = if track.kind == 1 { 1 } else { 1024 };
        track.fragment_samples = track
            .sample_sizes
            .iter()
            .take(120)
            .enumerate()
            .map(|(i, &size)| FragmentSample {
                size,
                offset: if track.kind == 1 {
                    [2, 4, 1, 0][i % 4]
                } else {
                    0
                },
                duration,
            })
            .collect();
    }
    Description::new(tracks)
}

type Write = unsafe fn(*const Mp4Movie, *mut u8, usize) -> usize;

/// Both sides write into a buffer that is large enough, as the plugin does.
fn boxes(criterion: &mut Criterion, name: &str, movie: &Description, rust: Write, original: Write) {
    let criterion = RefCell::new(criterion);
    movie.write(|movie, out, capacity| {
        // SAFETY: `movie` is valid and `out` has `capacity` bytes.
        let size = unsafe { rust(movie, out, capacity) };
        if out.is_null() {
            let run = |write: Write| {
                let mut buffer = vec![0; size];
                move || {
                    // SAFETY: as above.
                    assert_eq!(unsafe { write(movie, buffer.as_mut_ptr(), size) }, size);
                    buffer[size - 1]
                }
            };
            super::pair(&mut criterion.borrow_mut(), name, run(rust), run(original));
        }
        size
    });
}

pub fn benchmarks(criterion: &mut Criterion) {
    for (name, size) in [
        ("outputs/av1_packet_1k", 1_000),
        ("outputs/av1_packet_40k", 40_000),
        ("outputs/av1_packet_400k", 400_000),
    ] {
        let data = temporal_unit(size);
        super::pair(
            criterion,
            name,
            || rust_packet(&data),
            || original_packet(&data),
        );
    }

    boxes(
        criterion,
        "outputs/mp4_moof_2s",
        &movie(120),
        |movie, out, capacity| unsafe { obs_outputs_mp4_moof(movie, 5000, out, capacity) },
        |movie, out, capacity| unsafe { oracle_outputs_mp4_moof(movie, 5000, out, capacity) },
    );
    boxes(
        criterion,
        "outputs/mp4_moov_1h",
        &movie(216_000),
        |movie, out, capacity| unsafe { obs_outputs_mp4_moov(movie, false, out, capacity) },
        |movie, out, capacity| unsafe { oracle_outputs_mp4_moov(movie, false, out, capacity) },
    );
}
