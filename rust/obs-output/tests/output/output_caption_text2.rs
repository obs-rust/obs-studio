//! Tier 1 (#6910): `obs_output_output_caption_text2()`'s safe core over a
//! recording model of the C steps. The pages come from the real
//! [`caption_text::text_page`], as the C's come from
//! `obs_output_caption_text_page()`; the model keeps the queues and logs
//! every step in order.
use obs_output::caption_text;
use obs_output::output_caption_text2::{
    CaptionText2Fields, MAX_OUTPUT_VIDEO_ENCODERS, PAGE_BUFFER, caption_text2,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Valid,
    Active,
    Log,
    Track(usize),
    Lock(usize),
    Unlock(usize),
    Rewind,
    Page(usize),
    More(bool),
    NewNode(usize),
    Head(usize),
    Tail(usize),
    SetHead(usize, usize),
    Link(usize, usize),
    SetTail(usize, usize),
}

#[derive(Clone, Debug, Default)]
struct Queue {
    head: Option<usize>,
    tail: Option<usize>,
}

#[derive(Clone, Debug)]
struct NodeData {
    text: Vec<u8>,
    duration: u64,
    next: Option<usize>,
}

struct Model {
    output: bool,
    active: bool,
    /// `None` is a NULL text.
    text: Option<Vec<u8>>,
    cursor: Option<usize>,
    slots: [bool; MAX_OUTPUT_VIDEO_ENCODERS],
    queues: Vec<Queue>,
    nodes: Vec<NodeData>,
    locked: Vec<bool>,
    steps: Vec<Step>,
}

impl Model {
    fn new(output: bool, active: bool, text: Option<&[u8]>, slots: &[usize]) -> Self {
        let mut used = [false; MAX_OUTPUT_VIDEO_ENCODERS];
        for &s in slots {
            used[s] = true;
        }
        Self {
            output,
            active,
            text: text.map(<[u8]>::to_vec),
            cursor: None,
            slots: used,
            queues: vec![Queue::default(); MAX_OUTPUT_VIDEO_ENCODERS],
            nodes: Vec::new(),
            locked: vec![false; MAX_OUTPUT_VIDEO_ENCODERS],
            steps: Vec::new(),
        }
    }

    /// Queue `text` on `track` as if an earlier call had.
    fn seed(&mut self, track: usize, text: &[u8]) {
        let id = self.nodes.len();
        self.nodes.push(NodeData {
            text: text.to_vec(),
            duration: 1.0f64.to_bits(),
            next: None,
        });
        let q = &mut self.queues[track];
        match q.tail {
            Some(t) => self.nodes[t].next = Some(id),
            None => q.head = Some(id),
        }
        q.tail = Some(id);
    }

    /// The texts and duration bits of `track`'s queue, head to tail; the
    /// tail must be the last node.
    fn queue(&self, track: usize) -> Vec<(Vec<u8>, u64)> {
        let mut out = Vec::new();
        let mut at = self.queues[track].head;
        let mut last = None;
        while let Some(id) = at {
            let n = &self.nodes[id];
            out.push((n.text.clone(), n.duration));
            last = Some(id);
            at = n.next;
        }
        assert_eq!(self.queues[track].tail, last, "tail is the last node");
        out
    }
}

impl CaptionText2Fields for Model {
    type Track = usize;
    type Node = usize;

    fn valid(&mut self) -> bool {
        self.steps.push(Step::Valid);
        self.output
    }
    fn active(&mut self) -> bool {
        assert!(self.output, "active() on a NULL output");
        self.steps.push(Step::Active);
        self.active
    }
    fn log_text(&mut self) {
        self.steps.push(Step::Log);
    }
    fn track(&mut self, idx: usize) -> Option<usize> {
        self.steps.push(Step::Track(idx));
        self.slots[idx].then_some(idx)
    }
    fn lock(&mut self, track: usize) {
        assert!(!self.locked[track]);
        self.locked[track] = true;
        self.steps.push(Step::Lock(track));
    }
    fn unlock(&mut self, track: usize) {
        assert!(self.locked[track]);
        self.locked[track] = false;
        self.steps.push(Step::Unlock(track));
    }
    fn rewind(&mut self) {
        self.steps.push(Step::Rewind);
        self.cursor = self.text.as_ref().map(|_| 0);
    }
    fn page(&mut self, page: &mut [u8; PAGE_BUFFER]) -> usize {
        let (Some(text), Some(cursor)) = (self.text.as_ref(), self.cursor) else {
            self.steps.push(Step::Page(0));
            return 0;
        };
        let p = caption_text::text_page(&text[cursor..]);
        page[..p.len()].copy_from_slice(p.as_bytes());
        page[p.len()] = 0;
        self.cursor = Some(cursor + p.consumed());
        self.steps.push(Step::Page(p.len()));
        p.len()
    }
    fn more(&mut self) -> bool {
        let more = match (self.text.as_ref(), self.cursor) {
            (Some(text), Some(cursor)) => cursor < text.len(),
            _ => false,
        };
        self.steps.push(Step::More(more));
        more
    }
    fn new_node(&mut self, page: &[u8], display_duration: f64) -> usize {
        let id = self.nodes.len();
        self.steps.push(Step::NewNode(page.len()));
        self.nodes.push(NodeData {
            text: page.to_vec(),
            duration: display_duration.to_bits(),
            next: None,
        });
        id
    }
    fn head(&mut self, track: usize) -> Option<usize> {
        assert!(self.locked[track], "head read without the track's mutex");
        self.steps.push(Step::Head(track));
        self.queues[track].head
    }
    fn tail(&mut self, track: usize) -> Option<usize> {
        assert!(self.locked[track], "tail read without the track's mutex");
        self.steps.push(Step::Tail(track));
        self.queues[track].tail
    }
    fn set_head(&mut self, track: usize, node: usize) {
        assert!(self.locked[track], "head set without the track's mutex");
        self.steps.push(Step::SetHead(track, node));
        self.queues[track].head = Some(node);
    }
    fn link(&mut self, tail: usize, node: usize) {
        self.steps.push(Step::Link(tail, node));
        self.nodes[tail].next = Some(node);
    }
    fn set_tail(&mut self, track: usize, node: usize) {
        assert!(self.locked[track], "tail set without the track's mutex");
        self.steps.push(Step::SetTail(track, node));
        self.queues[track].tail = Some(node);
    }
}

/// The pages the C cuts from `text`: every page, but an empty one only
/// first.
fn expected_pages(text: &[u8]) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut cursor = 0;
    loop {
        let p = caption_text::text_page(&text[cursor..]);
        cursor += p.consumed();
        if !p.is_empty() || out.is_empty() {
            out.push(p.as_bytes().to_vec());
        }
        if cursor >= text.len() {
            return out;
        }
    }
}

fn run(model: &mut Model, duration: f64) {
    caption_text2(model, duration);
    assert!(model.locked.iter().all(|l| !l), "every mutex released");
}

#[test]
fn null_output_stops_after_the_check() {
    let mut m = Model::new(false, true, Some(b"text"), &[0]);
    run(&mut m, 2.0);
    assert_eq!(m.steps, [Step::Valid]);
    assert!(m.nodes.is_empty());
}

#[test]
fn inactive_output_reads_nothing() {
    let mut m = Model::new(true, false, Some(b"text"), &[0, 3]);
    run(&mut m, 2.0);
    assert_eq!(m.steps, [Step::Valid, Step::Active]);
    assert!(m.nodes.is_empty());
}

#[test]
fn active_output_without_tracks_logs_and_asks_every_slot() {
    let mut m = Model::new(true, true, Some(b"text"), &[]);
    run(&mut m, 2.0);
    let mut want = vec![Step::Valid, Step::Active, Step::Log];
    want.extend((0..MAX_OUTPUT_VIDEO_ENCODERS).map(Step::Track));
    assert_eq!(m.steps, want);
    assert!(m.nodes.is_empty());
}

#[test]
fn one_track_one_page_exact_steps() {
    let mut m = Model::new(true, true, Some(b"hello caption"), &[2]);
    run(&mut m, 3.25);
    let mut want = vec![
        Step::Valid,
        Step::Active,
        Step::Log,
        Step::Track(0),
        Step::Track(1),
        Step::Track(2),
        Step::Lock(2),
        Step::Rewind,
        Step::Page(13),
        Step::NewNode(13),
        Step::Head(2),
        Step::SetHead(2, 0),
        Step::SetTail(2, 0),
        Step::More(false),
        Step::Unlock(2),
    ];
    want.extend((3..MAX_OUTPUT_VIDEO_ENCODERS).map(Step::Track));
    assert_eq!(m.steps, want);
    assert_eq!(m.queue(2), [(b"hello caption".to_vec(), 3.25f64.to_bits())]);
}

#[test]
fn sparse_tracks_each_get_every_page_from_the_start() {
    let text = "word ".repeat(900);
    let mut m = Model::new(true, true, Some(text.as_bytes()), &[0, 4, 9]);
    run(&mut m, 2.0);
    let pages = expected_pages(text.as_bytes());
    assert!(pages.len() > 1, "the text spans several pages");
    for track in 0..MAX_OUTPUT_VIDEO_ENCODERS {
        let q = m.queue(track);
        if [0, 4, 9].contains(&track) {
            let texts: Vec<_> = q.into_iter().map(|(t, _)| t).collect();
            assert_eq!(texts, pages, "track {track}");
        } else {
            assert!(q.is_empty(), "track {track}");
        }
    }
    // Each track is cut from the start: one rewind per track, inside its
    // lock.
    let rewinds = m.steps.iter().filter(|s| **s == Step::Rewind).count();
    assert_eq!(rewinds, 3);
}

#[test]
fn empty_text_queues_one_empty_page() {
    let mut m = Model::new(true, true, Some(b""), &[0, 1]);
    run(&mut m, 2.0);
    for track in [0, 1] {
        assert_eq!(m.queue(track), [(Vec::new(), 2.0f64.to_bits())]);
    }
}

#[test]
fn whitespace_only_text_queues_one_empty_page() {
    let mut m = Model::new(true, true, Some(b"   \t\n  "), &[5]);
    run(&mut m, 2.0);
    assert_eq!(m.queue(5), [(Vec::new(), 2.0f64.to_bits())]);
}

#[test]
fn trailing_whitespace_after_a_page_queues_nothing_more() {
    // Enough rows to fill a page, then only whitespace: the C cuts an empty
    // page from the rest and drops it.
    let mut text = "x".repeat(32 * 15);
    text.push_str("\n\n\n   ");
    let pages = expected_pages(text.as_bytes());
    let mut m = Model::new(true, true, Some(text.as_bytes()), &[0]);
    run(&mut m, 2.0);
    let q = m.queue(0);
    assert_eq!(q.len(), pages.len());
    assert!(q.iter().all(|(t, _)| !t.is_empty()));
    let empty_pages = m.steps.iter().filter(|s| **s == Step::Page(0)).count();
    assert!(empty_pages >= 1, "an empty page was cut and dropped");
}

#[test]
fn appends_after_an_existing_queue() {
    let mut m = Model::new(true, true, Some(b"new"), &[1]);
    m.seed(1, b"old one");
    m.seed(1, b"old two");
    run(&mut m, 2.0);
    let texts: Vec<_> = m.queue(1).into_iter().map(|(t, _)| t).collect();
    assert_eq!(
        texts,
        [b"old one".to_vec(), b"old two".to_vec(), b"new".to_vec()]
    );
    assert!(m.steps.contains(&Step::Link(1, 2)));
    assert!(!m.steps.iter().any(|s| matches!(s, Step::SetHead(..))));
}

#[test]
fn duration_bits_pass_unchanged() {
    for d in [
        -0.0,
        f64::NAN,
        f64::from_bits(0x7ff8_0000_dead_beef),
        f64::INFINITY,
        f64::MIN_POSITIVE / 2.0,
        -3.5,
    ] {
        let mut m = Model::new(true, true, Some(b"a"), &[0]);
        run(&mut m, d);
        assert_eq!(m.queue(0), [(b"a".to_vec(), d.to_bits())]);
    }
}

#[test]
fn null_text_on_an_active_output_queues_one_empty_page_per_track() {
    let mut m = Model::new(true, true, None, &[0, 7]);
    run(&mut m, 2.0);
    for track in [0, 7] {
        assert_eq!(m.queue(track), [(Vec::new(), 2.0f64.to_bits())]);
    }
}

fn text_strategy() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(
        prop_oneof![
            8 => prop::sample::select(b"abcdefghij".to_vec()),
            3 => Just(b' '),
            1 => Just(b'\n'),
            1 => Just(b'\t'),
            1 => prop::sample::select(vec![0xc3u8, 0xa9, 0xe2, 0x82, 0xac, 0xff]),
        ],
        0..2500,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn every_set_track_gets_the_c_pages(
        text in text_strategy(),
        mask in 0u16..(1 << MAX_OUTPUT_VIDEO_ENCODERS),
        seeded in 0usize..3,
        duration in any::<f64>(),
    ) {
        let slots: Vec<usize> =
            (0..MAX_OUTPUT_VIDEO_ENCODERS).filter(|i| mask & (1 << i) != 0).collect();
        let mut m = Model::new(true, true, Some(&text), &slots);
        for &s in &slots {
            for k in 0..seeded {
                m.seed(s, format!("seed {k}").as_bytes());
            }
        }
        run(&mut m, duration);
        let pages = expected_pages(&text);
        for track in 0..MAX_OUTPUT_VIDEO_ENCODERS {
            let q = m.queue(track);
            if slots.contains(&track) {
                prop_assert_eq!(q.len(), seeded + pages.len());
                for (i, (t, d)) in q.iter().skip(seeded).enumerate() {
                    prop_assert_eq!(t, &pages[i]);
                    prop_assert_eq!(*d, duration.to_bits());
                }
            } else {
                prop_assert!(q.is_empty());
            }
        }
    }
}
