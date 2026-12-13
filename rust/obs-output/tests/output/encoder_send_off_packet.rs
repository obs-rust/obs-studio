//! Tier 1 for `obs_output::encoder_send_off_packet` (#6687): the hand-off
//! of one encoded packet on a model encoder and packet. A failed encode
//! (log, full stop, nothing else), a packet not received (nothing), the
//! first packet's offset taken once, the system and paused timestamps, the
//! timing entry found and erased or the debug log, the callbacks newest
//! first under their mutex, and the frame count for video only, with the
//! exact order of every read, write and call.
use obs_output::encoder_send_off_packet::{SendOff, VIDEO, send_off};
use obs_output::interleave::PacketTime;

const AUDIO: i32 = 0;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Time {
    pts: i64,
    tag: u64,
}

impl PacketTime for Time {
    fn pts(&self) -> i64 {
        self.pts
    }
    fn set_pts(&mut self, pts: i64) {
        self.pts = pts;
    }
    fn set_pir(&mut self, pir: u64) {
        self.tag = pir;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    LogEncodeError,
    FullStop,
    FirstReceived,
    SetFirstReceived,
    Dts,
    TimebaseDen,
    OffsetUsec,
    SetOffsetUsec(i64),
    StartTs,
    SetDtsUsec(i64),
    SetSysDtsUsec(i64),
    LockPause,
    PauseTsOffset,
    UnlockPause,
    Type,
    Pts,
    TakePacketTime(usize),
    LogNoPacketTime(i64),
    LockCallbacks,
    CallbackCount,
    /// The callback's index and the timing it got (`None`: NULL).
    Send(usize, Option<Time>),
    UnlockCallbacks,
    CountEncodedFrame,
}

#[derive(Debug)]
struct Model {
    first_received: bool,
    offset_usec: i64,
    start_ts: u64,
    pause_ts_offset: u64,
    packet_type: i32,
    pts: i64,
    dts: i64,
    timebase_den: i32,
    dts_usec: i64,
    sys_dts_usec: i64,
    times: Vec<Time>,
    taken: Option<Time>,
    callbacks: usize,
    encoded_frames: u32,
    pause_locked: bool,
    callbacks_locked: bool,
    calls: Vec<Call>,
}

impl Model {
    fn video() -> Self {
        Self {
            first_received: false,
            offset_usec: 0,
            start_ts: 5_000_000_000,
            pause_ts_offset: 0,
            packet_type: VIDEO,
            pts: 3,
            dts: 3,
            timebase_den: 30,
            dts_usec: -1,
            sys_dts_usec: -1,
            times: vec![
                Time { pts: 1, tag: 10 },
                Time { pts: 3, tag: 30 },
                Time { pts: 4, tag: 40 },
            ],
            taken: None,
            callbacks: 3,
            encoded_frames: 0,
            pause_locked: false,
            callbacks_locked: false,
            calls: Vec::new(),
        }
    }
}

impl SendOff for Model {
    type Time = Time;
    fn log_encode_error(&mut self) {
        self.calls.push(Call::LogEncodeError);
    }
    fn full_stop(&mut self) {
        self.calls.push(Call::FullStop);
    }
    fn first_received(&mut self) -> bool {
        self.calls.push(Call::FirstReceived);
        self.first_received
    }
    fn set_first_received(&mut self) {
        self.calls.push(Call::SetFirstReceived);
        self.first_received = true;
    }
    fn packet_dts(&mut self) -> i64 {
        self.calls.push(Call::Dts);
        self.dts
    }
    fn packet_timebase_den(&mut self) -> i32 {
        self.calls.push(Call::TimebaseDen);
        self.timebase_den
    }
    fn offset_usec(&mut self) -> i64 {
        self.calls.push(Call::OffsetUsec);
        self.offset_usec
    }
    fn set_offset_usec(&mut self, offset_usec: i64) {
        self.calls.push(Call::SetOffsetUsec(offset_usec));
        self.offset_usec = offset_usec;
    }
    fn start_ts(&mut self) -> u64 {
        self.calls.push(Call::StartTs);
        self.start_ts
    }
    fn set_dts_usec(&mut self, dts_usec: i64) {
        self.calls.push(Call::SetDtsUsec(dts_usec));
        self.dts_usec = dts_usec;
    }
    fn set_sys_dts_usec(&mut self, sys_dts_usec: i64) {
        self.calls.push(Call::SetSysDtsUsec(sys_dts_usec));
        self.sys_dts_usec = sys_dts_usec;
    }
    fn lock_pause(&mut self) {
        assert!(!self.pause_locked);
        self.calls.push(Call::LockPause);
        self.pause_locked = true;
    }
    fn pause_ts_offset(&mut self) -> u64 {
        assert!(
            self.pause_locked,
            "pause.ts_offset read outside pause.mutex"
        );
        self.calls.push(Call::PauseTsOffset);
        self.pause_ts_offset
    }
    fn unlock_pause(&mut self) {
        assert!(self.pause_locked);
        self.calls.push(Call::UnlockPause);
        self.pause_locked = false;
    }
    fn packet_type(&mut self) -> i32 {
        self.calls.push(Call::Type);
        self.packet_type
    }
    fn packet_pts(&mut self) -> i64 {
        self.calls.push(Call::Pts);
        self.pts
    }
    fn packet_times(&self) -> &[Time] {
        &self.times
    }
    fn take_packet_time(&mut self, index: usize) {
        self.calls.push(Call::TakePacketTime(index));
        self.taken = Some(self.times.remove(index));
    }
    fn log_no_packet_time(&mut self, pts: i64) {
        self.calls.push(Call::LogNoPacketTime(pts));
    }
    fn lock_callbacks(&mut self) {
        assert!(!self.callbacks_locked);
        self.calls.push(Call::LockCallbacks);
        self.callbacks_locked = true;
    }
    fn callback_count(&mut self) -> usize {
        assert!(
            self.callbacks_locked,
            "callbacks read outside callbacks_mutex"
        );
        self.calls.push(Call::CallbackCount);
        self.callbacks
    }
    fn send(&mut self, index: usize, with_time: bool) {
        assert!(
            self.callbacks_locked,
            "callback called outside callbacks_mutex"
        );
        assert!(index < self.callbacks);
        let time = if with_time {
            Some(self.taken.clone().expect("a timing taken before"))
        } else {
            None
        };
        self.calls.push(Call::Send(index, time));
    }
    fn unlock_callbacks(&mut self) {
        assert!(self.callbacks_locked);
        self.calls.push(Call::UnlockCallbacks);
        self.callbacks_locked = false;
    }
    fn count_encoded_frame(&mut self) {
        self.calls.push(Call::CountEncodedFrame);
        self.encoded_frames += 1;
    }
}

/// The calls of a received packet from the first-received check up to the
/// pause lock released, for a first packet or a later one.
fn timestamps(first: bool, offset: i64, dts_usec: i64, sys: i64) -> Vec<Call> {
    let mut calls = vec![Call::FirstReceived];
    if first {
        calls.extend([
            Call::Dts,
            Call::TimebaseDen,
            Call::SetOffsetUsec(offset),
            Call::SetFirstReceived,
        ]);
    }
    calls.extend([
        Call::StartTs,
        Call::Dts,
        Call::TimebaseDen,
        Call::OffsetUsec,
        Call::SetDtsUsec(dts_usec),
        Call::SetSysDtsUsec(dts_usec),
        Call::LockPause,
        Call::PauseTsOffset,
        Call::SetSysDtsUsec(sys),
        Call::UnlockPause,
    ]);
    calls
}

fn callbacks(count: usize, time: Option<Time>) -> Vec<Call> {
    let mut calls = vec![Call::LockCallbacks, Call::CallbackCount];
    calls.extend((0..count).rev().map(|i| Call::Send(i, time.clone())));
    calls.push(Call::UnlockCallbacks);
    calls
}

#[test]
fn failed_encode_logs_and_stops_and_touches_nothing_else() {
    for received in [false, true] {
        let mut m = Model::video();
        send_off(&mut m, false, received);
        assert_eq!(m.calls, [Call::LogEncodeError, Call::FullStop]);
        assert_eq!(m.times.len(), 3);
        assert_eq!(m.encoded_frames, 0);
        assert!(!m.first_received);
        assert_eq!((m.dts_usec, m.sys_dts_usec), (-1, -1));
    }
}

#[test]
fn not_received_touches_nothing() {
    let mut m = Model::video();
    send_off(&mut m, true, false);
    assert!(m.calls.is_empty());
    assert_eq!(m.times.len(), 3);
    assert_eq!(m.encoded_frames, 0);
}

#[test]
fn first_video_packet_sets_the_offset_and_finds_its_timing() {
    let mut m = Model::video();
    send_off(&mut m, true, true);
    // dts 3 at 1/30: 100000 us; start 5 s; offset 100000.
    let mut want = timestamps(true, 100_000, 5_000_000, 5_000_000);
    want.extend([Call::Type, Call::Pts, Call::TakePacketTime(1)]);
    want.extend(callbacks(3, Some(Time { pts: 3, tag: 30 })));
    want.extend([Call::Type, Call::CountEncodedFrame]);
    assert_eq!(m.calls, want);
    assert_eq!(m.offset_usec, 100_000);
    assert!(m.first_received);
    assert_eq!((m.dts_usec, m.sys_dts_usec), (5_000_000, 5_000_000));
    assert_eq!(
        m.times,
        [Time { pts: 1, tag: 10 }, Time { pts: 4, tag: 40 }],
        "the entry found is erased"
    );
    assert_eq!(m.encoded_frames, 1);
}

#[test]
fn later_packet_keeps_the_offset() {
    let mut m = Model::video();
    m.first_received = true;
    m.offset_usec = 40_000;
    m.dts = 9;
    m.pts = 4;
    send_off(&mut m, true, true);
    // dts 9 at 1/30: 300000 us; 5 s + 300000 - 40000.
    let mut want = timestamps(false, 0, 5_260_000, 5_260_000);
    want.extend([Call::Type, Call::Pts, Call::TakePacketTime(2)]);
    want.extend(callbacks(3, Some(Time { pts: 4, tag: 40 })));
    want.extend([Call::Type, Call::CountEncodedFrame]);
    assert_eq!(m.calls, want);
    assert_eq!(m.offset_usec, 40_000);
}

#[test]
fn pause_offset_applies_to_sys_dts_only() {
    let mut m = Model::video();
    m.pause_ts_offset = 2_500_000_000;
    send_off(&mut m, true, true);
    assert_eq!(m.dts_usec, 5_000_000);
    assert_eq!(m.sys_dts_usec, 7_500_000);
}

#[test]
fn newest_timing_entry_with_the_pts_is_taken() {
    let mut m = Model::video();
    m.times = vec![
        Time { pts: 3, tag: 1 },
        Time { pts: 3, tag: 2 },
        Time { pts: 5, tag: 3 },
    ];
    send_off(&mut m, true, true);
    assert!(m.calls.contains(&Call::TakePacketTime(1)));
    assert!(
        m.calls
            .contains(&Call::Send(0, Some(Time { pts: 3, tag: 2 })))
    );
    assert_eq!(m.times, [Time { pts: 3, tag: 1 }, Time { pts: 5, tag: 3 }]);
}

#[test]
fn video_packet_without_timing_logs_and_sends_null() {
    for times in [vec![], vec![Time { pts: 7, tag: 1 }]] {
        let mut m = Model::video();
        m.times = times.clone();
        send_off(&mut m, true, true);
        let mut want = timestamps(true, 100_000, 5_000_000, 5_000_000);
        want.extend([Call::Type, Call::Pts, Call::LogNoPacketTime(3)]);
        want.extend(callbacks(3, None));
        want.extend([Call::Type, Call::CountEncodedFrame]);
        assert_eq!(m.calls, want);
        assert_eq!(m.times, times);
        assert_eq!(m.encoded_frames, 1);
    }
}

#[test]
fn audio_packet_skips_the_timing_and_the_frame_count() {
    for packet_type in [AUDIO, 2, -1] {
        let mut m = Model::video();
        m.packet_type = packet_type;
        send_off(&mut m, true, true);
        let mut want = timestamps(true, 100_000, 5_000_000, 5_000_000);
        want.push(Call::Type);
        want.extend(callbacks(3, None));
        want.push(Call::Type);
        assert_eq!(m.calls, want);
        assert_eq!(m.times.len(), 3);
        assert_eq!(m.encoded_frames, 0);
    }
}

#[test]
fn no_callbacks_still_locks_and_counts() {
    let mut m = Model::video();
    m.callbacks = 0;
    send_off(&mut m, true, true);
    let tail: Vec<Call> = m.calls[m.calls.len() - 5..].to_vec();
    assert_eq!(
        tail,
        [
            Call::LockCallbacks,
            Call::CallbackCount,
            Call::UnlockCallbacks,
            Call::Type,
            Call::CountEncodedFrame
        ]
    );
    assert_eq!(m.encoded_frames, 1);
}

#[test]
fn negative_dts_and_wrapping_timestamps() {
    let mut m = Model::video();
    m.dts = -2;
    m.timebase_den = 1000;
    m.start_ts = u64::MAX;
    m.pause_ts_offset = u64::MAX;
    send_off(&mut m, true, true);
    // offset -2000; system: start/1000 + (-2000) - (-2000).
    let start = i64::try_from(u64::MAX / 1000).expect("fits");
    assert_eq!(m.offset_usec, -2000);
    assert_eq!(m.dts_usec, start);
    let paused = start
        .cast_unsigned()
        .wrapping_add(u64::MAX / 1000)
        .cast_signed();
    assert_eq!(m.sys_dts_usec, paused);
}
