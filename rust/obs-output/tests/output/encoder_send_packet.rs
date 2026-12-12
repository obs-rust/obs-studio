//! Tier 1 for `obs_output::encoder_send_packet` (#6680): the delivery of one
//! encoded packet to one encoder callback on a model encoder, callback and
//! packet. The audio route, the video route after the first packet, the
//! wait for the first keyframe, every `get_sei_data()` outcome, the copy
//! with the SEI in front, the `sent_first_packet` mark and the profiler
//! scope around every path, with the exact order of every read and call.
use obs_output::encoder_send_packet::{Delivery, SeiReply, send_packet};

const AUDIO: i32 = 0;
const VIDEO: i32 = 1;

/// The plugin's `get_sei_data()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plugin {
    /// No `get_sei_data`.
    None,
    /// Returns `got`, leaves `sei` (an index into [`SEIS`], `None`: NULL)
    /// and `size`.
    Gives {
        got: bool,
        sei: Option<usize>,
        size: usize,
    },
}

const SEIS: [&[u8]; 2] = [b"\x00\x00\x01\x06SEI!", b"\x06"];

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    ProfileStart,
    ProfileEnd,
    Type,
    SentFirst,
    SetSentFirst,
    Keyframe,
    HasGetSei,
    GetSei,
    SeiBytes(usize, usize),
    PacketBytes,
    NewPacket,
    NewPacketWithData(Vec<u8>),
}

#[derive(Debug)]
struct Model {
    encoder_type: i32,
    sent_first: bool,
    keyframe: bool,
    plugin: Plugin,
    data: Vec<u8>,
    calls: Vec<Call>,
    /// `sei_bytes` and `packet_bytes` take `&self`; their calls land here.
    reads: core::cell::RefCell<Vec<Call>>,
}

impl Model {
    fn new(encoder_type: i32, sent_first: bool, keyframe: bool, plugin: Plugin) -> Self {
        Self {
            encoder_type,
            sent_first,
            keyframe,
            plugin,
            data: b"frame".to_vec(),
            calls: Vec::new(),
            reads: core::cell::RefCell::new(Vec::new()),
        }
    }

    fn send(mut self) -> Self {
        send_packet(&mut self);
        self
    }

    fn deliveries(&self) -> Vec<&Call> {
        self.calls
            .iter()
            .filter(|c| matches!(c, Call::NewPacket | Call::NewPacketWithData(_)))
            .collect()
    }
}

impl Delivery for Model {
    type Sei = usize;
    fn profile_start(&mut self) {
        self.calls.push(Call::ProfileStart);
    }
    fn profile_end(&mut self) {
        self.calls.push(Call::ProfileEnd);
    }
    fn encoder_type(&mut self) -> i32 {
        self.calls.push(Call::Type);
        self.encoder_type
    }
    fn sent_first_packet(&mut self) -> bool {
        self.calls.push(Call::SentFirst);
        self.sent_first
    }
    fn set_sent_first_packet(&mut self) {
        self.calls.push(Call::SetSentFirst);
        self.sent_first = true;
    }
    fn keyframe(&mut self) -> bool {
        self.calls.push(Call::Keyframe);
        self.keyframe
    }
    fn has_get_sei_data(&mut self) -> bool {
        self.calls.push(Call::HasGetSei);
        self.plugin != Plugin::None
    }
    fn get_sei_data(&mut self) -> SeiReply<usize> {
        self.calls.push(Call::GetSei);
        match self.plugin {
            Plugin::None => panic!("get_sei_data() called without one"),
            Plugin::Gives { got, sei, size } => SeiReply { got, sei, size },
        }
    }
    fn sei_bytes(&self, sei: usize, size: usize) -> &[u8] {
        self.reads.borrow_mut().push(Call::SeiBytes(sei, size));
        &SEIS[sei][..size]
    }
    fn packet_bytes(&self) -> &[u8] {
        self.reads.borrow_mut().push(Call::PacketBytes);
        &self.data
    }
    fn new_packet(&mut self) {
        let reads = self.reads.take();
        self.calls.extend(reads);
        self.calls.push(Call::NewPacket);
    }
    fn new_packet_with_data(&mut self, data: &mut [u8]) {
        let reads = self.reads.take();
        self.calls.extend(reads);
        self.calls.push(Call::NewPacketWithData(data.to_vec()));
    }
}

fn sei(got: bool, sei: Option<usize>, size: usize) -> Plugin {
    Plugin::Gives { got, sei, size }
}

#[test]
fn audio_packet_goes_straight_through() {
    // The callback's flag is not read, nor the keyframe, nor the plugin.
    for sent_first in [false, true] {
        for keyframe in [false, true] {
            let m = Model::new(AUDIO, sent_first, keyframe, sei(true, Some(0), 4)).send();
            assert_eq!(
                m.calls,
                [
                    Call::ProfileStart,
                    Call::Type,
                    Call::NewPacket,
                    Call::ProfileEnd
                ]
            );
            assert_eq!(m.sent_first, sent_first);
        }
    }
}

#[test]
fn other_types_route_as_audio() {
    // Only OBS_ENCODER_VIDEO takes the first-packet route.
    for encoder_type in [i32::MIN, -1, 2, 3, i32::MAX] {
        let m = Model::new(encoder_type, false, false, Plugin::None).send();
        assert_eq!(
            m.calls,
            [
                Call::ProfileStart,
                Call::Type,
                Call::NewPacket,
                Call::ProfileEnd
            ],
            "type {encoder_type}"
        );
    }
}

#[test]
fn video_packet_after_the_first() {
    for keyframe in [false, true] {
        let m = Model::new(VIDEO, true, keyframe, sei(true, Some(0), 4)).send();
        assert_eq!(
            m.calls,
            [
                Call::ProfileStart,
                Call::Type,
                Call::SentFirst,
                Call::NewPacket,
                Call::ProfileEnd
            ]
        );
        assert!(m.sent_first);
    }
}

#[test]
fn first_video_packet_not_a_keyframe_is_dropped() {
    let m = Model::new(VIDEO, false, false, sei(true, Some(0), 4)).send();
    assert_eq!(
        m.calls,
        [
            Call::ProfileStart,
            Call::Type,
            Call::SentFirst,
            Call::Keyframe,
            Call::ProfileEnd
        ]
    );
    assert!(m.deliveries().is_empty());
    assert!(!m.sent_first);
}

#[test]
fn first_keyframe_without_get_sei_data_passes_unchanged() {
    let m = Model::new(VIDEO, false, true, Plugin::None).send();
    assert_eq!(
        m.calls,
        [
            Call::ProfileStart,
            Call::Type,
            Call::SentFirst,
            Call::Keyframe,
            Call::HasGetSei,
            Call::NewPacket,
            Call::SetSentFirst,
            Call::ProfileEnd
        ]
    );
    assert!(m.sent_first);
}

#[test]
fn first_keyframe_without_usable_sei_passes_unchanged() {
    // get_sei_data() false (even with SEI left), NULL SEI, a size of 0.
    for plugin in [
        sei(false, Some(0), 4),
        sei(false, None, 0),
        sei(true, None, 4),
        sei(true, Some(0), 0),
        sei(false, None, 4),
    ] {
        let m = Model::new(VIDEO, false, true, plugin).send();
        assert_eq!(
            m.calls,
            [
                Call::ProfileStart,
                Call::Type,
                Call::SentFirst,
                Call::Keyframe,
                Call::HasGetSei,
                Call::GetSei,
                Call::NewPacket,
                Call::SetSentFirst,
                Call::ProfileEnd
            ],
            "{plugin:?}"
        );
        assert!(m.sent_first);
    }
}

#[test]
fn first_keyframe_with_sei_gets_sei_then_data() {
    for (index, size) in [(0, 8), (0, 1), (1, 1)] {
        let m = Model::new(VIDEO, false, true, sei(true, Some(index), size)).send();
        let mut expected = SEIS[index][..size].to_vec();
        expected.extend_from_slice(b"frame");
        assert_eq!(
            m.calls,
            [
                Call::ProfileStart,
                Call::Type,
                Call::SentFirst,
                Call::Keyframe,
                Call::HasGetSei,
                Call::GetSei,
                Call::SeiBytes(index, size),
                Call::PacketBytes,
                Call::NewPacketWithData(expected),
                Call::SetSentFirst,
                Call::ProfileEnd
            ]
        );
        assert!(m.sent_first);
        // The original packet is untouched.
        assert_eq!(m.data, b"frame");
    }
}

#[test]
fn first_keyframe_with_sei_and_empty_packet() {
    let mut m = Model::new(VIDEO, false, true, sei(true, Some(0), 8));
    m.data.clear();
    let m = m.send();
    assert_eq!(m.deliveries(), [&Call::NewPacketWithData(SEIS[0].to_vec())]);
}

#[test]
fn second_packet_after_a_sei_keyframe_is_plain() {
    let mut m = Model::new(VIDEO, false, true, sei(true, Some(1), 1)).send();
    m.calls.clear();
    let m = m.send();
    assert_eq!(m.deliveries(), [&Call::NewPacket]);
    assert!(!m.calls.contains(&Call::GetSei));
}
