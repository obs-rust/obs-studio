//! Tier 1 mirrors test_scene_audio_render.c through the safe core. The model
//! is a scene (an item list and its audio lock), its items (visibility, a
//! running show or hide transition, whether a volume action falls in the
//! tick) and their child sources (pending, timestamp). Every read and call
//! is logged in order, and the model checks that all of them run under the
//! audio lock. The mix is logged with the child, the window and whether the
//! volume buffer was applied; the real buffers, actions and locks stay
//! Tier 2 and Tier 3.

use obs_scene::audio_window::Child;
use obs_scene::scene_audio_render::{AudioRender, BATCH, audio_render};

const RATE: usize = 48_000;
const T0: u64 = 1_000_000_000;
const MS: u64 = 1_000_000;
const FRAMES: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Lock,
    Unlock,
    First,
    Next(usize),
    Visible(usize),
    ShowActive(usize),
    HideActive(usize),
    ChildOf(usize, Child),
    Pending(usize),
    Timestamp(usize),
    ProcessAll(usize),
    Volume(usize, u64),
    Mix {
        source: usize,
        pos: usize,
        count: usize,
        apply_buf: bool,
    },
    TsOut(u64),
}

#[derive(Clone, Copy, Debug, Default)]
struct Source {
    pending: bool,
    ts: u64,
}

#[derive(Clone, Copy, Debug)]
struct Item {
    visible: bool,
    show_active: bool,
    hide_active: bool,
    source: usize,
    show: usize,
    hide: usize,
    /// a volume action falls in the tick (apply_scene_item_volume() true)
    volume: bool,
}

#[derive(Default)]
struct Model {
    items: Vec<Item>,
    sources: Vec<Source>,
    locked: bool,
    log: Vec<Call>,
}

impl Model {
    fn source(&mut self, pending: bool, ts: u64) -> usize {
        self.sources.push(Source { pending, ts });
        self.sources.len() - 1
    }

    /// A visible item at the end of the list, with its own source and two
    /// idle transitions.
    fn item(&mut self, ts: u64) -> usize {
        let source = self.source(false, ts);
        let show = self.source(false, 0);
        let hide = self.source(false, 0);
        self.items.push(Item {
            visible: true,
            show_active: false,
            hide_active: false,
            source,
            show,
            hide,
            volume: false,
        });
        self.items.len() - 1
    }

    fn locked(&self, what: &str) {
        assert!(self.locked, "{what} outside the audio lock");
    }

    fn mixes(&self) -> Vec<Call> {
        self.log
            .iter()
            .copied()
            .filter(|c| matches!(c, Call::Mix { .. }))
            .collect()
    }

    fn render(&mut self) -> bool {
        let ret = audio_render(self, (), RATE);
        assert!(!self.locked, "the render returned with the lock held");
        ret
    }
}

impl AudioRender for Model {
    type Scene = ();
    type Item = usize;
    type Source = usize;

    fn audio_lock(&mut self, _scene: ()) {
        assert!(!self.locked, "audio lock taken twice");
        self.locked = true;
        self.log.push(Call::Lock);
    }

    fn audio_unlock(&mut self, _scene: ()) {
        assert!(self.locked, "audio unlock without the lock");
        self.locked = false;
        self.log.push(Call::Unlock);
    }

    fn first_item(&mut self, _scene: ()) -> Option<usize> {
        self.locked("first_item");
        self.log.push(Call::First);
        (!self.items.is_empty()).then_some(0)
    }

    fn next(&mut self, item: usize) -> Option<usize> {
        self.locked("next");
        self.log.push(Call::Next(item));
        (item + 1 < self.items.len()).then_some(item + 1)
    }

    fn visible(&mut self, item: usize) -> bool {
        self.locked("visible");
        self.log.push(Call::Visible(item));
        self.items[item].visible
    }

    fn show_active(&mut self, item: usize) -> bool {
        self.locked("show transition");
        self.log.push(Call::ShowActive(item));
        self.items[item].show_active
    }

    fn hide_active(&mut self, item: usize) -> bool {
        self.locked("hide transition");
        self.log.push(Call::HideActive(item));
        self.items[item].hide_active
    }

    fn child_source(&mut self, item: usize, child: Child) -> usize {
        self.locked("child");
        self.log.push(Call::ChildOf(item, child));
        let it = self.items[item];
        match child {
            Child::Source => it.source,
            Child::Show => it.show,
            Child::Hide => it.hide,
        }
    }

    fn audio_pending(&mut self, source: usize) -> bool {
        self.locked("pending");
        self.log.push(Call::Pending(source));
        self.sources[source].pending
    }

    fn audio_timestamp(&mut self, source: usize) -> u64 {
        self.locked("timestamp");
        self.log.push(Call::Timestamp(source));
        self.sources[source].ts
    }

    fn process_all_audio_actions(&mut self, item: usize, sample_rate: usize) {
        self.locked("process_all_audio_actions");
        assert_eq!(sample_rate, RATE);
        self.log.push(Call::ProcessAll(item));
    }

    fn apply_volume(&mut self, item: usize, timestamp: u64, sample_rate: usize) -> bool {
        self.locked("apply_scene_item_volume");
        assert_eq!(sample_rate, RATE);
        self.log.push(Call::Volume(item, timestamp));
        self.items[item].volume
    }

    fn mix(&mut self, source: usize, pos: usize, count: usize, apply_buf: bool) {
        self.locked("mix");
        self.log.push(Call::Mix {
            source,
            pos,
            count,
            apply_buf,
        });
    }

    fn set_ts_out(&mut self, timestamp: u64) {
        self.locked("ts_out");
        self.log.push(Call::TsOut(timestamp));
    }
}

fn mix(source: usize, pos: usize, apply_buf: bool) -> Call {
    Call::Mix {
        source,
        pos,
        count: FRAMES - pos,
        apply_buf,
    }
}

#[test]
fn pending_scene_is_silent_and_runs_actions() {
    let mut m = Model::default();
    let a = m.item(T0);
    let b = m.item(T0);
    let (sa, sb) = (m.items[a].source, m.items[b].source);
    m.sources[sa].pending = true;
    m.sources[sb].pending = true;
    assert!(!m.render());
    assert!(m.mixes().is_empty());
    assert!(!m.log.iter().any(|c| matches!(c, Call::TsOut(_))));
    assert_eq!(
        m.log[m.log.len() - 6..],
        [
            Call::First,
            Call::ProcessAll(a),
            Call::Next(a),
            Call::ProcessAll(b),
            Call::Next(b),
            Call::Unlock,
        ]
    );
    assert_eq!(m.log.last(), Some(&Call::Unlock));
}

#[test]
fn hidden_item_alone_is_silent() {
    let mut m = Model::default();
    let a = m.item(T0);
    m.items[a].visible = false;
    assert!(!m.render());
    assert!(m.mixes().is_empty());
}

#[test]
fn empty_scene_is_silent() {
    let mut m = Model::default();
    assert!(!m.render());
    assert_eq!(
        m.log,
        [Call::Lock, Call::First, Call::First, Call::Unlock].to_vec()
    );
}

#[test]
fn zero_timestamps_are_silent() {
    let mut m = Model::default();
    m.item(0);
    m.item(0);
    assert!(!m.render());
    assert!(m.mixes().is_empty());
}

#[test]
fn item_mixes_from_frame_zero() {
    let mut m = Model::default();
    let a = m.item(T0);
    assert!(m.render());
    assert_eq!(m.mixes(), [mix(m.items[a].source, 0, false)]);
    assert_eq!(m.log[m.log.len() - 2..], [Call::TsOut(T0), Call::Unlock]);
}

#[test]
fn earliest_timestamp_and_late_starts() {
    let mut m = Model::default();
    let late = m.item(T0 + 10 * MS);
    let past = m.item(T0 + 30 * MS);
    let early = m.item(T0);
    assert!(m.render());
    assert_eq!(
        m.mixes(),
        [
            mix(m.items[late].source, 480, false),
            mix(m.items[early].source, 0, false),
        ]
    );
    let _ = past;
    assert!(m.log.contains(&Call::TsOut(T0)));
}

#[test]
fn hidden_items_and_transitions() {
    let mut m = Model::default();
    let shown = m.item(T0);
    let hidden = m.item(T0 - 5 * MS);
    let hiding = m.item(T0);
    m.items[hidden].visible = false;
    m.items[hiding].visible = false;
    let hide_tr = m.items[hiding].hide;
    m.sources[hide_tr].ts = T0 + 10 * MS;

    // no transition running: the shown source only, at T0
    assert!(m.render());
    assert_eq!(m.mixes(), [mix(m.items[shown].source, 0, false)]);
    assert!(m.log.contains(&Call::TsOut(T0)));

    // the show transition runs: heard instead of the source
    m.log.clear();
    m.items[shown].show_active = true;
    let show_tr = m.items[shown].show;
    m.sources[show_tr].ts = T0;
    assert!(m.render());
    assert_eq!(m.mixes(), [mix(show_tr, 0, false)]);
    m.items[shown].show_active = false;

    // the hide transition runs: hiding heard through it, from its frame
    m.log.clear();
    m.items[hiding].hide_active = true;
    assert!(m.render());
    assert_eq!(
        m.mixes(),
        [
            mix(m.items[shown].source, 0, false),
            mix(hide_tr, 480, false)
        ]
    );

    // shown hidden too: the hide transition sets the tick
    m.log.clear();
    m.items[shown].visible = false;
    assert!(m.render());
    assert_eq!(m.mixes(), [mix(hide_tr, 0, false)]);
    assert!(m.log.contains(&Call::TsOut(T0 + 10 * MS)));
}

#[test]
fn volume_buffer_mixes_and_skips_the_heard_reads() {
    let mut m = Model::default();
    let a = m.item(T0);
    let b = m.item(T0);
    m.items[a].volume = true;
    assert!(m.render());
    assert_eq!(
        m.mixes(),
        [
            mix(m.items[a].source, 0, true),
            mix(m.items[b].source, 0, false)
        ]
    );
    // the second walk: a's volume, pending and timestamp, then its mix with
    // no visibility read; b's visibility is read again
    let second = m
        .log
        .iter()
        .rposition(|c| *c == Call::First)
        .expect("second walk");
    let (sa, sb) = (m.items[a].source, m.items[b].source);
    assert_eq!(
        m.log[second..],
        [
            Call::First,
            Call::Visible(a),
            Call::ShowActive(a),
            Call::Visible(a),
            Call::Next(a),
            Call::Visible(b),
            Call::ShowActive(b),
            Call::Visible(b),
            Call::Next(b),
            Call::ChildOf(a, Child::Source),
            Call::Volume(a, T0),
            Call::Pending(sa),
            Call::Timestamp(sa),
            mix(sa, 0, true),
            Call::ChildOf(b, Child::Source),
            Call::Volume(b, T0),
            Call::Pending(sb),
            Call::Timestamp(sb),
            Call::Visible(b),
            mix(sb, 0, false),
            Call::TsOut(T0),
            Call::Unlock,
        ]
    );
}

#[test]
fn a_hidden_item_with_a_volume_action_mixes() {
    let mut m = Model::default();
    let a = m.item(T0);
    let b = m.item(T0);
    m.items[b].visible = false;
    m.items[b].volume = true;
    assert!(m.render());
    assert_eq!(
        m.mixes(),
        [
            mix(m.items[a].source, 0, false),
            mix(m.items[b].source, 0, true)
        ]
    );
}

#[test]
fn a_pending_child_is_not_mixed_nor_timed() {
    let mut m = Model::default();
    let a = m.item(T0);
    let b = m.item(T0);
    let sb = m.items[b].source;
    m.sources[sb].pending = true;
    assert!(m.render());
    assert_eq!(m.mixes(), [mix(m.items[a].source, 0, false)]);
    assert!(!m.log.contains(&Call::Timestamp(sb)));
}

#[test]
fn first_walk_reads_in_the_original_order() {
    let mut m = Model::default();
    let a = m.item(T0);
    let b = m.item(T0 + 10 * MS);
    m.items[b].visible = false;
    m.items[b].hide_active = true;
    let (sa, hb) = (m.items[a].source, m.items[b].hide);
    m.sources[hb].ts = T0 + 10 * MS;
    assert!(m.render());
    let second = m
        .log
        .iter()
        .rposition(|c| *c == Call::First)
        .expect("second walk");
    assert_eq!(
        m.log[..second],
        [
            Call::Lock,
            Call::First,
            // picks: a visible (show idle, visible read again), b hidden
            Call::Visible(a),
            Call::ShowActive(a),
            Call::Visible(a),
            Call::Next(a),
            Call::Visible(b),
            Call::Visible(b),
            Call::HideActive(b),
            Call::Next(b),
            // pending and heard, item by item
            Call::ChildOf(a, Child::Source),
            Call::Pending(sa),
            Call::Visible(a),
            Call::ChildOf(b, Child::Hide),
            Call::Pending(hb),
            Call::Visible(b),
            Call::HideActive(b),
            // the counted timestamps
            Call::Timestamp(sa),
            Call::Timestamp(hb),
        ]
    );
}

#[test]
fn more_than_one_batch() {
    let mut m = Model::default();
    let n = BATCH + 6;
    for i in 0..n {
        m.item(if i < BATCH { T0 + 10 * MS } else { T0 });
    }
    assert!(m.render());
    let mixes = m.mixes();
    assert_eq!(mixes.len(), n);
    for (i, c) in mixes.iter().enumerate() {
        let pos = if i < BATCH { 480 } else { 0 };
        assert_eq!(*c, mix(m.items[i].source, pos, false));
    }
    assert!(m.log.contains(&Call::TsOut(T0)));
    // the second batch's picks start after the first batch's timestamps
    let last_ts_of_first = m
        .log
        .iter()
        .position(|c| *c == Call::Timestamp(m.items[BATCH - 1].source))
        .expect("first batch timestamps");
    let first_pick_of_second = m
        .log
        .iter()
        .position(|c| *c == Call::Visible(BATCH))
        .expect("second batch");
    assert!(last_ts_of_first < first_pick_of_second);
    // and the first batch's 64 picks all come before its first pending read
    let first_pending = m
        .log
        .iter()
        .position(|c| matches!(c, Call::Pending(_)))
        .expect("pending");
    assert!(
        m.log[..first_pending]
            .iter()
            .filter(|c| matches!(c, Call::Next(_)))
            .count()
            == BATCH
    );
}

/// #7447: the render allocates nothing on the Rust heap, for an empty
/// scene, one batch, and several batches (the last one short), heard or
/// silent. The model's log has room reserved, so only the render counts.
#[test]
fn the_render_allocates_nothing() {
    let cases = [(0, T0), (16, T0), (150, T0), (150, 0)];
    let counted = cases.map(|(n, ts)| {
        let mut m = Model::default();
        for _ in 0..n {
            m.item(ts);
        }
        m.log.reserve(64 * 1024);
        let allocs = crate::obs_core::alloc_count::allocs_during(|| {
            m.render();
        });
        (n, ts, allocs)
    });
    assert_eq!(counted, cases.map(|(n, ts)| (n, ts, 0)));
}
