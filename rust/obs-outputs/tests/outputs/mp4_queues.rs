//! The packet queues and sample tables of MP4 and MOV files, through the C ABI
//! `mp4-mux.c.h` calls.

use core::ffi::c_void;
use core::ptr;
use obs_outputs::ffi::mp4::{Mp4Table, Mp4Track};
use obs_outputs::ffi::mp4_queues::*;
use obs_outputs::mp4::{Chunk, FragmentSample, SampleDelta, SampleOffset};
use std::cell::RefCell;

/// The functions of one implementation.
#[derive(Clone, Copy)]
pub struct Api {
    pub create: unsafe extern "C" fn(bool, Mp4Release, *mut c_void) -> *mut Mp4Queues,
    pub destroy: unsafe extern "C" fn(*mut Mp4Queues),
    pub add_track: unsafe extern "C" fn(*mut Mp4Queues, *const Mp4TrackInfo) -> usize,
    pub push: unsafe extern "C" fn(*mut Mp4Queues, usize, *const Mp4Packet) -> bool,
    pub queued: unsafe extern "C" fn(*const Mp4Queues, usize) -> usize,
    pub ready: unsafe extern "C" fn(*const Mp4Queues, i64) -> bool,
    pub duration: unsafe extern "C" fn(*const Mp4Queues) -> u64,
    pub collect: unsafe extern "C" fn(*mut Mp4Queues, usize, i64) -> u64,
    pub describe: unsafe extern "C" fn(*const Mp4Queues, usize, *mut Mp4Track),
    pub begin_chunk: unsafe extern "C" fn(*mut Mp4Queues, usize, i64) -> bool,
    pub take: unsafe extern "C" fn(*mut Mp4Queues, usize, *mut Mp4Packet) -> bool,
    pub end_chunk: unsafe extern "C" fn(*mut Mp4Queues, usize, i64),
}

pub const RUST: Api = Api {
    create: obs_outputs_mp4_queues_create,
    destroy: obs_outputs_mp4_queues_destroy,
    add_track: obs_outputs_mp4_queues_add_track,
    push: obs_outputs_mp4_queues_push,
    queued: obs_outputs_mp4_queues_queued,
    ready: obs_outputs_mp4_queues_ready,
    duration: obs_outputs_mp4_queues_duration,
    collect: obs_outputs_mp4_queues_collect,
    describe: obs_outputs_mp4_queues_describe,
    begin_chunk: obs_outputs_mp4_queues_begin_chunk,
    take: obs_outputs_mp4_queues_take,
    end_chunk: obs_outputs_mp4_queues_end_chunk,
};

pub const VIDEO: i32 = 1;
pub const AUDIO: i32 = 2;
pub const CHAPTERS: i32 = 3;

/// What the boxes get to know about a track, copied.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tables {
    pub ids: (i32, i32, u32, u32, u32, u32),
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
}

unsafe fn copy<T: Copy>(table: Mp4Table) -> Vec<T> {
    if table.num == 0 {
        return Vec::new();
    }
    unsafe { core::slice::from_raw_parts(table.array.cast::<T>(), table.num) }.to_vec()
}

/// What the release callback sees.
struct Released {
    packets: RefCell<Vec<usize>>,
    /// Asked for its state in every call.
    ask: RefCell<Option<(Api, *mut Mp4Queues)>>,
    queued: RefCell<Vec<usize>>,
}

unsafe extern "C" fn release(param: *mut c_void, data: *mut u8) {
    let released = unsafe { &*param.cast::<Released>() };
    released.packets.borrow_mut().push(data as usize);
    let ask = *released.ask.borrow();
    if let Some((api, queues)) = ask {
        let queued = unsafe {
            (api.ready)(queues, 1);
            (api.duration)(queues);
            (api.queued)(queues, 0)
        };
        released.queued.borrow_mut().push(queued);
    }
}

/// The queues of a muxer. A packet's data is its number: nothing reads it.
pub struct Queues {
    api: Api,
    queues: *mut Mp4Queues,
    released: Box<Released>,
    pushed: usize,
    pub taken: Vec<usize>,
}

impl Queues {
    pub fn new(api: Api, negative_cts: bool) -> Self {
        let released = Box::new(Released {
            packets: RefCell::default(),
            ask: RefCell::default(),
            queued: RefCell::default(),
        });
        let param = (&raw const *released).cast_mut().cast();
        Self {
            api,
            queues: unsafe { (api.create)(negative_cts, release, param) },
            released,
            pushed: 0,
            taken: Vec::new(),
        }
    }

    pub fn add(&self, kind: i32, timebase_den: u32, sample_size: u32) -> usize {
        let info = Mp4TrackInfo {
            kind,
            codec: if kind == VIDEO { 1 } else { 5 },
            id: 7,
            timebase_num: if kind == VIDEO { 2 } else { 1 },
            timebase_den,
            timescale: timebase_den,
            sample_size,
            frame_size: 1024,
        };
        unsafe { (self.api.add_track)(self.queues, &info) }
    }

    pub fn push(&mut self, track: usize, packet: Mp4Packet) -> bool {
        self.pushed += 1;
        let packet = Mp4Packet {
            data: ptr::without_provenance_mut(self.pushed),
            ..packet
        };
        unsafe { (self.api.push)(self.queues, track, &packet) }
    }

    pub fn queued(&self, track: usize) -> usize {
        unsafe { (self.api.queued)(self.queues, track) }
    }

    pub fn ready(&self, next_frag_pts: i64) -> bool {
        unsafe { (self.api.ready)(self.queues, next_frag_pts) }
    }

    pub fn duration(&self) -> u64 {
        unsafe { (self.api.duration)(self.queues) }
    }

    pub fn collect(&mut self, track: usize, next_frag_pts: i64) -> u64 {
        unsafe { (self.api.collect)(self.queues, track, next_frag_pts) }
    }

    pub fn tables(&self, track: usize) -> Tables {
        // SAFETY: a struct of numbers and pointers.
        let mut raw: Mp4Track = unsafe { core::mem::zeroed() };
        unsafe { (self.api.describe)(self.queues, track, &mut raw) };
        Tables {
            ids: (
                raw.kind,
                raw.codec,
                raw.id,
                raw.timebase_den,
                raw.timescale,
                raw.sample_size,
            ),
            samples: raw.samples,
            duration: raw.duration,
            first_pts: raw.first_pts,
            first_offset: raw.first_offset,
            needs_ctts: raw.needs_ctts,
            sample_sizes: unsafe { copy(raw.sample_sizes) },
            chunks: unsafe { copy(raw.chunks) },
            deltas: unsafe { copy(raw.deltas) },
            offsets: unsafe { copy(raw.offsets) },
            sync_samples: unsafe { copy(raw.sync_samples) },
            fragment_samples: unsafe { copy(raw.fragment_samples) },
        }
    }

    /// Writes a track's part of a fragment at `pos`, but at most `limit`
    /// packets. Returns the sizes.
    pub fn write(&mut self, track: usize, pos: i64, limit: usize) -> Option<Vec<usize>> {
        let mut sizes = Vec::new();
        if !unsafe { (self.api.begin_chunk)(self.queues, track, pos) } {
            return None;
        }
        while sizes.len() < limit {
            let mut packet = PACKET;
            if !unsafe { (self.api.take)(self.queues, track, &mut packet) } {
                let end = pos + sizes.iter().sum::<usize>() as i64;
                unsafe { (self.api.end_chunk)(self.queues, track, end) };
                break;
            }
            self.taken.push(packet.data as usize);
            sizes.push(packet.size);
        }
        Some(sizes)
    }

    /// Lets every release ask the queues for their state.
    fn ask_on_release(&self) {
        *self.released.ask.borrow_mut() = Some((self.api, self.queues));
    }

    pub fn released(&self) -> Vec<usize> {
        self.released.packets.borrow().clone()
    }

    /// Destroys the queues. Every packet must have been taken or released, and
    /// only once. Returns what was released, in its order.
    pub fn end(mut self) -> Vec<usize> {
        unsafe { (self.api.destroy)(self.queues) };
        self.queues = ptr::null_mut();
        let released = self.released();
        let mut all = [&self.taken[..], &released].concat();
        all.sort_unstable();
        assert_eq!(all, (1..=self.pushed).collect::<Vec<_>>());
        released
    }
}

pub const PACKET: Mp4Packet = Mp4Packet {
    data: ptr::null_mut(),
    size: 100,
    pts: 0,
    dts: 0,
    timebase_den: 60,
    keyframe: false,
};

fn frame(dts: i64, offset: i64, size: usize, keyframe: bool) -> Mp4Packet {
    Mp4Packet {
        size,
        pts: dts + offset,
        dts,
        keyframe,
        ..PACKET
    }
}

fn sound(number: i64, size: usize) -> Mp4Packet {
    Mp4Packet {
        size,
        pts: number * 1024,
        dts: number * 1024,
        timebase_den: 48000,
        keyframe: true,
        ..PACKET
    }
}

/// The last packet of a recording has none after it that gives its duration, and
/// none before it in its fragment if it is alone there (#7883).
#[test]
fn lone_last_packet() {
    const PCM_FRAME: u32 = 12;
    let sound = |number| sound(number, 6000);
    let video = |number: i64| frame(number * 3, 0, 100, number == 2);
    // the first two packets are in a fragment of their own
    let durations = |kind, sample_size, packets: &[Mp4Packet]| {
        let den = if kind == VIDEO { 60 } else { 48000 };
        let mut queues = Queues::new(RUST, false);
        let track = queues.add(kind, den, sample_size);
        for &packet in packets {
            assert!(queues.push(track, packet));
        }
        if packets.len() > 1 {
            let last = packets[packets.len() - 1];
            queues.collect(track, last.pts * 1_000_000 / i64::from(den));
            assert_eq!(queues.write(track, 0, 9).unwrap().len(), 2);
        }
        assert_eq!(queues.collect(track, 0), packets[0].size as u64);
        let tables = queues.tables(track);
        assert_eq!(queues.write(track, 0, 9).unwrap().len(), 1);
        assert!(queues.end().is_empty());
        assert_eq!(tables.fragment_samples.len(), 1);
        (tables.fragment_samples[0].duration, tables.duration)
    };
    // the only packet of the track: one frame
    assert_eq!(durations(VIDEO, 0, &[video(0)]), (2, 2));
    assert_eq!(durations(AUDIO, 0, &[sound(0)]), (1024, 1024));
    assert_eq!(durations(AUDIO, PCM_FRAME, &[sound(0)]), (500, 500));
    // as long as the packet before it
    let videos: Vec<_> = (0..3).map(video).collect();
    assert_eq!(durations(VIDEO, 0, &videos), (3, 9));
    let sounds: Vec<_> = (0..3).map(sound).collect();
    assert_eq!(durations(AUDIO, 0, &sounds), (1024, 3072));
    // the deltas of PCM are those of its samples
    assert_eq!(durations(AUDIO, PCM_FRAME, &sounds), (500, 2548));
}

/// A fragment is written when every track has reached the time of the next
/// keyframe.
#[test]
fn fragment_waits_for_every_track() {
    let mut queues = Queues::new(RUST, false);
    let (video, audio) = (queues.add(VIDEO, 60, 0), queues.add(AUDIO, 48000, 0));
    assert_eq!((video, audio), (0, 1));
    assert!(!queues.ready(0));

    assert!(queues.push(video, frame(60, 0, 10, true)));
    assert!(!queues.ready(1_000_000));
    assert!(queues.push(audio, sound(46, 5)));
    assert!(!queues.ready(1_000_000));
    assert!(queues.push(audio, sound(47, 5)));
    assert!(queues.ready(1_000_000));
    assert!(!queues.ready(1_000_001));
    assert!(!queues.ready(0));
    assert_eq!((queues.queued(video), queues.queued(audio)), (1, 2));
    queues.end();
}

#[test]
fn tables_of_two_fragments() {
    let mut queues = Queues::new(RUST, false);
    let video = queues.add(VIDEO, 60, 0);
    // dts, composition offset, size, keyframe
    for (dts, offset, size, key) in [
        (0, 1, 50, true),
        (1, 2, 10, false),
        (2, 0, 11, false),
        (4, 1, 12, false), // a frame was left out before this one
        (5, 1, 60, true),
        (6, 1, 13, false),
        (7, 1, 14, false),
    ] {
        assert!(queues.push(video, frame(dts, offset, size, key)));
    }
    // Before the first fragment, the offset is that of the first packet.
    assert_eq!(queues.tables(video).first_offset, 1);

    // The second keyframe is shown at frame 6.
    assert_eq!(queues.collect(video, 100_000), 50 + 10 + 11 + 12);
    let samples = |samples: &[(u32, i32, u32)]| {
        samples
            .iter()
            .map(|&(size, offset, duration)| FragmentSample {
                size,
                offset,
                duration,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        queues.tables(video).fragment_samples,
        samples(&[(50, 1, 1), (10, 2, 1), (11, 0, 2), (12, 1, 1)])
    );
    assert_eq!(
        queues.write(video, 1000, usize::MAX),
        Some(vec![50, 10, 11, 12])
    );
    assert_eq!(queues.queued(video), 3);

    // The rest. The last packet is as long as the one before it.
    assert_eq!(queues.collect(video, 0), 60 + 13 + 14);
    assert_eq!(
        queues.write(video, 3000, usize::MAX),
        Some(vec![60, 13, 14])
    );

    let tables = queues.tables(video);
    assert_eq!(tables.ids, (VIDEO, 1, 7, 60, 60, 0));
    assert_eq!((tables.samples, tables.duration), (7, 8));
    assert_eq!((tables.first_pts, tables.first_offset), (1, 1));
    assert!(tables.needs_ctts);
    assert_eq!(tables.sample_sizes, [50, 10, 11, 12, 60, 13, 14]);
    let chunk = |offset, size, samples| Chunk {
        offset,
        size,
        samples,
    };
    assert_eq!(tables.chunks, [chunk(1000, 83, 4), chunk(3000, 87, 3)]);
    let delta = |count, delta| SampleDelta { count, delta };
    assert_eq!(tables.deltas, [delta(2, 1), delta(1, 2), delta(4, 1)]);
    let offset = |count, offset| SampleOffset { count, offset };
    assert_eq!(
        tables.offsets,
        [offset(1, 1), offset(1, 2), offset(1, 0), offset(4, 1)]
    );
    assert_eq!(tables.sync_samples, [1, 5]);
    assert!(tables.fragment_samples.is_empty());
    assert_eq!(queues.duration(), 133); // milliseconds
    assert_eq!(queues.taken, [1, 2, 3, 4, 5, 6, 7]);
    assert!(queues.end().is_empty());
}

/// With negative composition offsets, the first frame gets 0.
#[test]
fn negative_offsets() {
    let mut queues = Queues::new(RUST, true);
    let video = queues.add(VIDEO, 60, 0);
    for (dts, offset) in [(0, 2), (1, 4), (2, 0), (3, 2)] {
        queues.push(video, frame(dts, offset, 1, dts == 0));
    }
    queues.collect(video, 0);
    let tables = queues.tables(video);
    assert_eq!(
        tables.offsets.iter().map(|o| o.offset).collect::<Vec<_>>(),
        [0, 2, -2, 0]
    );
    assert_eq!((tables.first_pts, tables.first_offset), (2, 0));
    queues.end();
}

/// PCM counts samples, not packets: their size is always the same.
#[test]
fn fixed_sample_size() {
    let mut queues = Queues::new(RUST, false);
    let audio = queues.add(AUDIO, 48000, 4);
    for i in 0..3 {
        queues.push(audio, sound(i, 4096));
    }
    assert_eq!(queues.collect(audio, 0), 3 * 4096);
    assert_eq!(queues.tables(audio).fragment_samples[0].duration, 1024);
    queues.write(audio, 64, usize::MAX);

    let tables = queues.tables(audio);
    assert_eq!((tables.samples, tables.duration), (3 * 1024, 3 * 1024));
    assert_eq!(
        tables.deltas,
        [SampleDelta {
            count: 3 * 1024,
            delta: 1
        }]
    );
    assert!(tables.sample_sizes.is_empty());
    assert_eq!(
        tables.chunks,
        [Chunk {
            offset: 64,
            size: 3 * 4096,
            samples: 3 * 1024
        }]
    );
    queues.end();
}

/// Chapters neither hold a fragment back nor count for the duration.
#[test]
fn chapters_are_apart() {
    let mut queues = Queues::new(RUST, false);
    let video = queues.add(VIDEO, 60, 0);
    let chapters = queues.add(CHAPTERS, 1000, 0);
    assert_eq!(chapters, OBS_OUTPUTS_MP4_CHAPTERS);
    queues.push(video, frame(60, 0, 1, true));
    assert!(queues.ready(1_000_000));
    for dts in [0, 5000] {
        let packet = Mp4Packet {
            timebase_den: 1000,
            ..frame(dts, 0, 20, false)
        };
        assert!(queues.push(chapters, packet));
    }
    assert_eq!(queues.queued(chapters), 2);
    assert_eq!(queues.collect(chapters, 0), 40);
    assert_eq!(queues.tables(chapters).duration, 10_000);
    assert_eq!(queues.duration(), 0);
    queues.end();
}

/// A packet's one reference goes to the queues with every push, and from there
/// to exactly one place.
#[test]
fn every_packet_is_let_go_of_once() {
    let start = || {
        let mut queues = Queues::new(RUST, false);
        let video = queues.add(VIDEO, 60, 0);
        for dts in 0..6 {
            queues.push(video, frame(dts, 0, 10, dts == 0));
        }
        (queues, video)
    };

    // The muxer goes away with packets queued,
    let (queues, _) = start();
    assert_eq!(queues.end(), [1, 2, 3, 4, 5, 6]);

    // with a fragment collected,
    let (mut queues, video) = start();
    queues.collect(video, 0);
    assert_eq!(queues.end(), [1, 2, 3, 4, 5, 6]);

    // and in each place of a fragment it writes.
    for written in 0..=6 {
        let (mut queues, video) = start();
        queues.collect(video, 0);
        queues.write(video, 0, written);
        assert_eq!(queues.taken.len(), written);
        assert_eq!(queues.end().len(), 6 - written);
    }

    // A refused packet is let go of at once.
    let (mut queues, video) = start();
    for track in [video + 1, OBS_OUTPUTS_MP4_CHAPTERS] {
        assert!(!queues.push(track, frame(6, 0, 10, false)));
    }
    assert_eq!(queues.released(), [7, 8]);
    assert_eq!(queues.end(), [7, 8, 1, 2, 3, 4, 5, 6]);

    unsafe { obs_outputs_mp4_queues_destroy(ptr::null_mut()) };
}

/// The callback may look at the queues: nothing borrows them while it runs, and
/// the packet is no longer in them.
#[test]
fn release_can_call_back() {
    let mut queues = Queues::new(RUST, false);
    let video = queues.add(VIDEO, 60, 0);
    for dts in 0..3 {
        queues.push(video, frame(dts, 0, 10, dts == 0));
    }
    queues.ask_on_release();
    assert!(!queues.push(video + 1, frame(3, 0, 10, false)));
    assert_eq!(*queues.released.queued.borrow(), [3]);

    let api = queues.api;
    unsafe { (api.destroy)(queues.queues) };
    assert_eq!(*queues.released.queued.borrow(), [3, 2, 1, 0]);
}

#[test]
fn data_headers() {
    let header = |size, large_size| {
        let mut out = [0xee; 16];
        let len = unsafe { obs_outputs_mp4_mdat_header(size, large_size, out.as_mut_ptr()) };
        out[..len].to_vec()
    };
    assert_eq!(header(0x1234, 0), b"\x00\x00\x12\x34mdat");
    assert_eq!(header(u64::from(u32::MAX), 0), b"\xff\xff\xff\xffmdat");
    assert_eq!(
        header(1 << 32, (1 << 32) + 8),
        b"\x00\x00\x00\x01mdat\x00\x00\x00\x01\x00\x00\x00\x08"
    );

    let mut out = [0xee; 16];
    assert_eq!(
        unsafe { obs_outputs_mp4_placeholder(false, out.as_mut_ptr()) },
        16
    );
    assert_eq!(&out, b"\x00\x00\x00\x10free\0\0\0\0\0\0\0\0");
    assert_eq!(
        unsafe { obs_outputs_mp4_placeholder(true, out.as_mut_ptr()) },
        16
    );
    assert_eq!(&out, b"\x00\x00\x00\x10wide\0\0\0\0\0\0\0\0");
}
