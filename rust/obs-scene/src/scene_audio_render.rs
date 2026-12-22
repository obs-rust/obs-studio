//! `scene_audio_render()` of `obs-scenes-audio-render.c.h`: the scene and
//! group source types' `.audio_render` (#7333).
//!
//! The render takes the scene's audio lock and walks its items twice, from
//! `first_item`, in batches of [`BATCH`] items.
//!
//! The first walk finds the tick's timestamp. For each item of a batch it
//! reads, in list order, which child is heard: the item's visibility, the
//! show transition's state only for a visible item, and, when the show
//! transition is not picked, the visibility again and the hide
//! transition's state only for a hidden item ([`audio_window::pick`]). Then,
//! item by item, it asks the picked child whether its audio is pending and,
//! when it is not, reads the visibility and (for a hidden item) the hide
//! transition again; an item counts when its child is not pending and it
//! is visible or hiding ([`audio_window::counts`]). Then it reads the
//! counted children's timestamps, in order, and folds them into the
//! earliest non-zero one ([`audio_window::earliest_batch`]); a batch with
//! none counted leaves the silent flag as it was.
//!
//! A silent scene (no timestamp) runs every item's pending audio actions
//! (`process_all_audio_actions()`), drops the lock and returns false.
//!
//! Otherwise the second walk picks the children again, the same way, and
//! for each item in order applies its volume actions for the tick
//! (`apply_scene_item_volume()`, which fills the volume buffer when an
//! action falls in the tick), asks the child whether it is pending, reads
//! its timestamp when it is not, and, when it is neither pending nor given
//! a volume buffer, reads the visibility and the hide transition as the
//! first walk did. When the window says so ([`audio_window::item_mix`]),
//! the child's audio is mixed from the window's frame into the output.
//! Then the timestamp is written, the lock dropped, and the render returns
//! true.
//!
//! The safe core decides the order, the batches and the branches; the
//! window decisions are [`audio_window`]'s, called directly. C keeps the
//! scenes', items' and sources' fields, the lock, the volume buffer,
//! `apply_scene_item_volume()`, `process_all_audio_actions()`, the source
//! audio calls and the mixing (`obs_source_get_audio_mix()` and the mix
//! and channel loops over `obs_scene_audio_mix_planes()`) behind
//! [`AudioRender`]. No intentional differences.

use crate::audio_window::{self, Child, CountInput, PickInput};

/// `SCENE_AUDIO_BATCH_SIZE`: the items read per batch.
pub const BATCH: usize = 64;

/// The fields and calls of the render.
pub trait AudioRender {
    /// A scene (or a group's scene).
    type Scene: Copy;
    /// A scene item.
    type Item: Copy;
    /// A child source of an item: its source or one of its transitions.
    type Source: Copy;

    /// `pthread_mutex_lock(&scene->audio_mutex)`.
    fn audio_lock(&mut self, scene: Self::Scene);
    /// `pthread_mutex_unlock(&scene->audio_mutex)`.
    fn audio_unlock(&mut self, scene: Self::Scene);
    /// `scene->first_item`, `None` for NULL.
    fn first_item(&mut self, scene: Self::Scene) -> Option<Self::Item>;
    /// `item->next`, `None` for NULL.
    fn next(&mut self, item: Self::Item) -> Option<Self::Item>;
    /// `os_atomic_load_bool(&item->visible)`.
    fn visible(&mut self, item: Self::Item) -> bool;
    /// `scene_transition_active(item->show_transition)`.
    fn show_active(&mut self, item: Self::Item) -> bool;
    /// `scene_transition_active(item->hide_transition)`.
    fn hide_active(&mut self, item: Self::Item) -> bool;
    /// `item->source`, `item->show_transition` or `item->hide_transition`.
    fn child_source(&mut self, item: Self::Item, child: Child) -> Self::Source;
    /// `obs_source_audio_pending(source)`.
    fn audio_pending(&mut self, source: Self::Source) -> bool;
    /// `obs_source_get_audio_timestamp(source)`.
    fn audio_timestamp(&mut self, source: Self::Source) -> u64;
    /// `process_all_audio_actions(item, sample_rate)`.
    fn process_all_audio_actions(&mut self, item: Self::Item, sample_rate: usize);
    /// `apply_scene_item_volume(item, buf, timestamp, sample_rate)`, with
    /// the render's volume buffer.
    fn apply_volume(&mut self, item: Self::Item, timestamp: u64, sample_rate: usize) -> bool;
    /// `obs_source_get_audio_mix(source, &child_audio)`, then the asked-for
    /// mixes' channels added into the output from frame `pos` for `count`
    /// frames (`obs_scene_audio_mix_planes()`, with the volume buffer when
    /// `apply_buf`, skipped for duplicated audio).
    fn mix(&mut self, source: Self::Source, pos: usize, count: usize, apply_buf: bool);
    /// `*ts_out = timestamp`.
    fn set_ts_out(&mut self, timestamp: u64);
}

/// The reads of `audio_window_pick_collect()`: the visibility, the show
/// transition only for a visible item, and, when the show transition is not
/// running, the visibility again and the hide transition only for a hidden
/// item (the old `visible && active(show) ? show : !visible &&
/// active(hide) ? hide : source`).
fn pick_collect<T: AudioRender>(t: &mut T, item: T::Item) -> PickInput {
    let mut input = PickInput {
        visible: t.visible(item),
        ..PickInput::default()
    };
    if input.visible {
        input.show_active = t.show_active(item);
    }
    if !input.show_active {
        input.visible = t.visible(item);
        if !input.visible {
            input.hide_active = t.hide_active(item);
        }
    }
    input
}

/// The reads of `audio_window_heard()`: the visibility, and the hide
/// transition only for a hidden item (the old `item->visible ||
/// active(hide)`).
fn heard<T: AudioRender>(t: &mut T, item: T::Item) -> (bool, bool) {
    let visible = t.visible(item);
    let hide_active = !visible && t.hide_active(item);
    (visible, hide_active)
}

/// One batch of up to [`BATCH`] items from `item` on, with each one's pick
/// read: the items (the first `n` slots, `Some`), their picked children,
/// and the item after the batch with `n`. The batch lives on the stack, so
/// the render allocates nothing on the audio thread (#7447).
fn collect_batch<T: AudioRender>(
    t: &mut T,
    mut item: Option<T::Item>,
    items: &mut [Option<T::Item>; BATCH],
    children: &mut [Child; BATCH],
) -> (Option<T::Item>, usize) {
    let mut picks = [PickInput::default(); BATCH];
    let mut n = 0;
    while let Some(it) = item {
        if n == BATCH {
            break;
        }
        picks[n] = pick_collect(t, it);
        items[n] = Some(it);
        n += 1;
        item = t.next(it);
    }
    audio_window::pick_batch(&picks[..n], &mut children[..n]);
    (item, n)
}

/// `scene_audio_render(scene, ts_out, audio_output, mixers, channels,
/// sample_rate)`: the mixers, channels and output are the adapter's.
pub fn audio_render<T: AudioRender>(t: &mut T, scene: T::Scene, sample_rate: usize) -> bool {
    let mut timestamp: u64 = 0;
    let mut silent = true;
    let mut items: [Option<T::Item>; BATCH] = [None; BATCH];
    let mut sources: [Option<T::Source>; BATCH] = [None; BATCH];
    let mut children = [Child::Source; BATCH];

    t.audio_lock(scene);

    let mut item = t.first_item(scene);
    while item.is_some() {
        let n;
        (item, n) = collect_batch(t, item, &mut items, &mut children);

        let mut counts = [CountInput::default(); BATCH];
        for (i, &it) in items[..n].iter().flatten().enumerate() {
            let source = t.child_source(it, children[i]);
            let pending = t.audio_pending(source);
            let (visible, hide_active) = if pending {
                (false, false)
            } else {
                heard(t, it)
            };
            sources[i] = Some(source);
            counts[i] = CountInput {
                pending,
                visible,
                hide_active,
            };
        }

        let mut counted = [false; BATCH];
        audio_window::counts_batch(&counts[..n], &mut counted[..n]);

        let mut ts_batch = [0u64; BATCH];
        let mut ts_count = 0;
        for (i, &source) in sources[..n].iter().flatten().enumerate() {
            if counted[i] {
                ts_batch[ts_count] = t.audio_timestamp(source);
                ts_count += 1;
            }
        }
        if ts_count > 0 {
            (timestamp, silent) = audio_window::earliest_batch(timestamp, &ts_batch[..ts_count]);
        }
    }

    if silent {
        // just process all pending audio actions if no audio playing,
        // otherwise audio actions will just never be processed
        let mut item = t.first_item(scene);
        while let Some(it) = item {
            t.process_all_audio_actions(it, sample_rate);
            item = t.next(it);
        }

        t.audio_unlock(scene);
        return false;
    }

    let mut item = t.first_item(scene);
    while item.is_some() {
        let n;
        (item, n) = collect_batch(t, item, &mut items, &mut children);

        for (i, &it) in items[..n].iter().flatten().enumerate() {
            let source = t.child_source(it, children[i]);

            let apply_buf = t.apply_volume(it, timestamp, sample_rate);

            let pending = t.audio_pending(source);
            let source_ts = if pending {
                0
            } else {
                t.audio_timestamp(source)
            };

            let (visible, hide_active) = if !pending && !apply_buf {
                heard(t, it)
            } else {
                (false, false)
            };

            let Some(window) = audio_window::item_mix(
                pending,
                source_ts,
                timestamp,
                sample_rate as u64,
                apply_buf,
                visible,
                hide_active,
            ) else {
                continue;
            };

            t.mix(source, window.pos, window.count, apply_buf);
        }
    }

    t.set_ts_out(timestamp);
    t.audio_unlock(scene);

    true
}
