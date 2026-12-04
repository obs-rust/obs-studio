//! Tier 1: `obs_source_destroy()` over a recording model of the validity
//! check, the destroying flag, the callback lists under their mutexes, the
//! transition clear, the audio source list under its mutex, the filter
//! removals, the UUID, name and canvas removals, the profiler and the
//! deferred destroy, without FFI or unsafe code.
use obs_source::source_destroy::{
    OBS_SOURCE_AUDIO, OBS_SOURCE_REQUIRES_CANVAS, OBS_SOURCE_TYPE_TRANSITION, SourceDestroy,
    destroy,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Valid,
    SetDestroying,
    LogDouble,
    Flags,
    LockAudioCb,
    FreeAudioCb,
    UnlockAudioCb,
    LockCaptionCb,
    FreeCaptionCb,
    UnlockCaptionCb,
    Type,
    TransitionClear,
    LockAudioSources,
    HasPrevNext,
    Unlink,
    HasNext,
    LinkNextBack,
    UnlockAudioSources,
    HasFilterParent,
    RemoveFromParent,
    HasFilters,
    RemoveFirstFilter,
    RemoveUuid,
    Private,
    CanvasRemove,
    RemoveName,
    HasCanvas,
    ReleaseWeakCanvas,
    ClearCanvas,
    ProfilerRemove,
    QueueDefer,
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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct List {
    first: Option<usize>,
    next: Vec<Option<usize>>,
    prev_next: Vec<Option<PrevNext>>,
}

impl List {
    /// `count` sources, the first `linked` of them on the list in order
    /// (0 heads it), linked as `obs_source_init_finalize()` links them.
    fn linked(count: usize, linked: usize) -> Self {
        let mut list = Self {
            first: None,
            next: vec![None; count],
            prev_next: vec![None; count],
        };
        for source in 0..linked {
            list.next[source] = (source + 1 < linked).then_some(source + 1);
            list.prev_next[source] = Some(if source == 0 {
                PrevNext::Head
            } else {
                PrevNext::NextOf(source - 1)
            });
        }
        list.first = (linked > 0).then_some(0);
        list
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

    /// Each linked source's `prev_next_audio_source` points at the link
    /// that names it.
    fn assert_consistent(&self) {
        let mut link = PrevNext::Head;
        for source in self.order() {
            assert_eq!(self.prev_next[source], Some(link), "{self:?}");
            link = PrevNext::NextOf(source);
        }
    }
}

/// A change the n-th event (from 1) makes to what the source reads.
#[derive(Clone, Copy, Debug, Default)]
struct Change {
    at: usize,
    flags: Option<u32>,
    source_type: Option<u32>,
    private: Option<bool>,
    canvas: Option<bool>,
    filter_parent: Option<bool>,
    filters: Option<usize>,
}

/// One source being destroyed: what it reads, the core's audio list, the
/// mutexes held, its filters and every event in order.
#[derive(Clone, Debug)]
struct Model {
    valid: bool,
    destroying: bool,
    flags: u32,
    source_type: u32,
    me: usize,
    list: List,
    filter_parent: bool,
    filters: usize,
    private: bool,
    canvas: bool,
    changes: Vec<Change>,
    audio_cb_locked: bool,
    caption_cb_locked: bool,
    audio_sources_locked: bool,
    audio_cb_freed: bool,
    caption_cb_freed: bool,
    events: Vec<Event>,
}

impl Model {
    fn new() -> Self {
        Self {
            valid: true,
            destroying: false,
            flags: 0,
            source_type: 0,
            me: 0,
            list: List::linked(1, 0),
            filter_parent: false,
            filters: 0,
            private: false,
            canvas: false,
            changes: Vec::new(),
            audio_cb_locked: false,
            caption_cb_locked: false,
            audio_sources_locked: false,
            audio_cb_freed: false,
            caption_cb_freed: false,
            events: Vec::new(),
        }
    }

    fn push(&mut self, event: Event) {
        self.events.push(event);
        let at = self.events.len();
        for change in self.changes.clone() {
            if change.at != at {
                continue;
            }
            if let Some(flags) = change.flags {
                self.flags = flags;
            }
            if let Some(source_type) = change.source_type {
                self.source_type = source_type;
            }
            if let Some(private) = change.private {
                self.private = private;
            }
            if let Some(canvas) = change.canvas {
                self.canvas = canvas;
            }
            if let Some(filter_parent) = change.filter_parent {
                self.filter_parent = filter_parent;
            }
            if let Some(filters) = change.filters {
                self.filters = filters;
            }
        }
    }

    /// No mutex held: the calls into libobs happen outside the locks.
    fn unlocked(&mut self, event: Event) {
        assert!(
            !self.audio_cb_locked && !self.caption_cb_locked && !self.audio_sources_locked,
            "{event:?} under a lock"
        );
        self.push(event);
    }

    /// A list access: only under `audio_sources_mutex`.
    fn list_event(&mut self, event: Event) {
        assert!(
            self.audio_sources_locked,
            "{event:?} outside audio_sources_mutex"
        );
        self.push(event);
    }

    fn count(&self, event: Event) -> usize {
        self.events.iter().filter(|seen| **seen == event).count()
    }
}

impl SourceDestroy for Model {
    fn valid(&mut self) -> bool {
        self.unlocked(Valid);
        self.valid
    }
    fn set_destroying(&mut self) -> bool {
        self.unlocked(SetDestroying);
        core::mem::replace(&mut self.destroying, true)
    }
    fn log_double_destroy(&mut self) {
        self.unlocked(LogDouble);
    }
    fn output_flags(&mut self) -> u32 {
        let flags = self.flags;
        self.push(Flags);
        flags
    }
    fn lock_audio_cb(&mut self) {
        self.unlocked(LockAudioCb);
        self.audio_cb_locked = true;
    }
    fn free_audio_cb_list(&mut self) {
        assert!(
            self.audio_cb_locked,
            "audio_cb_list freed outside audio_cb_mutex"
        );
        self.audio_cb_freed = true;
        self.push(FreeAudioCb);
    }
    fn unlock_audio_cb(&mut self) {
        assert!(self.audio_cb_locked);
        self.audio_cb_locked = false;
        self.push(UnlockAudioCb);
    }
    fn lock_caption_cb(&mut self) {
        self.unlocked(LockCaptionCb);
        self.caption_cb_locked = true;
    }
    fn free_caption_cb_list(&mut self) {
        assert!(
            self.caption_cb_locked,
            "caption_cb_list freed outside caption_cb_mutex"
        );
        self.caption_cb_freed = true;
        self.push(FreeCaptionCb);
    }
    fn unlock_caption_cb(&mut self) {
        assert!(self.caption_cb_locked);
        self.caption_cb_locked = false;
        self.push(UnlockCaptionCb);
    }
    fn info_type(&mut self) -> u32 {
        let source_type = self.source_type;
        self.push(Type);
        source_type
    }
    fn transition_clear(&mut self) {
        self.unlocked(TransitionClear);
    }
    fn lock_audio_sources(&mut self) {
        self.unlocked(LockAudioSources);
        self.audio_sources_locked = true;
    }
    fn has_prev_next(&mut self) -> bool {
        self.list_event(HasPrevNext);
        self.list.prev_next[self.me].is_some()
    }
    fn unlink(&mut self) {
        self.list_event(Unlink);
        let next = self.list.next[self.me];
        match self.list.prev_next[self.me].expect("a link to unlink from") {
            PrevNext::Head => self.list.first = next,
            PrevNext::NextOf(previous) => self.list.next[previous] = next,
        }
    }
    fn has_next(&mut self) -> bool {
        self.list_event(HasNext);
        self.list.next[self.me].is_some()
    }
    fn link_next_back(&mut self) {
        self.list_event(LinkNextBack);
        let next = self.list.next[self.me].expect("a next source");
        self.list.prev_next[next] = self.list.prev_next[self.me];
    }
    fn unlock_audio_sources(&mut self) {
        assert!(self.audio_sources_locked);
        self.audio_sources_locked = false;
        self.push(UnlockAudioSources);
    }
    fn has_filter_parent(&mut self) -> bool {
        self.unlocked(HasFilterParent);
        self.filter_parent
    }
    fn remove_from_parent(&mut self) {
        assert!(self.filter_parent);
        self.unlocked(RemoveFromParent);
    }
    fn has_filters(&mut self) -> bool {
        self.unlocked(HasFilters);
        self.filters != 0
    }
    fn remove_first_filter(&mut self) {
        assert!(self.filters != 0, "array[0] of an empty chain");
        self.filters -= 1;
        self.unlocked(RemoveFirstFilter);
    }
    fn remove_uuid(&mut self) {
        self.unlocked(RemoveUuid);
    }
    fn is_private(&mut self) -> bool {
        let private = self.private;
        self.unlocked(Private);
        private
    }
    fn canvas_remove(&mut self) {
        self.unlocked(CanvasRemove);
    }
    fn remove_name(&mut self) {
        self.unlocked(RemoveName);
    }
    fn has_canvas(&mut self) -> bool {
        let canvas = self.canvas;
        self.unlocked(HasCanvas);
        canvas
    }
    fn release_weak_canvas(&mut self) {
        assert!(self.canvas, "obs_weak_canvas_release() of no canvas");
        self.unlocked(ReleaseWeakCanvas);
    }
    fn clear_canvas(&mut self) {
        self.canvas = false;
        self.unlocked(ClearCanvas);
    }
    fn profiler_remove(&mut self) {
        self.unlocked(ProfilerRemove);
    }
    fn queue_defer(&mut self) {
        self.unlocked(QueueDefer);
    }
}

/// The events of a source that is not audio, not a transition, off the
/// list, with no parent, filters or canvas, from the type check on.
const TAIL_PUBLIC: &[Event] = &[
    LockAudioSources,
    HasPrevNext,
    UnlockAudioSources,
    HasFilterParent,
    HasFilters,
    RemoveUuid,
    Private,
    Flags,
    RemoveName,
    ProfilerRemove,
    QueueDefer,
];

fn run(mut model: Model) -> Model {
    destroy(&mut model);
    assert!(!model.audio_cb_locked && !model.caption_cb_locked && !model.audio_sources_locked);
    model
}

#[test]
fn public_input_in_the_c_order() {
    let model = run(Model::new());
    let mut expected = vec![
        Valid,
        SetDestroying,
        Flags,
        LockCaptionCb,
        FreeCaptionCb,
        UnlockCaptionCb,
        Type,
    ];
    expected.extend_from_slice(TAIL_PUBLIC);
    assert_eq!(model.events, expected);
    assert!(model.destroying);
    assert!(model.caption_cb_freed);
    assert!(!model.audio_cb_freed);
}

#[test]
fn an_invalid_source_returns() {
    let mut model = Model::new();
    model.valid = false;
    let model = run(model);
    assert_eq!(model.events, [Valid]);
    assert!(!model.destroying);
}

#[test]
fn a_second_destroy_logs_and_returns() {
    let mut model = Model::new();
    model.destroying = true;
    model.flags = OBS_SOURCE_AUDIO;
    model.filters = 2;
    let model = run(model);
    assert_eq!(model.events, [Valid, SetDestroying, LogDouble]);
    assert_eq!(model.filters, 2);
    assert!(!model.caption_cb_freed);
}

#[test]
fn an_audio_source_frees_its_audio_callbacks_first() {
    let mut model = Model::new();
    model.flags = OBS_SOURCE_AUDIO;
    let model = run(model);
    assert_eq!(
        model.events[..10],
        [
            Valid,
            SetDestroying,
            Flags,
            LockAudioCb,
            FreeAudioCb,
            UnlockAudioCb,
            LockCaptionCb,
            FreeCaptionCb,
            UnlockCaptionCb,
            Type,
        ]
    );
    assert!(model.audio_cb_freed && model.caption_cb_freed);
}

#[test]
fn a_transition_is_cleared() {
    let mut model = Model::new();
    model.source_type = OBS_SOURCE_TYPE_TRANSITION;
    let model = run(model);
    let at = model.events.iter().position(|e| *e == Type).unwrap();
    assert_eq!(model.events[at + 1], TransitionClear);
    assert_eq!(model.events[at + 2], LockAudioSources);
    for other in [0, 1, 3, 4, u32::MAX] {
        let mut model = Model::new();
        model.source_type = other;
        assert_eq!(run(model).count(TransitionClear), 0, "type {other}");
    }
}

#[test]
fn the_audio_list_is_unlinked_from_anywhere() {
    for linked in 1..=4 {
        for me in 0..linked {
            let mut model = Model::new();
            model.flags = OBS_SOURCE_AUDIO;
            model.list = List::linked(linked, linked);
            model.me = me;
            let model = run(model);
            let mut expected: Vec<usize> = (0..linked).collect();
            expected.retain(|source| *source != me);
            assert_eq!(model.list.order(), expected, "{me} of {linked}");
            model.list.assert_consistent();
            let at = model
                .events
                .iter()
                .position(|e| *e == LockAudioSources)
                .unwrap();
            let last = me + 1 == linked;
            let steps: &[Event] = if last {
                &[
                    LockAudioSources,
                    HasPrevNext,
                    Unlink,
                    HasNext,
                    UnlockAudioSources,
                ]
            } else {
                &[
                    LockAudioSources,
                    HasPrevNext,
                    Unlink,
                    HasNext,
                    LinkNextBack,
                    UnlockAudioSources,
                ]
            };
            assert_eq!(
                model.events[at..at + steps.len()],
                *steps,
                "{me} of {linked}"
            );
        }
    }
}

#[test]
fn a_source_off_the_list_leaves_it_alone() {
    // An audio source that never went on the list (its init failed), and
    // a source that is not audio, beside a list of two.
    for flags in [OBS_SOURCE_AUDIO, 0] {
        let mut model = Model::new();
        model.flags = flags;
        model.list = List::linked(3, 2);
        model.me = 2;
        let before = model.list.clone();
        let model = run(model);
        assert_eq!(model.list, before);
        assert_eq!(model.count(Unlink), 0);
        assert_eq!(model.count(HasPrevNext), 1);
    }
}

#[test]
fn a_filter_leaves_its_parent_without_a_release() {
    let mut model = Model::new();
    model.filter_parent = true;
    let model = run(model);
    let at = model
        .events
        .iter()
        .position(|e| *e == HasFilterParent)
        .unwrap();
    assert_eq!(
        model.events[at..at + 3],
        [HasFilterParent, RemoveFromParent, HasFilters]
    );
    assert_eq!(model.count(RemoveFromParent), 1);
}

#[test]
fn every_filter_is_removed_first_each_time() {
    for filters in 0..=5 {
        let mut model = Model::new();
        model.filters = filters;
        let model = run(model);
        assert_eq!(model.filters, 0);
        assert_eq!(model.count(RemoveFirstFilter), filters);
        // The count is read before each removal and once more.
        assert_eq!(model.count(HasFilters), filters + 1);
        let at = model.events.iter().position(|e| *e == HasFilters).unwrap();
        for step in 0..filters {
            assert_eq!(model.events[at + 2 * step], HasFilters);
            assert_eq!(model.events[at + 2 * step + 1], RemoveFirstFilter);
        }
        assert_eq!(model.events[at + 2 * filters], HasFilters);
        assert_eq!(model.events[at + 2 * filters + 1], RemoveUuid);
    }
}

#[test]
fn the_filter_count_is_read_again_each_time() {
    // A removal that also takes another filter (a filter_remove callback
    // releasing one), and one that adds one back.
    let mut model = Model::new();
    model.filters = 3;
    // The first RemoveFirstFilter is event 13 of a public input with no
    // parent: Valid, SetDestroying, Flags, 3 caption, Type, 3 list,
    // HasFilterParent, HasFilters, RemoveFirstFilter.
    model.changes = vec![Change {
        at: 13,
        filters: Some(0),
        ..Change::default()
    }];
    let model = run(model);
    assert_eq!(model.count(RemoveFirstFilter), 1);
    assert_eq!(model.count(HasFilters), 2);

    let mut model = Model::new();
    model.filters = 1;
    model.changes = vec![Change {
        at: 13,
        filters: Some(2),
        ..Change::default()
    }];
    let model = run(model);
    assert_eq!(model.count(RemoveFirstFilter), 3);
    assert_eq!(model.count(HasFilters), 4);
}

#[test]
fn a_public_source_leaves_its_canvas_or_the_name_list() {
    let mut model = Model::new();
    model.flags = OBS_SOURCE_REQUIRES_CANVAS;
    model.canvas = true;
    let model = run(model);
    let at = model.events.iter().position(|e| *e == RemoveUuid).unwrap();
    assert_eq!(
        model.events[at..],
        [
            RemoveUuid,
            Private,
            Flags,
            CanvasRemove,
            ProfilerRemove,
            QueueDefer
        ]
    );
    // A public source never drops a canvas it keeps.
    assert!(model.canvas);
    assert_eq!(model.count(HasCanvas), 0);

    let mut model = Model::new();
    model.canvas = true;
    let model = run(model);
    let at = model.events.iter().position(|e| *e == RemoveUuid).unwrap();
    assert_eq!(
        model.events[at..],
        [
            RemoveUuid,
            Private,
            Flags,
            RemoveName,
            ProfilerRemove,
            QueueDefer
        ]
    );
}

#[test]
fn a_private_source_gives_back_its_weak_canvas() {
    for flags in [0, OBS_SOURCE_REQUIRES_CANVAS] {
        let mut model = Model::new();
        model.private = true;
        model.flags = flags;
        model.canvas = true;
        let model = run(model);
        let at = model.events.iter().position(|e| *e == RemoveUuid).unwrap();
        assert_eq!(
            model.events[at..],
            [
                RemoveUuid,
                Private,
                HasCanvas,
                ReleaseWeakCanvas,
                ClearCanvas,
                ProfilerRemove,
                QueueDefer
            ]
        );
        assert!(!model.canvas);

        let mut model = Model::new();
        model.private = true;
        model.flags = flags;
        let model = run(model);
        let at = model.events.iter().position(|e| *e == RemoveUuid).unwrap();
        assert_eq!(
            model.events[at..],
            [RemoveUuid, Private, HasCanvas, ProfilerRemove, QueueDefer]
        );
    }
}

#[test]
fn the_flags_type_privacy_and_canvas_are_read_when_used() {
    // The flags change after the audio check: the canvas check sees the
    // new ones.
    let mut model = Model::new();
    model.changes = vec![Change {
        at: 3,
        flags: Some(OBS_SOURCE_REQUIRES_CANVAS),
        ..Change::default()
    }];
    let model = run(model);
    assert_eq!(model.count(CanvasRemove), 1);
    assert_eq!(model.count(LockAudioCb), 0);

    // ... and the other way round.
    let mut model = Model::new();
    model.flags = OBS_SOURCE_AUDIO | OBS_SOURCE_REQUIRES_CANVAS;
    model.changes = vec![Change {
        at: 3,
        flags: Some(0),
        ..Change::default()
    }];
    let model = run(model);
    assert_eq!(model.count(LockAudioCb), 1);
    assert_eq!(model.count(RemoveName), 1);

    // The type changes while the caption list is freed.
    let mut model = Model::new();
    model.changes = vec![Change {
        at: 5,
        source_type: Some(OBS_SOURCE_TYPE_TRANSITION),
        ..Change::default()
    }];
    assert_eq!(run(model).count(TransitionClear), 1);

    // The parent goes before it is read, and the privacy and canvas change
    // while the UUID is removed.
    let mut model = Model::new();
    model.filter_parent = true;
    model.canvas = false;
    model.changes = vec![
        Change {
            at: 2,
            filter_parent: Some(false),
            ..Change::default()
        },
        Change {
            at: 13,
            private: Some(true),
            canvas: Some(true),
            ..Change::default()
        },
    ];
    let model = run(model);
    assert_eq!(model.count(RemoveFromParent), 0);
    assert_eq!(model.count(ReleaseWeakCanvas), 1);
}

/// What the C does with a source that does not change under it.
fn expected(model: &Model) -> Vec<Event> {
    let mut events = vec![Valid];
    if !model.valid {
        return events;
    }
    events.push(SetDestroying);
    if model.destroying {
        events.push(LogDouble);
        return events;
    }
    events.push(Flags);
    if model.flags & OBS_SOURCE_AUDIO != 0 {
        events.extend([LockAudioCb, FreeAudioCb, UnlockAudioCb]);
    }
    events.extend([LockCaptionCb, FreeCaptionCb, UnlockCaptionCb, Type]);
    if model.source_type == OBS_SOURCE_TYPE_TRANSITION {
        events.push(TransitionClear);
    }
    events.extend([LockAudioSources, HasPrevNext]);
    if model.list.prev_next[model.me].is_some() {
        events.extend([Unlink, HasNext]);
        if model.list.next[model.me].is_some() {
            events.push(LinkNextBack);
        }
    }
    events.extend([UnlockAudioSources, HasFilterParent]);
    if model.filter_parent {
        events.push(RemoveFromParent);
    }
    for _ in 0..model.filters {
        events.extend([HasFilters, RemoveFirstFilter]);
    }
    events.extend([HasFilters, RemoveUuid, Private]);
    if !model.private {
        events.push(Flags);
        events.push(if model.flags & OBS_SOURCE_REQUIRES_CANVAS != 0 {
            CanvasRemove
        } else {
            RemoveName
        });
    } else {
        events.push(HasCanvas);
        if model.canvas {
            events.extend([ReleaseWeakCanvas, ClearCanvas]);
        }
    }
    events.extend([ProfilerRemove, QueueDefer]);
    events
}

#[test]
fn every_combination() {
    // valid, destroying, audio, requires canvas, transition, list place
    // (off, alone, head, middle, tail), parent, filters 0..=2, private,
    // canvas.
    let mut runs = 0;
    for bits in 0..1u32 << 9 {
        let bit = |n: u32| bits & (1 << n) != 0;
        for place in 0..5 {
            for filters in 0..=2 {
                let mut model = Model::new();
                model.valid = !bit(0);
                model.destroying = bit(1);
                model.flags = (if bit(2) { OBS_SOURCE_AUDIO } else { 0 })
                    | (if bit(3) {
                        OBS_SOURCE_REQUIRES_CANVAS
                    } else {
                        0
                    });
                model.source_type = if bit(4) {
                    OBS_SOURCE_TYPE_TRANSITION
                } else {
                    3
                };
                model.filter_parent = bit(5);
                model.private = bit(6);
                model.canvas = bit(7);
                // Bit 8: another flag beside the two read.
                if bit(8) {
                    model.flags |= 1;
                }
                model.filters = filters;
                (model.list, model.me) = match place {
                    0 => (List::linked(3, 2), 2),
                    1 => (List::linked(1, 1), 0),
                    2 => (List::linked(3, 3), 0),
                    3 => (List::linked(3, 3), 1),
                    _ => (List::linked(3, 3), 2),
                };
                let want = expected(&model);
                let before = model.list.clone();
                let after = run(model.clone());
                assert_eq!(after.events, want, "{model:?}");
                if want.contains(&Unlink) {
                    assert!(!after.list.order().contains(&model.me));
                    after.list.assert_consistent();
                } else {
                    assert_eq!(after.list, before);
                }
                runs += 1;
            }
        }
    }
    assert_eq!(runs, 512 * 5 * 3);
}
