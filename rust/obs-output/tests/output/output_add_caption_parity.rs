//! Tier 3 (#6938): the verbatim C `add_caption()` against the Rust export
//! `obs_output_add_caption()`, over the same real-layout output, caption
//! track and refcounted packet with a scripted codec, priority, payload, CC
//! queue and text nodes. The export runs the production adapter; recording
//! stand-ins for libcaption (`sei_*`, `cea708_*`, `caption_frame_*`,
//! `sei_from_caption_frame()`), `metadata_obu()`,
//! `obs_encoder_packet_release()` and `blog()` log each call with its
//! arguments and write bytes derived from them. The call logs, the result,
//! the new packet's bytes and other fields, the queue left and the SEI
//! messages still allocated must match. Planted mutants of the original run
//! through the same fixture and must be caught.
//!
//! A codec with a carrier and nothing queued is left out: the C renders an
//! empty SEI into `bmalloc(0)`, which crashes on purpose (`bcrash()`), and
//! no caller gets there (the interleaver calls `add_caption()` only with a
//! text node or CC bytes queued). The export's adapter makes the same call.
use core::ffi::c_void;
use obs_output::ffi::output_add_caption::obs_output_add_caption;
use proptest::prelude::*;

type AddFn = unsafe extern "C" fn(*mut c_void, *mut c_void) -> bool;

const LOG_MAX: usize = 48;
const OUT_MAX: usize = 160;
const DATA_MAX: usize = 16;
const CC_MAX: usize = 8;

const H264: u32 = 0;
const HEVC: u32 = 1;
const AV1: u32 = 2;
const PRORES: u32 = 3;

/// `struct oac_input` of `oracle/output_add_caption.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Input {
    codec: u32,
    priority: i32,
    track_idx: u32,
    has_track: u32,
    data_len: u32,
    cc_count: u32,
    text_count: u32,
    pad: u32,
    data: [u8; DATA_MAX],
    cc: [u8; CC_MAX * 3],
}

/// `struct oac_entry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Entry {
    op: u32,
    a: u32,
    b: u32,
    c: u32,
}

/// `struct oac_run`, compared field by field.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    result: u32,
    log_count: u32,
    out_size: u32,
    cc_left: u32,
    texts_left: u32,
    kept: u32,
    live_messages: u32,
    pad: u32,
    out: [u8; OUT_MAX],
    log: [Entry; LOG_MAX],
}

impl Default for Run {
    fn default() -> Self {
        Self {
            result: 0,
            log_count: 0,
            out_size: 0,
            cc_left: 0,
            texts_left: 0,
            kept: 0,
            live_messages: 0,
            pad: 0,
            out: [0; OUT_MAX],
            log: [Entry::default(); LOG_MAX],
        }
    }
}

impl Run {
    fn entries(&self) -> &[Entry] {
        let n = usize::try_from(self.log_count).unwrap().min(LOG_MAX);
        &self.log[..n]
    }
    fn bytes(&self) -> &[u8] {
        let n = usize::try_from(self.out_size).unwrap().min(OUT_MAX);
        &self.out[..n]
    }
    /// Everything compared, as one value.
    fn summary(&self) -> (u32, u32, u32, u32, u32, u32, Vec<Entry>, Vec<u8>) {
        (
            self.result,
            self.log_count,
            self.out_size,
            self.cc_left,
            self.texts_left,
            self.kept | (self.live_messages << 8),
            self.entries().to_vec(),
            self.bytes().to_vec(),
        )
    }
}

unsafe extern "C" {
    fn oracle_output_add_caption_layout(out: *mut usize);
    fn oracle_output_add_caption_run(fun: Option<AddFn>, input: *const Input, run: *mut Run);
    fn oracle_output_add_caption_mutants() -> u32;
    fn oracle_output_add_caption_mutant_run(index: u32, input: *const Input, run: *mut Run);
}

/// A kept CEA-608 triplet: field 1, odd parity in both bytes.
const KEPT: [u8; 3] = [0xfc, 0x94, 0x2c];
const FIELD2: [u8; 3] = [0xfd, 0x94, 0x2c];
const PADDING: [u8; 3] = [0xfc, 0x80, 0x80];
const EVEN: [u8; 3] = [0xfc, 0x14, 0x2c];

const AVC_DATA: &[u8] = &[0, 0, 0, 1, 0x65, 0x88, 0x84];
const HEVC4_DATA: &[u8] = &[0, 0, 0, 1, 0x26, 0x01, 0xaf];
const HEVC3_DATA: &[u8] = &[0, 0, 1, 0x27, 0x05, 0xee];
const NO_START: &[u8] = &[0x26, 0x01, 0xaf];

fn input(codec: u32, priority: i32, data: &[u8], cc: &[[u8; 3]], texts: u32) -> Input {
    let mut d = [0u8; DATA_MAX];
    d[..data.len()].copy_from_slice(data);
    let mut c = [0u8; CC_MAX * 3];
    for (i, t) in cc.iter().enumerate() {
        c[i * 3..i * 3 + 3].copy_from_slice(t);
    }
    Input {
        codec,
        priority,
        track_idx: 0,
        has_track: 1,
        data_len: u32::try_from(data.len()).unwrap(),
        cc_count: u32::try_from(cc.len()).unwrap(),
        text_count: texts,
        pad: 0,
        data: d,
        cc: c,
    }
}

/// Nothing queued with a carrier: `bmalloc(0)` in the C and the adapter.
fn reachable(case: &Input) -> bool {
    !(case.codec != PRORES && case.has_track != 0 && case.cc_count == 0 && case.text_count == 0)
}

fn run(fun: Option<AddFn>, case: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: the oracle builds the output and packet itself; the function
    // runs on this thread over its stand-ins.
    unsafe { oracle_output_add_caption_run(fun, case, &raw mut out) };
    out
}

fn original(case: &Input) -> Run {
    run(None, case)
}

fn rust(case: &Input) -> Run {
    run(Some(obs_output_add_caption), case)
}

fn mutant(index: u32, case: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: as for `run`; the index is below the oracle's count.
    unsafe { oracle_output_add_caption_mutant_run(index, case, &raw mut out) };
    out
}

fn payload(codec: u32) -> &'static [u8] {
    match codec {
        H264 => AVC_DATA,
        HEVC => HEVC4_DATA,
        AV1 => &[0x12, 0x00, 0x0a],
        _ => &[0xab, 0xcd],
    }
}

/// Every codec over each priority, the track missing or set at either
/// index, the payload kinds, and the queue shapes.
fn grid() -> Vec<Input> {
    let queues: [(&[[u8; 3]], u32); 8] = [
        (&[], 0),
        (&[], 1),
        (&[], 2),
        (&[KEPT], 0),
        (&[KEPT, FIELD2, PADDING, EVEN, [0x04, 0x94, 0x2c]], 0),
        (&[FIELD2], 0),
        (&[KEPT, KEPT], 2),
        (&[PADDING, [0xfc, 0, 0]], 1),
    ];
    let mut out = Vec::new();
    for codec in [H264, HEVC, AV1, PRORES] {
        let payloads: Vec<&[u8]> = if codec == HEVC {
            vec![HEVC4_DATA, HEVC3_DATA, NO_START, &[0, 0, 1, 0x27], &[]]
        } else {
            vec![payload(codec), &[]]
        };
        for priority in [-1, 0, 1, 2, 3] {
            for (track_idx, has_track) in [(0, 1), (1, 1), (0, 0), (1, 0)] {
                for data in &payloads {
                    for (cc, texts) in queues {
                        let mut case = input(codec, priority, data, cc, texts);
                        case.track_idx = track_idx;
                        case.has_track = has_track;
                        if reachable(&case) {
                            out.push(case);
                        }
                    }
                }
            }
        }
    }
    out
}

#[test]
fn layout_matches_c() {
    let mut out = [0usize; 3];
    // SAFETY: three slots.
    unsafe { oracle_output_add_caption_layout(out.as_mut_ptr()) };
    assert_eq!(
        out,
        [size_of::<Input>(), size_of::<Entry>(), size_of::<Run>()]
    );
}

#[test]
fn grid_matches_the_original() {
    let cases = grid();
    assert_eq!(cases.len(), 1670);
    for case in &cases {
        let c = original(case);
        let r = rust(case);
        assert!(
            usize::try_from(c.log_count).unwrap() <= LOG_MAX,
            "log overflow: {case:?}"
        );
        assert_eq!(c.summary(), r.summary(), "{case:?}");
    }
}

#[test]
fn named_cases_show_the_caption() {
    // AVC with a text: the payload, the start code, then the rendered SEI.
    let r = rust(&input(H264, 0, AVC_DATA, &[], 1));
    assert_eq!(r.result, 1);
    assert_eq!(r.texts_left, 0);
    let text = b"first caption";
    let mut sei = vec![6, 4, u8::try_from(text.len()).unwrap()];
    sei.extend_from_slice(text);
    sei.push(0x80);
    assert_eq!(r.bytes(), [AVC_DATA, &[0, 0, 0, 1], &sei].concat());
    assert_eq!(r.kept, 1 | 2, "fields kept, a fresh refcount, a new buffer");
    assert_eq!(r.live_messages, 0);

    // HEVC: the 3-byte start code and the suffix SEI header from the packet.
    let r = rust(&input(HEVC, 0, HEVC3_DATA, &[KEPT], 0));
    assert_eq!(r.result, 1);
    assert_eq!(r.cc_left, 0);
    assert_eq!(r.bytes()[..HEVC3_DATA.len()], *HEVC3_DATA);
    assert_eq!(
        r.bytes()[HEVC3_DATA.len()..HEVC3_DATA.len() + 5],
        [0, 0, 1, 0x51, 0x05]
    );

    // A missing track: one debug line with the index, nothing else.
    let mut case = input(H264, 0, AVC_DATA, &[KEPT], 1);
    case.track_idx = 1;
    case.has_track = 0;
    let r = rust(&case);
    assert_eq!(r.result, 0);
    assert_eq!(
        r.entries(),
        [Entry {
            op: 15,
            a: 400,
            b: 1,
            c: 1
        }]
    );
    assert_eq!(r.kept & 4, 4, "the packet untouched");

    // No carrier: the caption leaves the queue, the packet stays.
    let r = rust(&input(PRORES, 0, &[0xab], &[KEPT], 1));
    assert_eq!(r.result, 0);
    assert_eq!((r.cc_left, r.texts_left), (0, 1));
    assert_eq!(r.bytes(), [0xab]);
    assert_eq!(r.kept, 1 | 2 | 4);
}

#[test]
fn every_planted_mutant_is_caught() {
    // SAFETY: no arguments.
    let n = unsafe { oracle_output_add_caption_mutants() };
    assert_eq!(n, 14);
    let cases = grid();
    for index in 0..n {
        let caught = cases.iter().any(|case| {
            let m = mutant(index, case);
            m.summary() != original(case).summary()
        });
        assert!(caught, "mutant {index} not caught");
    }
}

fn arb_input() -> impl Strategy<Value = Input> {
    let triplet = prop_oneof![
        Just(KEPT),
        Just(FIELD2),
        Just(PADDING),
        Just(EVEN),
        any::<[u8; 3]>()
    ];
    let data = prop_oneof![
        Just(AVC_DATA.to_vec()),
        Just(HEVC4_DATA.to_vec()),
        Just(HEVC3_DATA.to_vec()),
        prop::collection::vec(any::<u8>(), 0..=DATA_MAX),
    ];
    (
        0u32..4,
        -2i32..4,
        0u32..2,
        prop::bool::weighted(0.85),
        data,
        prop::collection::vec(triplet, 0..=CC_MAX),
        0u32..3,
    )
        .prop_map(|(codec, priority, track_idx, has_track, data, cc, texts)| {
            let mut case = input(codec, priority, &data, &cc, texts);
            case.track_idx = track_idx;
            case.has_track = u32::from(has_track);
            case
        })
        .prop_filter("reachable", reachable)
}

proptest! {
    #[test]
    fn proptest_matches_the_original(case in arb_input()) {
        prop_assert_eq!(original(&case).summary(), rust(&case).summary());
    }
}
