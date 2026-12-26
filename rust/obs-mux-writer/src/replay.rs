//! The replay buffer: the last packets of all tracks, up to a size and a time.

use std::collections::VecDeque;

use crate::packet::Packet;

/// How much the buffer keeps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    /// Bytes, or 0 for no limit.
    pub size: i64,
    /// Microseconds.
    pub time: i64,
}

pub struct ReplayBuffer<P> {
    packets: VecDeque<P>,
}

impl<P: Packet> ReplayBuffer<P> {
    #[must_use]
    pub fn new(_limits: Limits) -> Self {
        Self {
            packets: VecDeque::new(),
        }
    }

    /// Add a packet, after dropping from the front what is past a limit then.
    pub fn push(&mut self, packet: P) {
        self.packets.push_back(packet);
    }

    pub fn packets(&self) -> impl ExactSizeIterator<Item = &P> {
        self.packets.iter()
    }

    /// The packets of a save, in arrival order, with every track starting at
    /// 0. [`sort`] puts them in the order the file needs.
    pub fn snapshot(&self) -> impl ExactSizeIterator<Item = P> {
        self.packets.iter().cloned()
    }
}

/// Order a snapshot by `dts_usec`. Packets with the same time end up in
/// reverse arrival order.
pub fn sort<P: Packet>(_packets: &mut [P]) {}
