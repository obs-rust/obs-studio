//! Tier 3: the replay buffer against the original C bookkeeping
//! (`obs-c-oracle/legacy/obs-ffmpeg-replay-buffer.inc`).
//!
//! One intentional difference (#8028): the group that a new packet needs stays,
//! whatever the limits are. The C drops it too, and then never returns if the
//! packet alone is past a limit, or else has a buffer that starts in the middle
//! of a group. The oracle leaves the endless loop and reports it, so these
//! inputs are compared too.
//!
//! The inputs leave out what is undefined in C and never comes from libobs: a
//! timebase of 0, times that overflow, and an audio track above the last.

use std::rc::Rc;

use obs_c_oracle::parity::cases;
use obs_mux_writer::packet::{Kind, MAX_AUDIO_TRACKS, Times};
use obs_mux_writer::replay::{Limits, ReplayBuffer, sort};
use proptest::prelude::*;

use super::stand_in::TestPacket;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct OraclePacket {
    pts: i64,
    dts: i64,
    dts_usec: i64,
    size: u64,
    id: u64,
    track: u32,
    timebase_den: i32,
    video: bool,
    keyframe: bool,
}

impl From<&TestPacket> for OraclePacket {
    fn from(packet: &TestPacket) -> Self {
        let (track, video, keyframe) = match packet.kind {
            Kind::Video { keyframe } => (0, true, keyframe),
            Kind::Audio { track } => (u32::try_from(track).unwrap(), false, false),
        };
        Self {
            pts: packet.times.pts,
            dts: packet.times.dts,
            dts_usec: packet.times.dts_usec,
            size: packet.size as u64,
            id: *packet.id,
            track,
            timebase_den: packet.timebase_den,
            video,
            keyframe,
        }
    }
}

#[repr(C)]
struct Muxer {
    _opaque: [u8; 0],
}

unsafe extern "C" {
    fn oracle_replay_new(max_size: i64, max_time: i64) -> *mut Muxer;
    fn oracle_replay_push(muxer: *mut Muxer, packet: *const OraclePacket) -> bool;
    fn oracle_replay_count(muxer: *const Muxer) -> usize;
    fn oracle_replay_buffered(muxer: *mut Muxer, index: usize, out: *mut OraclePacket);
    fn oracle_replay_save(muxer: *mut Muxer, sort: bool, out: *mut OraclePacket) -> usize;
    fn oracle_replay_free(muxer: *mut Muxer) -> i64;
}

/// The original replay buffer.
struct Original(*mut Muxer);

impl Original {
    fn new(limits: Limits) -> Self {
        // SAFETY: takes two numbers.
        Self(unsafe { oracle_replay_new(limits.size, limits.time) })
    }

    /// False where the C would never return.
    fn push(&mut self, packet: &OraclePacket) -> bool {
        // SAFETY: the muxer is alive, and the C copies the packet.
        unsafe { oracle_replay_push(self.0, packet) }
    }

    fn len(&self) -> usize {
        // SAFETY: the muxer is alive.
        unsafe { oracle_replay_count(self.0) }
    }

    fn packets(&mut self) -> Vec<OraclePacket> {
        (0..self.len())
            .map(|index| {
                let mut packet = OraclePacket::default();
                // SAFETY: `index` is below the count.
                unsafe { oracle_replay_buffered(self.0, index, &raw mut packet) };
                packet
            })
            .collect()
    }

    fn save(&mut self, sort: bool) -> Vec<OraclePacket> {
        let mut packets = vec![OraclePacket::default(); self.len()];
        // SAFETY: there is room for every packet of the buffer.
        let count = unsafe { oracle_replay_save(self.0, sort, packets.as_mut_ptr()) };
        assert_eq!(count, packets.len());
        packets
    }

    /// The references that are left.
    fn free(self) -> i64 {
        // SAFETY: the muxer is alive, and this is its end.
        unsafe { oracle_replay_free(self.0) }
    }
}

fn plain<'a>(packets: impl IntoIterator<Item = &'a TestPacket>) -> Vec<OraclePacket> {
    packets.into_iter().map(OraclePacket::from).collect()
}

#[derive(Clone, Debug)]
struct Arrival {
    packet: TestPacket,
    save: bool,
}

/// A recording: mostly steady times, with a few steps back, ties and jumps.
fn arrivals() -> impl Strategy<Value = Vec<Arrival>> {
    let kind = prop_oneof![
        2 => Just(Kind::Video { keyframe: true }),
        4 => Just(Kind::Video { keyframe: false }),
        5 => (0..MAX_AUDIO_TRACKS).prop_map(|track| Kind::Audio { track }),
    ];
    let step = prop_oneof![
        6 => 0..2_000_i64,
        2 => Just(0_i64),
        1 => -1_500..0_i64,
        1 => 0..60_000_i64,
    ];
    let size = prop_oneof![9 => 0..60_usize, 1 => 0..1_500_usize];
    let timebase = prop::sample::select(vec![1, 30, 60_000, 48_000, 1_000_000]);
    let packet = (
        kind,
        step,
        size,
        timebase,
        -9_000..90_000_i64,
        -90..90_i64,
        0..20_u8,
    );
    (-10_000..40_000_i64, prop::collection::vec(packet, 0..160)).prop_map(|(mut now, packets)| {
        (0..)
            .zip(packets)
            .map(|(id, (kind, step, size, timebase_den, dts, delay, save))| {
                now += step;
                Arrival {
                    packet: TestPacket {
                        kind,
                        size,
                        timebase_den,
                        times: Times {
                            pts: dts + delay,
                            dts,
                            dts_usec: now,
                        },
                        id: Rc::new(id),
                    },
                    save: save == 0,
                }
            })
            .collect()
    })
}

fn limits() -> impl Strategy<Value = Limits> {
    (
        prop_oneof![1 => Just(0_i64), 3 => 1..1_200_i64],
        prop_oneof![1 => 0..60_000_i64, 1 => Just(1_i64 << 40)],
    )
        .prop_map(|(size, time)| Limits { size, time })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases(2_000)))]

    #[test]
    fn a_recording_matches_the_original(limits in limits(), arrivals in arrivals()) {
        let mut buffer = ReplayBuffer::new(limits);
        let mut original = Original::new(limits);
        for Arrival { packet, save } in &arrivals {
            let before = plain(buffer.packets());
            let returns = original.push(&packet.into());
            buffer.push(packet.clone());
            let new = OraclePacket::from(packet);
            if !new.keyframe && !before.is_empty() && original.len() == 1 {
                // The intentional difference: the newest group stays.
                let group = before.iter().rposition(|packet| packet.keyframe);
                let mut expected = before[group.unwrap()..].to_vec();
                expected.push(new);
                prop_assert_eq!(plain(buffer.packets()), expected);
                buffer = ReplayBuffer::new(limits);
                prop_assert_eq!(original.free(), 0);
                original = Original::new(limits);
                continue;
            }
            prop_assert_eq!(plain(buffer.packets()), original.packets());
            prop_assert!(returns || buffer.packets().len() == 1);
            if *save {
                let mut saved: Vec<_> = buffer.snapshot().collect();
                prop_assert_eq!(plain(&saved), original.save(false));
                sort(&mut saved);
                prop_assert_eq!(plain(&saved), original.save(true));
            }
        }
        drop(buffer);
        prop_assert_eq!(original.free(), 0);
        for Arrival { packet, .. } in &arrivals {
            prop_assert_eq!(Rc::strong_count(&packet.id), 1);
        }
    }

    /// libobs starts every video track with a keyframe. Then the buffer never
    /// starts in the middle of a group, so a save can be decoded from its first
    /// frame.
    #[test]
    fn a_save_starts_with_a_keyframe(limits in limits(), arrivals in arrivals()) {
        let mut buffer = ReplayBuffer::new(limits);
        let is_video = |arrival: &Arrival| matches!(arrival.packet.kind, Kind::Video { .. });
        let mut started = false;
        for arrival in arrivals {
            started |= arrival.packet.kind == Kind::Video { keyframe: true };
            if is_video(&arrival) && !started {
                continue;
            }
            buffer.push(arrival.packet);
            let mut video = buffer.packets().filter_map(|packet| match packet.kind {
                Kind::Video { keyframe } => Some(keyframe),
                Kind::Audio { .. } => None,
            });
            prop_assert_eq!(video.next().unwrap_or(true), true);
        }
    }
}

/// The property test reaches the endless loop of the C, for both limits.
#[test]
fn the_original_never_returns_for_a_packet_past_a_limit_on_its_own() {
    let packet = |id: u64, size: u64, dts_usec: i64| OraclePacket {
        dts_usec,
        size,
        id,
        timebase_den: 30,
        video: true,
        keyframe: true,
        ..OraclePacket::default()
    };
    for (limits, last) in [
        (
            Limits {
                size: 100,
                time: i64::MAX,
            },
            packet(3, 101, 3),
        ),
        (Limits { size: 0, time: 100 }, packet(3, 1, 1_000)),
    ] {
        let mut original = Original::new(limits);
        for id in 0..3 {
            assert!(original.push(&packet(id, 1, i64::try_from(id).unwrap())));
        }
        assert!(!original.push(&last), "{limits:?}");
        assert_eq!(original.packets(), [last]);
        assert_eq!(original.free(), 0);
    }
}
