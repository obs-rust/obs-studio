//! Tier 1: `obs_source_init_finalize()` over a recording model of the
//! flag and privacy reads, the audio source list under its mutex, and the
//! name, canvas and UUID insertions, without FFI or unsafe code.
use obs_source::source_init_finalize::{
    OBS_SOURCE_AUDIO, OBS_SOURCE_REQUIRES_CANVAS, SourceInitFinalize, finalize,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Flags,
    Lock,
    SetNextToFirst,
    SetPrevNextToHead,
    HasFirst,
    LinkFirstBack,
    SetFirst,
    Unlock,
    Private,
    CanvasInsert,
    InsertName,
    WeakCanvas,
    InsertUuid,
}

use Event::*;

/// Where a `prev_next_audio_source` points: the list head
/// (`&obs->data.first_audio_source`) or a source's `next_audio_source`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PrevNext {
    Head,
    NextOf(usize),
}

/// The core's audio source list over numbered sources.
#[derive(Clone, Debug, Default)]
struct List {
    first: Option<usize>,
    next: Vec<Option<usize>>,
    prev_next: Vec<Option<PrevNext>>,
}

impl List {
    fn with_sources(count: usize) -> Self {
        Self {
            first: None,
            next: vec![None; count],
            prev_next: vec![None; count],
        }
    }

    /// The sources from the head on, following `next_audio_source`.
    fn order(&self) -> Vec<usize> {
        let mut order = Vec::new();
        let mut at = self.first;
        while let Some(source) = at {
            order.push(source);
            at = self.next[source];
        }
        order
    }
}

/// One source being finalized: its flags and privacy, a change of them (and
/// of the list head) made by the n-th event, the core's list, and every
/// event in order.
struct Model {
    me: usize,
    flags: u32,
    private: bool,
    change: Option<(usize, u32, bool)>,
    list: List,
    locked: bool,
    events: Vec<Event>,
}

impl Model {
    fn new(flags: u32, private: bool) -> Self {
        Self::on(List::with_sources(1), 0, flags, private)
    }

    fn on(list: List, me: usize, flags: u32, private: bool) -> Self {
        Self {
            me,
            flags,
            private,
            change: None,
            list,
            locked: false,
            events: Vec::new(),
        }
    }

    fn push(&mut self, event: Event) {
        self.events.push(event);
        if let Some((at, flags, private)) = self.change
            && at + 1 == self.events.len()
        {
            self.flags = flags;
            self.private = private;
        }
    }

    /// A list access: only under the mutex.
    fn list_event(&mut self, event: Event) {
        assert!(self.locked, "{event:?} outside audio_sources_mutex");
        self.push(event);
    }
}

impl SourceInitFinalize for Model {
    fn output_flags(&mut self) -> u32 {
        let flags = self.flags;
        self.push(Flags);
        flags
    }
    fn lock_audio_sources(&mut self) {
        assert!(!self.locked);
        self.locked = true;
        self.push(Lock);
    }
    fn set_next_to_first(&mut self) {
        self.list_event(SetNextToFirst);
        self.list.next[self.me] = self.list.first;
    }
    fn set_prev_next_to_head(&mut self) {
        self.list_event(SetPrevNextToHead);
        self.list.prev_next[self.me] = Some(PrevNext::Head);
    }
    fn has_first(&mut self) -> bool {
        self.list_event(HasFirst);
        self.list.first.is_some()
    }
    fn link_first_back(&mut self) {
        self.list_event(LinkFirstBack);
        let first = self.list.first.expect("a head to link back");
        self.list.prev_next[first] = Some(PrevNext::NextOf(self.me));
    }
    fn set_first(&mut self) {
        self.list_event(SetFirst);
        self.list.first = Some(self.me);
    }
    fn unlock_audio_sources(&mut self) {
        assert!(self.locked);
        self.locked = false;
        self.push(Unlock);
    }
    fn is_private(&mut self) -> bool {
        let private = self.private;
        self.push(Private);
        private
    }
    fn canvas_insert(&mut self) {
        self.push(CanvasInsert);
    }
    fn insert_name(&mut self) {
        self.push(InsertName);
    }
    fn set_weak_canvas(&mut self) {
        self.push(WeakCanvas);
    }
    fn insert_uuid(&mut self) {
        self.push(InsertUuid);
    }
}

const VIDEO: u32 = 1;
const AUDIO: u32 = OBS_SOURCE_AUDIO;
const CANVAS: u32 = OBS_SOURCE_REQUIRES_CANVAS;

fn run(flags: u32, private: bool) -> Vec<Event> {
    let mut model = Model::new(flags, private);
    finalize(&mut model);
    assert!(!model.locked);
    model.events
}

/// The audio block onto an empty list.
const AUDIO_EMPTY: [Event; 6] = [
    Lock,
    SetNextToFirst,
    SetPrevNextToHead,
    HasFirst,
    SetFirst,
    Unlock,
];

#[test]
fn a_public_source_goes_to_the_name_list() {
    assert_eq!(
        run(VIDEO, false),
        [Flags, Private, Flags, InsertName, InsertUuid]
    );
}

#[test]
fn a_public_source_that_requires_a_canvas_goes_to_the_canvas() {
    assert_eq!(
        run(VIDEO | CANVAS, false),
        [Flags, Private, Flags, CanvasInsert, InsertUuid]
    );
}

#[test]
fn a_private_source_that_requires_a_canvas_keeps_a_weak_one() {
    assert_eq!(
        run(VIDEO | CANVAS, true),
        [Flags, Private, Flags, WeakCanvas, InsertUuid]
    );
}

#[test]
fn a_private_source_goes_to_the_uuid_list_only() {
    assert_eq!(run(VIDEO, true), [Flags, Private, Flags, InsertUuid]);
}

#[test]
fn an_audio_source_is_linked_under_the_mutex_first() {
    let mut expected = vec![Flags];
    expected.extend(AUDIO_EMPTY);
    expected.extend([Private, Flags, InsertName, InsertUuid]);
    assert_eq!(run(AUDIO, false), expected);

    let mut expected = vec![Flags];
    expected.extend(AUDIO_EMPTY);
    expected.extend([Private, Flags, WeakCanvas, InsertUuid]);
    assert_eq!(run(AUDIO | CANVAS, true), expected);
}

#[test]
fn an_audio_source_onto_a_list_links_the_old_head_back() {
    let mut list = List::with_sources(2);
    list.first = Some(0);
    list.prev_next[0] = Some(PrevNext::Head);
    let mut model = Model::on(list, 1, AUDIO, false);
    finalize(&mut model);
    assert_eq!(
        model.events,
        [
            Flags,
            Lock,
            SetNextToFirst,
            SetPrevNextToHead,
            HasFirst,
            LinkFirstBack,
            SetFirst,
            Unlock,
            Private,
            Flags,
            InsertName,
            InsertUuid
        ]
    );
    assert_eq!(model.list.first, Some(1));
    assert_eq!(model.list.next, [None, Some(0)]);
    assert_eq!(
        model.list.prev_next,
        [Some(PrevNext::NextOf(1)), Some(PrevNext::Head)]
    );
}

#[test]
fn audio_sources_go_to_the_front_in_turn() {
    let count = 5;
    let mut list = List::with_sources(count + 1);
    for me in 0..=count {
        // Every other one is audio; the rest stay out of the list.
        let flags = if me % 2 == 0 { AUDIO } else { VIDEO };
        let mut model = Model::on(list, me, flags, me % 3 == 0);
        finalize(&mut model);
        list = model.list;
    }
    assert_eq!(list.order(), [4, 2, 0]);
    assert_eq!(list.prev_next[4], Some(PrevNext::Head));
    assert_eq!(list.prev_next[2], Some(PrevNext::NextOf(4)));
    assert_eq!(list.prev_next[0], Some(PrevNext::NextOf(2)));
    for video in [1, 3, 5] {
        assert_eq!(list.next[video], None);
        assert_eq!(list.prev_next[video], None);
    }
}

#[test]
fn a_source_that_is_not_audio_leaves_the_list() {
    let mut list = List::with_sources(2);
    list.first = Some(0);
    list.prev_next[0] = Some(PrevNext::Head);
    let mut model = Model::on(list, 1, VIDEO | CANVAS, false);
    finalize(&mut model);
    assert_eq!(model.list.first, Some(0));
    assert_eq!(model.list.next, [None, None]);
    assert_eq!(model.list.prev_next, [Some(PrevNext::Head), None]);
}

#[test]
fn the_flags_are_read_again_for_the_canvas() {
    // A change of the flags made after the first read is seen.
    for private in [false, true] {
        let mut model = Model::new(VIDEO, private);
        model.change = Some((0, VIDEO | CANVAS, private));
        finalize(&mut model);
        let insert = if private { WeakCanvas } else { CanvasInsert };
        assert_eq!(model.events, [Flags, Private, Flags, insert, InsertUuid]);

        let mut model = Model::new(VIDEO | CANVAS, private);
        model.change = Some((1, VIDEO, private));
        finalize(&mut model);
        let insert = if private {
            vec![Flags, Private, Flags, InsertUuid]
        } else {
            vec![Flags, Private, Flags, InsertName, InsertUuid]
        };
        assert_eq!(model.events, insert);
    }
}

#[test]
fn privacy_is_read_after_the_audio_list() {
    // Changed under the mutex: the new privacy decides.
    let mut model = Model::new(AUDIO, false);
    model.change = Some((6, AUDIO, true));
    finalize(&mut model);
    assert_eq!(model.events[7..], [Private, Flags, InsertUuid]);

    let mut model = Model::new(AUDIO | CANVAS, true);
    model.change = Some((3, AUDIO | CANVAS, false));
    finalize(&mut model);
    assert_eq!(
        model.events[7..],
        [Private, Flags, CanvasInsert, InsertUuid]
    );
}

#[test]
fn the_audio_test_is_read_once_before_anything_else() {
    // A flag change after the first read does not undo the link.
    let mut model = Model::new(AUDIO, false);
    model.change = Some((0, VIDEO, false));
    finalize(&mut model);
    assert_eq!(model.events[1], Lock);
    assert_eq!(model.list.first, Some(0));

    let mut model = Model::new(VIDEO, false);
    model.change = Some((0, AUDIO, false));
    finalize(&mut model);
    assert!(!model.events.contains(&Lock));
    assert_eq!(model.list.first, None);
}

#[test]
fn every_flag_set_and_privacy() {
    let extra = [0, VIDEO, !(AUDIO | CANVAS), 1 << 31];
    for &bits in &extra {
        for audio in [false, true] {
            for canvas in [false, true] {
                for private in [false, true] {
                    let flags =
                        bits | if audio { AUDIO } else { 0 } | if canvas { CANVAS } else { 0 };
                    let events = run(flags, private);
                    let mut expected = vec![Flags];
                    if audio {
                        expected.extend(AUDIO_EMPTY);
                    }
                    expected.extend([Private, Flags]);
                    match (private, canvas) {
                        (false, true) => expected.push(CanvasInsert),
                        (false, false) => expected.push(InsertName),
                        (true, true) => expected.push(WeakCanvas),
                        (true, false) => {}
                    }
                    expected.push(InsertUuid);
                    assert_eq!(events, expected, "flags {flags:#x} private {private}");
                }
            }
        }
    }
}
