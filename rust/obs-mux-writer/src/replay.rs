//! The replay buffer: the last packets of all tracks, up to a size and a time.

use std::collections::VecDeque;

use crate::packet::{Kind, MAX_AUDIO_TRACKS, Packet, Times};

/// A file needs at least one whole group of pictures, and the last group is
/// not complete, so this many groups stay whatever the limits are.
const GROUPS_KEPT: usize = 2;

/// How much the buffer keeps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    /// Bytes, or 0 for no limit.
    pub size: i64,
    /// Microseconds.
    pub time: i64,
}

pub struct ReplayBuffer<P> {
    limits: Limits,
    packets: VecDeque<P>,
    /// Bytes in `packets`.
    size: i64,
    /// Keyframes in `packets`.
    keyframes: usize,
}

impl<P: Packet> ReplayBuffer<P> {
    #[must_use]
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            packets: VecDeque::new(),
            size: 0,
            keyframes: 0,
        }
    }

    /// Add a packet, after dropping from the front what is past a limit then.
    ///
    /// Whole groups are dropped, and never the one that the packet belongs to,
    /// so the video always starts with a keyframe. The C dropped that one too if
    /// the packet alone was past a limit, and then went on for ever (#8028).
    pub fn push(&mut self, packet: P) {
        let Limits { size, time } = self.limits;
        if size != 0 {
            self.drop_while(&packet, |buffer, _| {
                buffer.size.saturating_add(bytes(&packet)) > size
            });
        }
        let now = packet.times().dts_usec;
        self.drop_while(&packet, |_, first| {
            now.saturating_sub(first.times().dts_usec) > time
        });

        self.size = self.size.saturating_add(bytes(&packet));
        self.keyframes += usize::from(is_keyframe(&packet));
        self.packets.push_back(packet);
    }

    pub fn packets(&self) -> impl ExactSizeIterator<Item = &P> {
        self.packets.iter()
    }

    /// The packets of a save, in arrival order, with every track starting at
    /// 0. [`sort`] puts them in the order the file needs.
    pub fn snapshot(&self) -> impl ExactSizeIterator<Item = P> {
        let mut video = None;
        let mut audio = [None; MAX_AUDIO_TRACKS];
        self.packets.iter().map(move |packet| {
            let times = packet.times();
            let start = match packet.kind() {
                Kind::Video { .. } => *video.get_or_insert_with(|| video_start(packet)),
                // The video's `pts` may be ahead of its `dts`, audio's is not.
                Kind::Audio { track } => match audio.get_mut(track) {
                    Some(start) => *start.get_or_insert(Times {
                        pts: times.dts,
                        ..times
                    }),
                    None => return packet.clone(),
                },
            };
            let mut packet = packet.clone();
            packet.set_times(Times {
                pts: times.pts.wrapping_sub(start.pts),
                dts: times.dts.wrapping_sub(start.dts),
                dts_usec: times.dts_usec.wrapping_sub(start.dts_usec),
            });
            packet
        })
    }

    /// Drop groups while `past` holds for the buffer and its first packet. The
    /// group that the `new` packet needs stays.
    fn drop_while(&mut self, new: &P, past: impl Fn(&Self, &P) -> bool) {
        if self.keyframes <= GROUPS_KEPT {
            return;
        }
        let needed = usize::from(!is_keyframe(new));
        while self.packets.front().is_some_and(|first| past(self, first))
            && (self.keyframes > needed || !self.packets.front().is_some_and(is_keyframe))
        {
            self.drop_group();
        }
    }

    /// Drop a keyframe with everything up to the next one, or one packet that
    /// came before the first keyframe.
    fn drop_group(&mut self) {
        if self.drop_first() {
            while self
                .packets
                .front()
                .is_some_and(|first| !is_keyframe(first))
            {
                self.drop_first();
            }
        }
    }

    /// True for a keyframe.
    fn drop_first(&mut self) -> bool {
        let Some(packet) = self.packets.pop_front() else {
            return false;
        };
        self.size = self.size.saturating_sub(bytes(&packet));
        let keyframe = is_keyframe(&packet);
        self.keyframes -= usize::from(keyframe);
        keyframe
    }
}

fn is_keyframe(packet: &impl Packet) -> bool {
    packet.kind() == Kind::Video { keyframe: true }
}

fn bytes(packet: &impl Packet) -> i64 {
    i64::try_from(packet.size()).unwrap_or(i64::MAX)
}

/// The video starts at the first packet's `pts`, all its times.
fn video_start(packet: &impl Packet) -> Times {
    let start = packet.times().pts;
    let den = i64::from(packet.timebase_den());
    Times {
        pts: start,
        dts: start,
        dts_usec: start.wrapping_mul(1_000_000).checked_div(den).unwrap_or(0),
    }
}

/// Order a snapshot by `dts_usec`. Packets with the same time end up in
/// reverse arrival order.
///
/// The outputs' packets are almost always in order already, and then this
/// needs no memory (#6672).
pub fn sort<P: Packet>(packets: &mut [P]) {
    let time = |packet: &P| packet.times().dts_usec;
    if packets.is_sorted_by_key(time) {
        for run in packets.chunk_by_mut(|a, b| time(a) == time(b)) {
            run.reverse();
        }
    } else {
        packets.reverse();
        packets.sort_by_key(time);
    }
}
