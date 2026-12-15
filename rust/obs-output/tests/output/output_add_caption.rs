//! Tier 1 (#6938): `obs_output::output_add_caption`, the caption insertion
//! the interleaver runs on each video packet, on a recording model of its
//! steps: each early return, the CC drain with rejected triplets, a text
//! caption popping one node, nothing queued, the caption bytes per carrier,
//! and a codec with no carrier leaving the packet as it is. A proptest
//! checks every run against a model of the C.

use obs_output::output_add_caption::{AddCaptionFields, NAL_START, add_caption};
use proptest::prelude::*;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    LogNoTrack,
    LogNoStartCode,
    SeiNew,
    Cea708New,
    PopCc([u8; 3]),
    Cea708Add(u8, u16),
    SeiAppendCea708,
    SeiFromText(String),
    PopText,
    SeiRender,
    Av1Obu,
    Replace(Vec<u8>),
    SeiFree,
}

/// One output, track and packet, as the C sees them.
#[derive(Debug, Clone)]
struct Model {
    hevc_enabled: bool,
    codec: Vec<u8>,
    priority: i32,
    track: bool,
    data: Vec<u8>,
    cc: Vec<u8>,
    texts: Vec<String>,
    /// The SEI's messages, as the model renders them.
    sei: Vec<Vec<u8>>,
    cea: Vec<(u8, u16)>,
    steps: Vec<Step>,
    seis_live: i32,
    ceas_live: i32,
}

impl Model {
    fn new(codec: &str) -> Self {
        Self {
            hevc_enabled: true,
            codec: codec.as_bytes().to_vec(),
            priority: 0,
            track: true,
            data: vec![0, 0, 0, 1, 0x26, 0x01, 0xaa],
            cc: Vec::new(),
            texts: Vec::new(),
            sei: Vec::new(),
            cea: Vec::new(),
            steps: Vec::new(),
            seis_live: 0,
            ceas_live: 0,
        }
    }
    /// The model's `sei_render()`: NAL type 6, each message, a stop bit.
    fn rendered(&self) -> Vec<u8> {
        if self.sei.is_empty() {
            return Vec::new();
        }
        let mut out = vec![6];
        for m in &self.sei {
            out.push(4);
            out.push(u8::try_from(m.len()).unwrap());
            out.extend_from_slice(m);
        }
        out.push(0x80);
        out
    }
    /// The model's AV1 OBU: a marker, then the first message's payload.
    fn obu(&self) -> Vec<u8> {
        match self.sei.first() {
            Some(m) => [&[0x2a][..], m].concat(),
            None => Vec::new(),
        }
    }
}

impl AddCaptionFields for Model {
    type Sei = u8;
    type Cea708 = u8;
    fn hevc_enabled(&mut self) -> bool {
        self.hevc_enabled
    }
    fn codec(&mut self) -> &[u8] {
        &self.codec
    }
    fn priority(&mut self) -> i32 {
        self.priority
    }
    fn has_track(&mut self) -> bool {
        self.track
    }
    fn log_no_track(&mut self) {
        self.steps.push(Step::LogNoTrack);
    }
    fn packet_data(&mut self) -> &[u8] {
        &self.data
    }
    fn log_no_start_code(&mut self) {
        self.steps.push(Step::LogNoStartCode);
    }
    fn sei_new(&mut self) -> u8 {
        self.steps.push(Step::SeiNew);
        self.seis_live += 1;
        7
    }
    fn cc_pending(&mut self) -> bool {
        assert!(self.track);
        !self.cc.is_empty()
    }
    fn cea708_new(&mut self) -> u8 {
        self.steps.push(Step::Cea708New);
        self.ceas_live += 1;
        9
    }
    fn pop_cc(&mut self) -> [u8; 3] {
        assert!(self.cc.len() >= 3, "pop past the queue");
        let t = [self.cc[0], self.cc[1], self.cc[2]];
        self.cc.drain(..3);
        self.steps.push(Step::PopCc(t));
        t
    }
    fn cea708_add(&mut self, cea708: u8, cc_type: u8, cc_data: u16) {
        assert_eq!(cea708, 9);
        self.steps.push(Step::Cea708Add(cc_type, cc_data));
        self.cea.push((cc_type, cc_data));
    }
    fn sei_append_cea708(&mut self, sei: u8, cea708: u8) {
        assert_eq!((sei, cea708), (7, 9));
        self.steps.push(Step::SeiAppendCea708);
        let mut msg = Vec::new();
        for (t, d) in self.cea.drain(..) {
            msg.push(t);
            msg.extend_from_slice(&d.to_be_bytes());
        }
        self.sei.push(msg);
        self.ceas_live -= 1;
    }
    fn text_pending(&mut self) -> bool {
        assert!(self.track);
        !self.texts.is_empty()
    }
    fn sei_from_text(&mut self, sei: u8) {
        assert_eq!(sei, 7);
        let text = self.texts[0].clone();
        self.steps.push(Step::SeiFromText(text.clone()));
        self.sei.push(text.into_bytes());
    }
    fn pop_text(&mut self) {
        self.steps.push(Step::PopText);
        self.texts.remove(0);
    }
    fn sei_render(&mut self, sei: u8) -> Vec<u8> {
        assert_eq!(sei, 7);
        self.steps.push(Step::SeiRender);
        self.rendered()
    }
    fn av1_obu(&mut self, sei: u8) -> Vec<u8> {
        assert_eq!(sei, 7);
        self.steps.push(Step::Av1Obu);
        self.obu()
    }
    fn replace_packet(&mut self, caption: &[u8]) {
        self.steps.push(Step::Replace(caption.to_vec()));
        self.data.extend_from_slice(caption);
    }
    fn sei_free(&mut self, sei: u8) {
        assert_eq!(sei, 7);
        self.steps.push(Step::SeiFree);
        self.seis_live -= 1;
    }
}

fn run(m: &mut Model) -> bool {
    let r = add_caption(m);
    assert_eq!(m.seis_live, 0, "every SEI freed once");
    assert_eq!(m.ceas_live, 0, "every CEA-708 frame rendered once");
    r
}

/// A kept CEA-608 triplet: field 1, odd parity in both bytes.
const KEPT: [u8; 3] = [0xfc, 0x94, 0x2c];
/// The word it carries.
const KEPT_WORD: u16 = 0x942c;

#[test]
fn priority_above_one_takes_nothing() {
    let mut m = Model::new("h264");
    m.priority = 2;
    m.texts.push("hi".into());
    let before = m.data.clone();
    assert!(!run(&mut m));
    assert!(m.steps.is_empty());
    assert_eq!(m.texts.len(), 1, "the queue stays");
    assert_eq!(m.data, before);
}

#[test]
fn no_track_logs_and_takes_nothing() {
    let mut m = Model::new("h264");
    m.track = false;
    assert!(!run(&mut m));
    assert_eq!(m.steps, vec![Step::LogNoTrack]);
}

#[test]
fn hevc_without_start_code_logs_and_takes_nothing() {
    let mut m = Model::new("hevc");
    m.data = vec![0x26, 0x01, 0xaa];
    m.texts.push("hi".into());
    assert!(!run(&mut m));
    assert_eq!(m.steps, vec![Step::LogNoStartCode]);
    assert_eq!(m.texts.len(), 1);
}

#[test]
fn hevc_disabled_has_no_carrier_but_pops() {
    let mut m = Model::new("hevc");
    m.hevc_enabled = false;
    m.data = vec![0x26];
    m.texts.push("hi".into());
    assert!(!run(&mut m));
    assert_eq!(
        m.steps,
        vec![
            Step::SeiNew,
            Step::SeiFromText("hi".into()),
            Step::PopText,
            Step::SeiFree
        ]
    );
    assert!(m.texts.is_empty(), "the caption still leaves the queue");
    assert_eq!(m.data, vec![0x26], "the packet stays as it is");
}

#[test]
fn cc_drain_drops_rejected_triplets() {
    let mut m = Model::new("h264");
    // kept, field 2 (dropped), padding (dropped), even parity (dropped), kept
    m.cc = [
        KEPT,
        [0xfd, 0x94, 0x2c],
        [0xfc, 0x80, 0x80],
        [0xfc, 0x14, 0x2c],
        [0x04, 0x94, 0x2c],
    ]
    .concat();
    m.texts.push("left".into());
    assert!(run(&mut m));
    assert!(m.cc.is_empty(), "every triplet off the queue");
    assert_eq!(m.texts.len(), 1, "CC bytes first; the text waits");
    let adds: Vec<_> = m
        .steps
        .iter()
        .filter(|s| matches!(s, Step::Cea708Add(..)))
        .cloned()
        .collect();
    assert_eq!(
        adds,
        vec![Step::Cea708Add(0, KEPT_WORD), Step::Cea708Add(0, KEPT_WORD)]
    );
    assert_eq!(m.steps[0], Step::SeiNew);
    assert_eq!(m.steps[1], Step::Cea708New);
    let n = m.steps.len();
    assert_eq!(m.steps[n - 6], Step::PopCc([0x04, 0x94, 0x2c]));
    assert_eq!(m.steps[n - 5], Step::Cea708Add(0, KEPT_WORD));
    assert_eq!(m.steps[n - 4], Step::SeiAppendCea708);
    assert_eq!(m.steps[n - 3], Step::SeiRender);
    assert_eq!(m.steps[n - 1], Step::SeiFree);
}

#[test]
fn cc_all_rejected_still_renders_an_empty_frame() {
    let mut m = Model::new("h264");
    m.cc = [0xfd, 0x94, 0x2c].to_vec();
    assert!(run(&mut m));
    assert_eq!(
        m.steps[..4],
        [
            Step::SeiNew,
            Step::Cea708New,
            Step::PopCc([0xfd, 0x94, 0x2c]),
            Step::SeiAppendCea708
        ]
    );
    assert_eq!(m.sei, vec![Vec::<u8>::new()]);
}

#[test]
fn text_pops_one_node() {
    let mut m = Model::new("h264");
    m.texts = vec!["one".into(), "two".into()];
    assert!(run(&mut m));
    assert_eq!(m.texts, vec!["two".to_string()]);
    assert_eq!(
        m.steps[..3],
        [Step::SeiNew, Step::SeiFromText("one".into()), Step::PopText]
    );
}

#[test]
fn nothing_queued_avc_appends_the_start_code() {
    let mut m = Model::new("h264");
    let old = m.data.clone();
    assert!(run(&mut m));
    assert_eq!(
        m.steps,
        vec![
            Step::SeiNew,
            Step::SeiRender,
            Step::Replace(NAL_START.to_vec()),
            Step::SeiFree
        ]
    );
    assert_eq!(m.data, [old, NAL_START.to_vec()].concat());
}

#[test]
fn nothing_queued_hevc_appends_start_code_and_header() {
    let mut m = Model::new("hevc");
    assert!(run(&mut m));
    assert_eq!(m.steps[2], Step::Replace(vec![0, 0, 1, 0x50, 0x01]));
}

#[test]
fn avc_layout() {
    let mut m = Model::new("h264");
    m.texts.push("AB".into());
    let old = m.data.clone();
    assert!(run(&mut m));
    let sei = vec![6, 4, 2, b'A', b'B', 0x80];
    let caption = [NAL_START.to_vec(), sei].concat();
    assert_eq!(m.data, [old, caption.clone()].concat());
    assert_eq!(m.steps[3], Step::SeiRender);
    assert_eq!(m.steps[4], Step::Replace(caption));
    assert_eq!(m.steps[5], Step::SeiFree);
}

#[test]
fn hevc_layout_uses_the_packet_header_and_drops_the_sei_nal_byte() {
    let mut m = Model::new("hevc");
    // 3-byte start code; layer bit set in the first header byte.
    m.data = vec![0, 0, 1, 0x27, 0x05, 0xee];
    m.texts.push("AB".into());
    assert!(run(&mut m));
    let caption = vec![0, 0, 1, (40 << 1) | 1, 0x05, 4, 2, b'A', b'B', 0x80];
    assert_eq!(m.data, [vec![0, 0, 1, 0x27, 0x05, 0xee], caption].concat());
}

#[test]
fn av1_layout_is_the_obu() {
    let mut m = Model::new("av1");
    m.texts.push("AB".into());
    assert!(run(&mut m));
    assert!(m.steps.contains(&Step::Av1Obu));
    assert!(!m.steps.contains(&Step::SeiRender));
    let n = m.steps.len();
    assert_eq!(m.steps[n - 2], Step::Replace(vec![0x2a, b'A', b'B']));
}

#[test]
fn no_carrier_leaves_the_packet() {
    let mut m = Model::new("prores");
    m.cc = KEPT.to_vec();
    let old = m.data.clone();
    assert!(!run(&mut m));
    assert_eq!(m.data, old);
    assert!(m.cc.is_empty(), "the CC bytes still leave the queue");
    assert!(!m.steps.iter().any(|s| matches!(s, Step::Replace(_))));
    assert_eq!(m.steps.last(), Some(&Step::SeiFree));
}

#[test]
fn priority_one_takes() {
    let mut m = Model::new("h264");
    m.priority = 1;
    m.texts.push("x".into());
    assert!(run(&mut m));
}

/// The C, step by step, on the same model.
fn model_of_c(m: &mut Model) -> bool {
    let carrier: u8 = match (m.codec.as_slice(), m.hevc_enabled) {
        (b"h264", _) => 1,
        (b"hevc", true) => 2,
        (b"av1", _) => 3,
        _ => 0,
    };
    if m.priority > 1 {
        return false;
    }
    if !m.track {
        m.steps.push(Step::LogNoTrack);
        return false;
    }
    let mut header = [0u8; 2];
    if carrier == 2 {
        let h = if m.data.starts_with(&[0, 0, 1]) {
            m.data.get(3..5)
        } else if m.data.starts_with(&[0, 0, 0, 1]) {
            m.data.get(4..6)
        } else {
            None
        };
        match h {
            Some(&[a, b]) => header = [(40 << 1) | (a & 1), b],
            _ => {
                m.steps.push(Step::LogNoStartCode);
                return false;
            }
        }
    }
    let sei = m.sei_new();
    if !m.cc.is_empty() {
        let cea = m.cea708_new();
        while !m.cc.is_empty() {
            let t = m.pop_cc();
            let word = u16::from_be_bytes([t[1], t[2]]);
            let keep = t[0] & 3 == 0
                && word != 0x8080
                && word != 0
                && t[1].count_ones() % 2 == 1
                && t[2].count_ones() % 2 == 1;
            if keep {
                m.cea708_add(cea, t[0] & 3, word);
            }
        }
        m.sei_append_cea708(sei, cea);
    } else if !m.texts.is_empty() {
        m.sei_from_text(sei);
        m.pop_text();
    }
    let caption = match carrier {
        1 => Some([NAL_START.to_vec(), m.sei_render(sei)].concat()),
        2 => {
            let r = m.sei_render(sei);
            Some([vec![0, 0, 1], header.to_vec(), r[1..].to_vec()].concat())
        }
        3 => Some(m.av1_obu(sei)),
        _ => None,
    };
    if let Some(c) = &caption {
        m.replace_packet(c);
    }
    m.sei_free(sei);
    caption.is_some()
}

fn arb_model() -> impl Strategy<Value = Model> {
    let codec = prop::sample::select(vec!["h264", "hevc", "av1", "prores", "", "H264"]);
    let data = prop_oneof![
        Just(vec![0, 0, 0, 1, 0x26, 0x01, 0xaa]),
        Just(vec![0, 0, 1, 0x27, 0x05]),
        Just(vec![0, 0, 1, 0x27]),
        prop::collection::vec(any::<u8>(), 0..8),
    ];
    let triplet = prop_oneof![
        Just(KEPT),
        any::<[u8; 3]>(),
        Just([0xfc, 0x80, 0x80]),
        Just([0xfc, 0, 0])
    ];
    (
        codec,
        any::<bool>(),
        -2i32..4,
        prop::bool::weighted(0.9),
        data,
        prop::collection::vec(triplet, 0..6),
        prop::collection::vec("[a-z]{1,4}", 0..3),
    )
        .prop_map(|(codec, hevc, priority, track, data, cc, texts)| {
            let mut m = Model::new(codec);
            m.hevc_enabled = hevc;
            m.priority = priority;
            m.track = track;
            m.data = data;
            m.cc = cc.concat();
            m.texts = texts;
            m
        })
        // The C's empty SEI (nothing queued) slices `size - 1`; no caller
        // gets there (bmalloc(0) crashes first in libobs).
        .prop_filter("HEVC with something queued", |m| {
            !(m.codec == b"hevc" && m.hevc_enabled && m.cc.is_empty() && m.texts.is_empty())
        })
}

proptest! {
    #[test]
    fn matches_a_model_of_the_c(m in arb_model()) {
        let mut rust = m.clone();
        let mut c = m;
        let r = run(&mut rust);
        let e = model_of_c(&mut c);
        prop_assert_eq!(r, e);
        prop_assert_eq!(&rust.steps, &c.steps);
        prop_assert_eq!(&rust.data, &c.data);
        prop_assert_eq!(&rust.cc, &c.cc);
        prop_assert_eq!(&rust.texts, &c.texts);
    }
}
