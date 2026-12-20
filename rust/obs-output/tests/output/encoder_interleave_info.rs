//! Tier 1: `obs_output::encoder_interleave_info`, the safe core of
//! `obs_encoder_interleave_info()`.
//!
//! The `characterization_*` cases port the C contract onto a fake host:
//! each of the four fields (`timebase_num`, `timebase_den`, `framesize`,
//! `encoder_group`) passes through unchanged, over the full `u32` and
//! `usize` ranges and for a NULL (0) or any non-NULL group; the query reads
//! the given encoder once per field, in the original's initializer order,
//! and nothing else.
//!
//! The `edge_*` cases are new: the exact read sequence for either encoder,
//! and a proptest over any four values and either encoder.

use std::cell::RefCell;

use obs_output::encoder_interleave_info::{Host, Info, encoder_interleave_info};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    TimebaseNum(usize),
    TimebaseDen(usize),
    Framesize(usize),
    Group(usize),
}

/// The four fields of one fake encoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Encoder {
    timebase_num: u32,
    timebase_den: u32,
    framesize: usize,
    group: usize,
}

/// Two encoders the fake host knows by handle (0 and 1), and every read.
struct FakeHost {
    encoders: [Encoder; 2],
    reads: RefCell<Vec<Event>>,
}

impl FakeHost {
    fn new(first: Encoder, second: Encoder) -> Self {
        Self {
            encoders: [first, second],
            reads: RefCell::new(Vec::new()),
        }
    }

    /// The query, with its reads checked: exactly the four fields of the
    /// given encoder, once each, in the original's initializer order.
    fn query(&self, encoder: usize) -> Info {
        self.reads.borrow_mut().clear();
        let info = encoder_interleave_info(self, encoder);
        assert_eq!(
            *self.reads.borrow(),
            [
                Event::TimebaseNum(encoder),
                Event::TimebaseDen(encoder),
                Event::Framesize(encoder),
                Event::Group(encoder),
            ]
        );
        info
    }
}

impl Host for FakeHost {
    fn timebase_num(&self, encoder: usize) -> u32 {
        self.reads.borrow_mut().push(Event::TimebaseNum(encoder));
        self.encoders[encoder].timebase_num
    }

    fn timebase_den(&self, encoder: usize) -> u32 {
        self.reads.borrow_mut().push(Event::TimebaseDen(encoder));
        self.encoders[encoder].timebase_den
    }

    fn framesize(&self, encoder: usize) -> usize {
        self.reads.borrow_mut().push(Event::Framesize(encoder));
        self.encoders[encoder].framesize
    }

    fn group(&self, encoder: usize) -> usize {
        self.reads.borrow_mut().push(Event::Group(encoder));
        self.encoders[encoder].group
    }
}

#[test]
fn characterization_each_field_passes_through() {
    let first = Encoder {
        timebase_num: 1,
        timebase_den: 30,
        framesize: 0,
        group: 0,
    };
    let second = Encoder {
        timebase_num: 1001,
        timebase_den: 48_000,
        framesize: 1024,
        group: 0x1234_5678,
    };
    let host = FakeHost::new(first, second);
    assert_eq!(
        host.query(0),
        Info {
            timebase_num: 1,
            timebase_den: 30,
            framesize: 0,
            group: 0,
        }
    );
    assert_eq!(
        host.query(1),
        Info {
            timebase_num: 1001,
            timebase_den: 48_000,
            framesize: 1024,
            group: 0x1234_5678,
        }
    );
    assert_eq!(host.encoders, [first, second], "the encoders are unchanged");
}

#[test]
fn characterization_null_group_stays_null() {
    let host = FakeHost::new(
        Encoder {
            timebase_num: 1,
            timebase_den: 1,
            framesize: 1,
            group: 0,
        },
        Encoder {
            timebase_num: 2,
            timebase_den: 2,
            framesize: 2,
            group: usize::MAX,
        },
    );
    assert_eq!(host.query(0).group, 0, "a NULL group stays NULL");
    assert_eq!(
        host.query(1).group,
        usize::MAX,
        "a group address passes through"
    );
}

#[test]
fn characterization_extremes() {
    for num in [0, 1, u32::MAX - 1, u32::MAX] {
        for den in [0, 1, u32::MAX - 1, u32::MAX] {
            for framesize in [0, 1, usize::MAX - 1, usize::MAX] {
                for group in [0, 1, usize::MAX - 1, usize::MAX] {
                    let first = Encoder {
                        timebase_num: num,
                        timebase_den: den,
                        framesize,
                        group,
                    };
                    let second = Encoder {
                        timebase_num: !num,
                        timebase_den: !den,
                        framesize: !framesize,
                        group: !group,
                    };
                    let host = FakeHost::new(first, second);
                    assert_eq!(
                        host.query(0),
                        Info {
                            timebase_num: num,
                            timebase_den: den,
                            framesize,
                            group,
                        }
                    );
                    assert_eq!(
                        host.query(1),
                        Info {
                            timebase_num: !num,
                            timebase_den: !den,
                            framesize: !framesize,
                            group: !group,
                        }
                    );
                }
            }
        }
    }
}

#[test]
fn edge_reads_the_given_encoder_once_in_order() {
    let host = FakeHost::new(
        Encoder {
            timebase_num: 7,
            timebase_den: 8,
            framesize: 9,
            group: 10,
        },
        Encoder {
            timebase_num: 11,
            timebase_den: 12,
            framesize: 13,
            group: 14,
        },
    );
    for encoder in 0..2 {
        let e = host.encoders[encoder];
        assert_eq!(
            host.query(encoder),
            Info {
                timebase_num: e.timebase_num,
                timebase_den: e.timebase_den,
                framesize: e.framesize,
                group: e.group,
            }
        );
        assert_eq!(
            *host.reads.borrow(),
            [
                Event::TimebaseNum(encoder),
                Event::TimebaseDen(encoder),
                Event::Framesize(encoder),
                Event::Group(encoder),
            ]
        );
    }
}

proptest! {
    #[test]
    fn edge_any_values_and_either_encoder(
        num in any::<u32>(),
        den in any::<u32>(),
        framesize in any::<usize>(),
        group in any::<usize>(),
        other in any::<u32>(),
        encoder in 0usize..2,
    ) {
        let first = Encoder {
            timebase_num: num,
            timebase_den: den,
            framesize,
            group,
        };
        let second = Encoder {
            timebase_num: other,
            timebase_den: !other,
            framesize: !framesize,
            group: !group,
        };
        let host = FakeHost::new(first, second);
        let expected = if encoder == 0 { first } else { second };
        prop_assert_eq!(
            host.query(encoder),
            Info {
                timebase_num: expected.timebase_num,
                timebase_den: expected.timebase_den,
                framesize: expected.framesize,
                group: expected.group,
            }
        );
        prop_assert_eq!(host.encoders, [first, second]);
    }
}
