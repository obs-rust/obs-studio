//! A packet without data that counts its references.

use std::rc::Rc;

use obs_mux_writer::packet::{Kind, Packet, Times};

#[derive(Clone, Debug)]
pub struct TestPacket {
    pub kind: Kind,
    pub size: usize,
    pub timebase_den: i32,
    pub times: Times,
    /// Arrival order. Its count is the packet's references.
    pub id: Rc<u64>,
}

impl Packet for TestPacket {
    fn kind(&self) -> Kind {
        self.kind
    }
    fn size(&self) -> usize {
        self.size
    }
    fn timebase_den(&self) -> i32 {
        self.timebase_den
    }
    fn times(&self) -> Times {
        self.times
    }
    fn set_times(&mut self, times: Times) {
        self.times = times;
    }
}

pub const KEYFRAME: Kind = Kind::Video { keyframe: true };
pub const FRAME: Kind = Kind::Video { keyframe: false };

/// A packet of `size` bytes at `dts_usec`, in a timebase of microseconds.
pub fn packet(id: u64, kind: Kind, size: usize, dts_usec: i64) -> TestPacket {
    TestPacket {
        kind,
        size,
        timebase_den: 1_000_000,
        times: Times {
            pts: dts_usec,
            dts: dts_usec,
            dts_usec,
        },
        id: Rc::new(id),
    }
}

pub fn ids<'a>(packets: impl IntoIterator<Item = &'a TestPacket>) -> Vec<u64> {
    packets.into_iter().map(|packet| *packet.id).collect()
}
