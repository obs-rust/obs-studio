//! Tier 1 for `obs_output::encoder_receive_audio` (#6696): audio packets of
//! an audio encoder on a model with real deques. The first packet's reset,
//! the pause drop and cut, the start alignment against the paired video
//! encoder (no video yet, wait, truncate, clear, replay of the buffered
//! audio from the video's start), the unpaired start, the frame sends with
//! their pts step and the stop at a failed encode, all inside the two
//! profiler scopes, with the order of every call that has an effect.
//!
//! Intentional difference from the C (#7094): the paired video encoder's
//! `start_ts` is read once and kept only if `start_ts_set` is still set
//! after the read; a shutdown in between counts as no video yet. The C
//! used whatever it read.
use obs_output::encoder_receive_audio::{
    MAX_AV_PLANES, Paired, ReceiveAudio, Source, receive_audio,
};
use std::collections::VecDeque;

/// 1000 Hz: one frame is one millisecond.
const RATE: u32 = 1_000;
const MS: u64 = 1_000_000;
/// Planar float.
const BLOCK: usize = 4;
const FRAMESIZE: usize = 4;
const FRAME_BYTES: usize = FRAMESIZE * BLOCK;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    ProfileStart,
    CopyPacket,
    SetFirstRawTs(u64),
    MarkFirstReceived,
    InputFree(usize),
    PauseCheck(u32),
    BufferProfileStart,
    PairedGet,
    PairedStartTsSet,
    PairedStartTs,
    PairedRelease(bool),
    SetStartTs(u64),
    TakeInput(usize),
    PushBack(Source, usize, usize, usize),
    FreeTaken(usize),
    BufferProfileEnd,
    FrameZero,
    PopFront(usize),
    FramePlane(usize),
    FrameSet(u32, i64),
    Encode,
    SetCurPts(i64),
    ProfileEnd,
}

#[derive(Clone, Debug)]
struct Packet {
    timestamp: u64,
    frames: u32,
    planes: Vec<Vec<u8>>,
}

/// A packet of `frames` frames at `start_ms`, whose bytes say which frame
/// (from 0 at time 0) and plane they belong to.
fn packet(start_ms: u64, frames: u32, planes: usize) -> Packet {
    let first = usize::try_from(start_ms).expect("ms");
    let count = usize::try_from(frames).expect("frames");
    Packet {
        timestamp: start_ms * MS,
        frames,
        planes: (0..planes)
            .map(|p| {
                (first..first + count)
                    .flat_map(|f| sample(f, p))
                    .collect::<Vec<u8>>()
            })
            .collect(),
    }
}

fn sample(frame: usize, plane: usize) -> [u8; BLOCK] {
    let v = u32::try_from(frame * 16 + plane).expect("small");
    v.to_le_bytes()
}

/// The frame a plane's bytes start with.
fn first_frame(bytes: &[u8]) -> usize {
    let v = u32::from_le_bytes(bytes[..4].try_into().expect("4 bytes"));
    usize::try_from(v / 16).expect("small")
}

#[derive(Clone, Copy, Debug)]
struct Pair {
    alive: bool,
    start_ts_set: bool,
    start_ts: u64,
    /// The video encoder shuts down while its `start_ts` is read: the read
    /// still sees the old time, then the flag and the time are cleared.
    shuts_down_on_read: bool,
}

#[derive(Clone, Copy, Debug)]
enum Pause {
    Pass,
    Drop,
    /// Cuts this many frames off the front.
    Cut(u32),
}

#[derive(Debug, Clone)]
struct Encoded {
    planes: Vec<Vec<u8>>,
    linesize: Vec<u32>,
    frames: u32,
    pts: i64,
}

#[derive(Debug)]
struct Model {
    packet: Packet,
    copy: Option<Packet>,
    planes: usize,
    first_received: bool,
    first_raw_ts: u64,
    start_ts: u64,
    cur_pts: i64,
    input: Vec<VecDeque<u8>>,
    output: Vec<Vec<u8>>,
    taken: Vec<Option<Vec<u8>>>,
    paired: Option<Pair>,
    held: bool,
    pause: Pause,
    /// The results of the encodes in order; true once they run out.
    encode_results: VecDeque<bool>,
    frame_planes: Vec<Option<usize>>,
    frame_frames: u32,
    frame_pts: i64,
    encodes: Vec<Encoded>,
    profile_depth: u32,
    calls: Vec<Call>,
}

impl Model {
    fn new(planes: usize) -> Self {
        Self {
            packet: packet(0, 0, planes),
            copy: None,
            planes,
            first_received: true,
            first_raw_ts: 0,
            start_ts: 0,
            cur_pts: 0,
            input: vec![VecDeque::new(); MAX_AV_PLANES],
            output: vec![vec![0; FRAME_BYTES]; MAX_AV_PLANES],
            taken: vec![None; MAX_AV_PLANES],
            paired: None,
            held: false,
            pause: Pause::Pass,
            encode_results: VecDeque::new(),
            frame_planes: vec![None; MAX_AV_PLANES],
            frame_frames: 0,
            frame_pts: 0,
            encodes: Vec::new(),
            profile_depth: 0,
            calls: Vec::new(),
        }
    }

    /// Feeds one packet and checks what every call leaves balanced.
    fn feed(&mut self, packet: Packet) {
        self.packet = packet;
        self.copy = None;
        self.calls.clear();
        receive_audio(self);
        assert!(!self.held, "a paired reference left held");
        assert_eq!(self.profile_depth, 0, "a profiler scope left open");
        assert!(
            self.taken.iter().all(Option::is_none),
            "buffered audio not freed"
        );
    }

    fn copy(&self) -> &Packet {
        self.copy.as_ref().expect("the packet copied first")
    }

    fn buffered(&self, plane: usize) -> Vec<u8> {
        self.input[plane].iter().copied().collect()
    }

    fn pushes(&self) -> Vec<Call> {
        self.calls
            .iter()
            .filter(|c| matches!(c, Call::PushBack(..)))
            .cloned()
            .collect()
    }

    fn has(&self, call: &Call) -> bool {
        self.calls.contains(call)
    }
}

impl ReceiveAudio for Model {
    fn profile_start(&mut self) {
        assert_eq!(self.profile_depth, 0);
        self.profile_depth = 1;
        self.calls.push(Call::ProfileStart);
    }
    fn copy_packet(&mut self) {
        self.calls.push(Call::CopyPacket);
        self.copy = Some(self.packet.clone());
    }
    fn timestamp(&mut self) -> u64 {
        self.copy().timestamp
    }
    fn frames(&mut self) -> u32 {
        self.copy().frames
    }
    fn first_received(&mut self) -> bool {
        self.first_received
    }
    fn set_first_raw_ts(&mut self, timestamp: u64) {
        self.calls.push(Call::SetFirstRawTs(timestamp));
        self.first_raw_ts = timestamp;
    }
    fn mark_first_received(&mut self) {
        self.calls.push(Call::MarkFirstReceived);
        self.first_received = true;
    }
    fn planes(&mut self) -> usize {
        self.planes
    }
    fn input_free(&mut self, plane: usize) {
        self.calls.push(Call::InputFree(plane));
        self.input[plane] = VecDeque::new();
    }
    fn samplerate(&mut self) -> u32 {
        RATE
    }
    fn pause_check(&mut self, samplerate: u32) -> bool {
        self.calls.push(Call::PauseCheck(samplerate));
        match self.pause {
            Pause::Pass => false,
            Pause::Drop => true,
            Pause::Cut(cut) => {
                let copy = self.copy.as_mut().expect("copied");
                let bytes = usize::try_from(cut).expect("cut") * BLOCK;
                for plane in &mut copy.planes {
                    plane.drain(..bytes);
                }
                copy.frames -= cut;
                copy.timestamp += u64::from(cut) * MS;
                false
            }
        }
    }
    fn buffer_profile_start(&mut self) {
        assert_eq!(self.profile_depth, 1);
        self.profile_depth = 2;
        self.calls.push(Call::BufferProfileStart);
    }
    fn blocksize(&mut self) -> usize {
        BLOCK
    }
    fn paired_count(&mut self) -> usize {
        usize::from(self.paired.is_some())
    }
    fn paired_get(&mut self) -> Paired {
        self.calls.push(Call::PairedGet);
        let pair = self.paired.expect("paired_get only with a paired encoder");
        assert!(!self.held);
        if pair.alive {
            self.held = true;
            Paired::Alive
        } else {
            Paired::None
        }
    }
    fn paired_start_ts_set(&mut self) -> bool {
        self.calls.push(Call::PairedStartTsSet);
        assert!(self.held);
        self.paired.expect("paired").start_ts_set
    }
    fn paired_start_ts(&mut self) -> u64 {
        self.calls.push(Call::PairedStartTs);
        assert!(self.held);
        let pair = self.paired.as_mut().expect("paired");
        let start_ts = pair.start_ts;
        if pair.shuts_down_on_read {
            pair.start_ts_set = false;
            pair.start_ts = 0;
        }
        start_ts
    }
    fn paired_release(&mut self) {
        self.calls.push(Call::PairedRelease(self.held));
        self.held = false;
    }
    fn start_ts(&mut self) -> u64 {
        self.start_ts
    }
    fn set_start_ts(&mut self, start_ts: u64) {
        self.calls.push(Call::SetStartTs(start_ts));
        self.start_ts = start_ts;
    }
    fn first_raw_ts(&mut self) -> u64 {
        self.first_raw_ts
    }
    fn input_size(&mut self) -> usize {
        self.input[0].len()
    }
    fn take_input(&mut self, plane: usize) {
        self.calls.push(Call::TakeInput(plane));
        assert!(self.taken[plane].is_none());
        let data: Vec<u8> = std::mem::take(&mut self.input[plane]).into();
        self.taken[plane] = Some(data);
    }
    fn push_back(&mut self, source: Source, plane: usize, offset: usize, size: usize) {
        self.calls.push(Call::PushBack(source, plane, offset, size));
        let data = match source {
            Source::Packet => self.copy().planes[plane].clone(),
            Source::Buffer => self.taken[plane].clone().expect("taken"),
        };
        assert!(offset + size <= data.len(), "push past the plane's end");
        self.input[plane].extend(&data[offset..offset + size]);
    }
    fn free_taken(&mut self, plane: usize) {
        self.calls.push(Call::FreeTaken(plane));
        assert!(self.taken[plane].take().is_some(), "free without a take");
    }
    fn buffer_profile_end(&mut self) {
        assert_eq!(self.profile_depth, 2);
        self.profile_depth = 1;
        self.calls.push(Call::BufferProfileEnd);
    }
    fn framesize_bytes(&mut self) -> usize {
        FRAME_BYTES
    }
    fn frame_zero(&mut self) {
        self.calls.push(Call::FrameZero);
        self.frame_planes = vec![None; MAX_AV_PLANES];
        self.frame_frames = 0;
        self.frame_pts = 0;
    }
    fn pop_front(&mut self, plane: usize) {
        self.calls.push(Call::PopFront(plane));
        assert!(self.input[plane].len() >= FRAME_BYTES, "pop past the end");
        let bytes: Vec<u8> = self.input[plane].drain(..FRAME_BYTES).collect();
        self.output[plane] = bytes;
    }
    fn frame_plane(&mut self, plane: usize) {
        self.calls.push(Call::FramePlane(plane));
        self.frame_planes[plane] = Some(plane);
    }
    fn framesize(&mut self) -> usize {
        FRAMESIZE
    }
    fn cur_pts(&mut self) -> i64 {
        self.cur_pts
    }
    fn frame_set(&mut self, frames: u32, pts: i64) {
        self.calls.push(Call::FrameSet(frames, pts));
        self.frame_frames = frames;
        self.frame_pts = pts;
    }
    fn encode(&mut self) -> bool {
        self.calls.push(Call::Encode);
        let planes = self
            .frame_planes
            .iter()
            .flatten()
            .map(|&p| self.output[p].clone())
            .collect();
        let linesize = self
            .frame_planes
            .iter()
            .map(|p| if p.is_some() { 16 } else { 0 })
            .collect();
        self.encodes.push(Encoded {
            planes,
            linesize,
            frames: self.frame_frames,
            pts: self.frame_pts,
        });
        self.encode_results.pop_front().unwrap_or(true)
    }
    fn set_cur_pts(&mut self, pts: i64) {
        self.calls.push(Call::SetCurPts(pts));
        self.cur_pts = pts;
    }
    fn profile_end(&mut self) {
        assert_eq!(self.profile_depth, 1);
        self.profile_depth = 0;
        self.calls.push(Call::ProfileEnd);
    }
}

fn paired(start_ts_set: bool, start_ts: u64) -> Option<Pair> {
    Some(Pair {
        alive: true,
        start_ts_set,
        start_ts,
        shuts_down_on_read: false,
    })
}

/// The frames each encode started with (plane 0).
fn encoded_frames(model: &Model) -> Vec<usize> {
    model
        .encodes
        .iter()
        .map(|e| first_frame(&e.planes[0]))
        .collect()
}

#[test]
fn first_unpaired_packet_starts_and_sends_two_frames() {
    let mut m = Model::new(2);
    m.first_received = false;
    m.input[0].extend([9u8; 3]);
    m.feed(packet(10, 8, 2));

    assert_eq!(
        m.calls,
        [
            Call::ProfileStart,
            Call::CopyPacket,
            Call::SetFirstRawTs(10 * MS),
            Call::MarkFirstReceived,
            Call::InputFree(0),
            Call::InputFree(1),
            Call::PauseCheck(RATE),
            Call::BufferProfileStart,
            Call::SetStartTs(10 * MS),
            Call::PushBack(Source::Packet, 0, 0, 32),
            Call::PushBack(Source::Packet, 1, 0, 32),
            Call::PairedRelease(false),
            Call::BufferProfileEnd,
            Call::FrameZero,
            Call::PopFront(0),
            Call::FramePlane(0),
            Call::PopFront(1),
            Call::FramePlane(1),
            Call::FrameSet(4, 0),
            Call::Encode,
            Call::SetCurPts(4),
            Call::FrameZero,
            Call::PopFront(0),
            Call::FramePlane(0),
            Call::PopFront(1),
            Call::FramePlane(1),
            Call::FrameSet(4, 4),
            Call::Encode,
            Call::SetCurPts(8),
            Call::ProfileEnd,
        ]
    );
    assert_eq!(m.first_raw_ts, 10 * MS);
    assert_eq!(encoded_frames(&m), [10, 14]);
    let first = &m.encodes[0];
    assert_eq!(first.planes.len(), 2);
    assert_eq!(first.planes[1][..4], sample(10, 1));
    assert_eq!(first.linesize, [16, 16, 0, 0, 0, 0, 0, 0]);
    assert_eq!(first.frames, 4);
    assert!(m.input[0].is_empty());
}

#[test]
fn partial_frame_stays_buffered_and_later_packets_continue_it() {
    let mut m = Model::new(1);
    m.feed(packet(1, 6, 1));
    assert_eq!(encoded_frames(&m), [1]);
    assert_eq!(m.buffered(0).len(), 2 * BLOCK);
    m.feed(packet(7, 6, 1));
    assert_eq!(encoded_frames(&m), [1, 5, 9]);
    assert_eq!(m.cur_pts, 12);
    assert!(m.input[0].is_empty());
    assert_eq!(m.start_ts, MS, "started at the first packet");
}

#[test]
fn received_encoder_does_not_reset() {
    let mut m = Model::new(1);
    m.first_raw_ts = 3;
    m.input[0].extend([1u8; 4]);
    m.feed(packet(0, 1, 1));
    assert!(!m.has(&Call::MarkFirstReceived));
    assert!(!m.has(&Call::InputFree(0)));
    assert_eq!(m.first_raw_ts, 3);
    assert_eq!(m.buffered(0).len(), 8);
}

#[test]
fn pause_drop_ends_after_the_first_packet_reset() {
    let mut m = Model::new(2);
    m.first_received = false;
    m.pause = Pause::Drop;
    m.feed(packet(5, 8, 2));
    assert_eq!(
        m.calls,
        [
            Call::ProfileStart,
            Call::CopyPacket,
            Call::SetFirstRawTs(5 * MS),
            Call::MarkFirstReceived,
            Call::InputFree(0),
            Call::InputFree(1),
            Call::PauseCheck(RATE),
            Call::ProfileEnd,
        ]
    );
    assert!(m.input[0].is_empty());
    assert_eq!(m.start_ts, 0);
}

#[test]
fn pause_cut_is_what_gets_buffered() {
    let mut m = Model::new(1);
    m.pause = Pause::Cut(3);
    m.feed(packet(20, 8, 1));
    // Started at the cut packet's time; its 5 frames: one sent, one left.
    assert_eq!(m.start_ts, 23 * MS);
    assert!(m.has(&Call::PushBack(Source::Packet, 0, 0, 20)));
    assert_eq!(encoded_frames(&m), [23]);
    assert_eq!(first_frame(&m.buffered(0)), 27);
}

#[test]
fn paired_without_video_buffers_and_does_not_send() {
    for (set, ts) in [(false, 7 * MS), (true, 0)] {
        let mut m = Model::new(1);
        m.paired = paired(set, ts);
        m.feed(packet(0, 8, 1));
        assert_eq!(
            m.calls,
            [
                Call::ProfileStart,
                Call::CopyPacket,
                Call::PauseCheck(RATE),
                Call::BufferProfileStart,
                Call::PairedGet,
                Call::PairedStartTsSet,
            ]
            .into_iter()
            // Read, then the flag checked again (#7094).
            .chain(
                set.then_some([Call::PairedStartTs, Call::PairedStartTsSet])
                    .into_iter()
                    .flatten(),
            )
            .chain([
                Call::PushBack(Source::Packet, 0, 0, 32),
                Call::PairedRelease(true),
                Call::BufferProfileEnd,
                Call::ProfileEnd,
            ])
            .collect::<Vec<_>>(),
            "start_ts_set {set}"
        );
        assert!(m.encodes.is_empty());
        assert_eq!(m.start_ts, 0);
        assert_eq!(m.buffered(0).len(), 32);
    }
}

#[test]
fn gone_paired_encoder_starts_unpaired() {
    let mut m = Model::new(1);
    m.paired = Some(Pair {
        alive: false,
        start_ts_set: true,
        start_ts: 1,
        shuts_down_on_read: false,
    });
    m.feed(packet(4, 4, 1));
    assert!(m.has(&Call::PairedGet));
    assert!(m.has(&Call::PairedRelease(false)));
    assert!(!m.has(&Call::PairedStartTsSet));
    assert_eq!(m.start_ts, 4 * MS);
    assert_eq!(encoded_frames(&m), [4]);
}

#[test]
fn packet_ending_at_the_video_start_waits() {
    let mut m = Model::new(1);
    m.paired = paired(true, 8 * MS);
    m.feed(packet(0, 8, 1));
    assert_eq!(m.start_ts, 0);
    assert!(m.encodes.is_empty());
    assert_eq!(m.buffered(0).len(), 32);
}

#[test]
fn packet_over_the_video_start_is_truncated_and_clears() {
    let mut m = Model::new(2);
    m.paired = paired(true, 13 * MS);
    m.input[0].extend([7u8; 8]);
    m.input[1].extend([7u8; 8]);
    m.feed(packet(10, 8, 2));
    // Clears, starts at 13 ms, pushes from the 3rd frame on.
    let clear = m
        .calls
        .iter()
        .position(|c| *c == Call::InputFree(0))
        .expect("cleared");
    let start = m
        .calls
        .iter()
        .position(|c| *c == Call::SetStartTs(13 * MS))
        .expect("started");
    assert!(clear < start);
    assert_eq!(
        m.pushes(),
        [
            Call::PushBack(Source::Packet, 0, 12, 20),
            Call::PushBack(Source::Packet, 1, 12, 20),
        ]
    );
    assert_eq!(encoded_frames(&m), [13]);
    assert_eq!(m.encodes[0].planes[1][..4], sample(13, 1));
    assert!(!m.has(&Call::TakeInput(0)));
}

#[test]
fn packet_at_the_video_start_clears_without_truncating() {
    let mut m = Model::new(1);
    m.paired = paired(true, 10 * MS);
    m.input[0].extend([7u8; 8]);
    m.feed(packet(10, 4, 1));
    assert!(m.has(&Call::InputFree(0)));
    assert_eq!(m.pushes(), [Call::PushBack(Source::Packet, 0, 0, 16)]);
    assert_eq!(encoded_frames(&m), [10]);
}

#[test]
fn video_before_the_packet_replays_the_buffer_from_the_video_start() {
    let mut m = Model::new(2);
    m.paired = paired(false, 0);
    m.first_received = false;
    m.feed(packet(10, 8, 2));
    m.feed(packet(18, 8, 2));
    assert!(m.encodes.is_empty());
    assert_eq!(m.first_raw_ts, 10 * MS);

    // The video starts at 13 ms; the next packet is after it.
    m.paired = paired(true, 13 * MS);
    m.feed(packet(26, 8, 2));
    let buffer_calls: Vec<Call> = m
        .calls
        .iter()
        .skip_while(|c| **c != Call::SetStartTs(13 * MS))
        .take_while(|c| **c != Call::PairedRelease(true))
        .cloned()
        .collect();
    let expected: Vec<Call> = std::iter::once(Call::SetStartTs(13 * MS))
        .chain((0..MAX_AV_PLANES).map(Call::TakeInput))
        .chain([
            Call::PushBack(Source::Buffer, 0, 12, 52),
            Call::PushBack(Source::Buffer, 1, 12, 52),
        ])
        .chain((0..MAX_AV_PLANES).map(Call::FreeTaken))
        .chain([
            Call::PushBack(Source::Packet, 0, 0, 32),
            Call::PushBack(Source::Packet, 1, 0, 32),
        ])
        .collect();
    assert_eq!(buffer_calls, expected);
    assert!(!m.has(&Call::InputFree(0)), "the replay does not clear");
    // 13 frames of the buffer from 13 ms, then the packet: 21 frames, five
    // sends, one frame left.
    assert_eq!(encoded_frames(&m), [13, 17, 21, 25, 29]);
    assert_eq!(m.encodes[2].planes[1][4..8], sample(22, 1));
    assert_eq!(m.cur_pts, 20);
    assert_eq!(first_frame(&m.buffered(0)), 33);
}

#[test]
fn replay_keeps_a_buffer_that_starts_after_the_video() {
    let mut m = Model::new(1);
    m.paired = paired(false, 0);
    m.first_received = false;
    m.feed(packet(10, 4, 1));
    m.paired = paired(true, 9 * MS);
    m.feed(packet(14, 4, 1));
    assert!(m.has(&Call::PushBack(Source::Buffer, 0, 0, 16)));
    assert_eq!(encoded_frames(&m), [10, 14]);
    assert_eq!(m.start_ts, 9 * MS);
}

#[test]
fn replay_offset_past_the_buffer_pushes_nothing_of_it() {
    let mut m = Model::new(1);
    m.paired = paired(false, 0);
    m.first_received = false;
    m.feed(packet(10, 4, 1));
    // The video starts at 14 ms, at the end of the 4 frames buffered.
    m.paired = paired(true, 14 * MS);
    m.feed(packet(15, 4, 1));
    assert_eq!(m.pushes(), [Call::PushBack(Source::Packet, 0, 0, 16)]);
    assert!(m.has(&Call::FreeTaken(7)));
    assert_eq!(encoded_frames(&m), [15]);
}

#[test]
fn started_audio_does_not_look_at_the_video_again() {
    let mut m = Model::new(1);
    m.start_ts = 5;
    m.paired = paired(true, 100 * MS);
    m.feed(packet(0, 4, 1));
    assert!(m.has(&Call::PairedGet));
    assert!(!m.has(&Call::PairedStartTsSet));
    assert!(m.has(&Call::PairedRelease(true)));
    assert_eq!(m.start_ts, 5);
    assert_eq!(encoded_frames(&m), [0]);
}

#[test]
fn failed_encode_ends_the_send_loop_without_a_step() {
    let mut m = Model::new(1);
    m.cur_pts = 100;
    m.encode_results = VecDeque::from([true, false]);
    m.feed(packet(0, 16, 1));
    assert_eq!(m.encodes.len(), 2);
    assert_eq!(m.cur_pts, 104);
    assert_eq!(m.encodes[1].pts, 104);
    // The failed frame is gone from the deque; two are left.
    assert_eq!(m.buffered(0).len(), 2 * FRAME_BYTES);
    assert_eq!(m.calls.last(), Some(&Call::ProfileEnd));
    assert_eq!(m.calls[m.calls.len() - 2], Call::Encode);
}

/// #7094: the paired video encoder shuts down between the `start_ts_set`
/// check and the `start_ts` read. The time read is stale, so the audio
/// does not start against it: the flag is checked again after the read,
/// and a cleared one counts as no video yet (the packet waits, buffered).
#[test]
fn a_video_shutdown_during_the_read_counts_as_no_video() {
    let mut m = Model::new(1);
    let mut pair = paired(true, 10 * MS).unwrap();
    pair.shuts_down_on_read = true;
    m.paired = Some(pair);
    m.feed(packet(10, 4, 1));
    let reads: Vec<&Call> = m
        .calls
        .iter()
        .filter(|c| matches!(c, Call::PairedStartTsSet | Call::PairedStartTs))
        .collect();
    assert_eq!(
        reads,
        [
            &Call::PairedStartTsSet,
            &Call::PairedStartTs,
            &Call::PairedStartTsSet
        ]
    );
    assert_eq!(m.start_ts, 0);
    assert!(m.encodes.is_empty());
    assert_eq!(m.buffered(0).len(), 16);
}

/// #7094: with no shutdown, the second check changes nothing: the audio
/// starts at the video's time.
#[test]
fn the_second_check_keeps_a_steady_video_start() {
    let mut m = Model::new(1);
    m.paired = paired(true, 10 * MS);
    m.feed(packet(10, 4, 1));
    let checks = m
        .calls
        .iter()
        .filter(|c| **c == Call::PairedStartTsSet)
        .count();
    assert_eq!(checks, 2);
    assert_eq!(m.start_ts, 10 * MS);
    assert_eq!(encoded_frames(&m), [10]);
}
