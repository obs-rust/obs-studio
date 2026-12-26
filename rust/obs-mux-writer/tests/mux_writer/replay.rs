//! Tier 1 for the replay buffer. The sort cases mirror
//! `test_replay_buffer_sort.c` and `test_replay_buffer_sort_ordered.c`.

use std::rc::Rc;
use std::time::{Duration, Instant};

use obs_mux_writer::packet::{Kind, Times};
use obs_mux_writer::replay::{Limits, ReplayBuffer, sort};

use super::stand_in::{FRAME, KEYFRAME, TestPacket, ids, packet};

const SECOND: i64 = 1_000_000;
const NO_LIMIT: Limits = Limits {
    size: 0,
    time: i64::MAX,
};

fn audio(track: usize) -> Kind {
    Kind::Audio { track }
}

fn buffered(limits: Limits, packets: &[TestPacket]) -> ReplayBuffer<TestPacket> {
    let mut buffer = ReplayBuffer::new(limits);
    for packet in packets {
        buffer.push(packet.clone());
    }
    buffer
}

/// `count` groups of a keyframe and a frame, one packet per second.
fn groups(count: u64, size: usize) -> Vec<TestPacket> {
    (0..count * 2)
        .map(|id| {
            let kind = if id % 2 == 0 { KEYFRAME } else { FRAME };
            packet(id, kind, size, i64::try_from(id).unwrap() * SECOND)
        })
        .collect()
}

#[test]
fn the_size_limit_drops_whole_groups_from_the_front() {
    let limits = Limits {
        size: 70,
        time: i64::MAX,
    };
    // Packet 7 would make 80 bytes.
    let buffer = buffered(limits, &groups(4, 10));
    assert_eq!(ids(buffer.packets()), [2, 3, 4, 5, 6, 7]);
}

#[test]
fn the_size_limit_itself_still_fits() {
    let limits = Limits {
        size: 80,
        time: i64::MAX,
    };
    let buffer = buffered(limits, &groups(4, 10));
    assert_eq!(buffer.packets().len(), 8);
}

#[test]
fn the_time_limit_drops_whole_groups_from_the_front() {
    let limits = Limits {
        size: 0,
        time: 5 * SECOND,
    };
    // Packet 6 is 6 s after packet 0.
    let buffer = buffered(limits, &groups(4, 10)[..7]);
    assert_eq!(ids(buffer.packets()), [2, 3, 4, 5, 6]);
    let buffer = buffered(limits, &groups(4, 10)[..6]);
    assert_eq!(buffer.packets().len(), 6);
}

#[test]
fn two_groups_stay_whatever_the_limits_are() {
    let limits = Limits { size: 1, time: 1 };
    let buffer = buffered(limits, &groups(2, 10));
    assert_eq!(buffer.packets().len(), 4);
}

/// Packets before the first keyframe go one by one, not with the group behind
/// them.
#[test]
fn packets_before_the_first_keyframe_go_first() {
    let mut packets = vec![packet(100, audio(0), 10, -2), packet(101, audio(1), 10, -1)];
    packets.extend(groups(3, 10));
    let limits = Limits {
        size: 70,
        time: i64::MAX,
    };
    let buffer = buffered(limits, &packets);
    assert_eq!(ids(buffer.packets()), [101, 0, 1, 2, 3, 4, 5]);
}

/// The limits of the cases below, and a packet past each on its own (#8028).
/// The C never returned from here.
fn past_a_limit(kind: Kind) -> [(Limits, TestPacket); 2] {
    let size = Limits {
        size: 100,
        time: i64::MAX,
    };
    let time = Limits {
        size: 0,
        time: 10 * SECOND,
    };
    [
        (size, packet(6, kind, 101, 6 * SECOND)),
        (time, packet(6, kind, 10, 60 * SECOND)),
    ]
}

#[test]
fn a_keyframe_past_a_limit_on_its_own_replaces_everything() {
    for (limits, packet) in past_a_limit(KEYFRAME) {
        let mut buffer = buffered(limits, &groups(3, 10));
        buffer.push(packet);
        assert_eq!(ids(buffer.packets()), [6]);
    }
}

/// Without its group the packet could not be decoded, and a save would start
/// in the middle of a group.
#[test]
fn a_packet_past_a_limit_on_its_own_keeps_its_group() {
    for kind in [FRAME, audio(0)] {
        for (limits, first) in past_a_limit(kind) {
            let mut buffer = buffered(limits, &groups(3, 10));
            buffer.push(first);
            assert_eq!(ids(buffer.packets()), [4, 5, 6]);
            // The group goes once two more are there, as any other.
            for (id, second) in (7..).zip(61..63) {
                buffer.push(packet(id, KEYFRAME, 10, second * SECOND));
            }
            assert_eq!(buffer.packets().len(), 5);
            buffer.push(packet(9, FRAME, 10, 75 * SECOND));
            assert_eq!(
                ids(buffer.packets())[0],
                if limits.size == 0 { 8 } else { 7 }
            );
        }
    }
}

#[test]
fn dropped_packets_are_released_once() {
    let limits = Limits {
        size: 40,
        time: i64::MAX,
    };
    let packets = groups(5, 10);
    let buffer = buffered(limits, &packets);
    let kept = ids(buffer.packets());
    assert_eq!(kept, [6, 7, 8, 9]);
    for packet in &packets {
        let references = 1 + usize::from(kept.contains(&packet.id));
        assert_eq!(Rc::strong_count(&packet.id), references);
    }
    drop(buffer);
    assert!(packets.iter().all(|p| Rc::strong_count(&p.id) == 1));
}

fn at(id: u64, kind: Kind, timebase_den: i32, pts: i64, dts: i64, dts_usec: i64) -> TestPacket {
    TestPacket {
        timebase_den,
        times: Times { pts, dts, dts_usec },
        ..packet(id, kind, 1, 0)
    }
}

/// The video starts at the first video packet's `pts`, so its `dts` may be
/// negative. Each audio track starts at its own first `dts`.
#[test]
fn every_track_of_a_save_starts_at_zero() {
    let packets = [
        at(0, audio(1), 48_000, 96_100, 96_000, 2_000_000),
        at(1, KEYFRAME, 30, 62, 60, 2_000_000),
        at(2, audio(0), 48_000, 97_024, 97_024, 2_021_333),
        at(3, FRAME, 30, 61, 61, 2_033_333),
        at(4, audio(1), 48_000, 97_124, 97_024, 2_021_333),
        at(5, audio(0), 48_000, 98_048, 98_048, 2_042_666),
    ];
    let buffer = buffered(NO_LIMIT, &packets);
    let saved: Vec<Times> = buffer.snapshot().map(|packet| packet.times).collect();
    let times = |pts, dts, dts_usec| Times { pts, dts, dts_usec };
    assert_eq!(
        saved,
        [
            times(100, 0, 0),
            times(0, -2, -66_666),
            times(0, 0, 0),
            times(-1, -1, -33_333),
            times(1_124, 1_024, 21_333),
            times(1_024, 1_024, 21_333),
        ]
    );
    // The buffer keeps its own times for the next save.
    let kept: Vec<Times> = buffer.packets().map(|packet| packet.times).collect();
    assert_eq!(kept, packets.each_ref().map(|packet| packet.times));
}

#[test]
fn a_save_shares_the_packets() {
    let packets = groups(2, 10);
    let buffer = buffered(NO_LIMIT, &packets);
    let saved: Vec<_> = buffer.snapshot().collect();
    assert!(packets.iter().all(|p| Rc::strong_count(&p.id) == 3));
    drop(buffer);
    assert!(packets.iter().all(|p| Rc::strong_count(&p.id) == 2));
    assert_eq!(ids(&saved), [0, 1, 2, 3]);
    drop(saved);
    assert!(packets.iter().all(|p| Rc::strong_count(&p.id) == 1));
}

/// The order that an insertion sort per packet gives.
fn inserted(packets: &[TestPacket]) -> Vec<u64> {
    let mut sorted: Vec<&TestPacket> = Vec::new();
    for packet in packets {
        let earlier = |other: &&TestPacket| other.times.dts_usec < packet.times.dts_usec;
        let at = sorted.iter().rposition(earlier).map_or(0, |at| at + 1);
        sorted.insert(at, packet);
    }
    ids(sorted)
}

fn sorts_as_inserted(mut packets: Vec<TestPacket>) -> Vec<u64> {
    let expected = inserted(&packets);
    sort(&mut packets);
    assert_eq!(ids(&packets), expected);
    expected
}

fn at_times(times: impl IntoIterator<Item = i64>) -> Vec<TestPacket> {
    let packets = (0..).zip(times);
    packets
        .map(|(id, dts_usec)| packet(id, audio(0), 1, dts_usec))
        .collect()
}

#[test]
fn sort_matches_insertion_order() {
    let mut seed = 12345_u32;
    sorts_as_inserted(at_times((0..3000_i64).map(|i| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        i / 3 + i64::from((seed >> 16) % 7) - 3
    })));
}

#[test]
fn sort_is_quick_for_a_large_buffer() {
    let count = 400_000_i64;
    // The worst case for insertion.
    let mut packets = at_times((1..=count).rev());
    let start = Instant::now();
    sort(&mut packets);
    assert!(start.elapsed() < Duration::from_secs(3));
    assert!((1..).zip(&packets).all(|(at, p)| p.times.dts_usec == at));
}

#[test]
fn sort_takes_no_packet_and_one() {
    sort::<TestPacket>(&mut []);
    assert_eq!(sorts_as_inserted(at_times([5])), [0]);
}

#[test]
fn sort_reverses_runs_of_equal_times() {
    let sorted = sorts_as_inserted(at_times([0, 0, 0, 1, 2, 2, 3, 3, 3, 3, 4]));
    assert_eq!(sorted, [2, 1, 0, 3, 5, 4, 9, 8, 7, 6, 10]);
    assert_eq!(sorts_as_inserted(at_times([7; 5])), [4, 3, 2, 1, 0]);
    assert_eq!(sorts_as_inserted(at_times(0..5)), [0, 1, 2, 3, 4]);
}

/// Runs of three, and each packet in turn with every other time.
#[test]
fn sort_finds_one_packet_out_of_order() {
    for moved in 0..24 {
        for to in -1..=9 {
            let mut times: Vec<i64> = (0..24).map(|i| i / 3 * 2).collect();
            times[moved] = to;
            sorts_as_inserted(at_times(times));
        }
    }
}
