//! Tier 1: the view core (`obs_core::view`) against a recording host.
//!
//! The host keeps a view's channels, type and lock state and a source's
//! removed flag, and logs every step, so each case checks both the result
//! and the C's order of locks, references and activations.

use proptest::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use obs_core::view::{
    AUX_VIEW, Handle, Host, MAIN_VIEW, MAX_CHANNELS, State, add, add2, create, destroy,
    detach_outputs, enum_video_info, free, get_source, init, remove, render, set_source,
};

#[derive(Default)]
struct Fake {
    log: RefCell<Vec<String>>,
    channels: RefCell<HashMap<(Handle, usize), Handle>>,
    types: RefCell<HashMap<Handle, u32>>,
    locked: RefCell<HashMap<Handle, bool>>,
    removed: RefCell<Vec<Handle>>,
    dying: RefCell<Vec<Handle>>,
    mutex_fails: Cell<bool>,
    next_view: Cell<Handle>,
    main_info: Cell<Handle>,
    next_video: Cell<Handle>,
    mixes: RefCell<Vec<(Handle, Handle, Handle)>>,
    outputs: RefCell<Vec<Handle>>,
    output_videos: RefCell<HashMap<Handle, Handle>>,
    outputs_locked: Cell<bool>,
    encoders: RefCell<Vec<Handle>>,
    encoder_media: RefCell<HashMap<Handle, Handle>>,
    encoder_fps_override: RefCell<HashMap<Handle, Handle>>,
    encoders_locked: Cell<bool>,
    mixes_locked: Cell<bool>,
    channel_reads: Cell<usize>,
    fill_on_render: Cell<Option<(Handle, usize, Handle)>>,
}

impl Fake {
    fn new() -> Self {
        let f = Self::default();
        f.next_view.set(0x1000);
        f.next_video.set(0x9000);
        f
    }

    fn push(&self, s: impl Into<String>) {
        self.log.borrow_mut().push(s.into());
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.log.borrow_mut())
    }

    fn get(&self, v: Handle, ch: usize) -> Handle {
        *self.channels.borrow().get(&(v, ch)).unwrap_or(&0)
    }

    fn view(&self) -> Handle {
        let v = create(self);
        assert_ne!(v, 0);
        self.take();
        v
    }
}

impl Host for Fake {
    fn alloc_view(&self) -> Handle {
        let v = self.next_view.get();
        self.next_view.set(v + 0x100);
        self.push(format!("alloc {v:#x}"));
        v
    }
    fn free_view(&self, view: Handle) {
        self.push(format!("free {view:#x}"));
    }
    fn mutex_init(&self, view: Handle) -> bool {
        self.push(format!("mutex_init {view:#x}"));
        !self.mutex_fails.get()
    }
    fn mutex_destroy(&self, view: Handle) {
        self.push(format!("mutex_destroy {view:#x}"));
    }
    fn state_init(&self, _view: Handle) {}
    fn state_free(&self, _view: Handle) {}
    fn lock(&self, view: Handle) {
        assert!(!self.locked.borrow().get(&view).copied().unwrap_or(false));
        self.locked.borrow_mut().insert(view, true);
        self.push("lock");
    }
    fn unlock(&self, view: Handle) {
        assert!(self.locked.borrow().get(&view).copied().unwrap_or(false));
        self.locked.borrow_mut().insert(view, false);
        self.push("unlock");
    }
    fn view_type(&self, view: Handle) -> u32 {
        *self.types.borrow().get(&view).unwrap_or(&0)
    }
    fn set_view_type(&self, view: Handle, view_type: u32) {
        self.types.borrow_mut().insert(view, view_type);
        self.push(format!("type {view_type}"));
    }
    fn channel(&self, view: Handle, channel: usize) -> Handle {
        self.channel_reads.set(self.channel_reads.get() + 1);
        self.get(view, channel)
    }
    fn set_channel(&self, view: Handle, channel: usize, source: Handle) {
        self.channels.borrow_mut().insert((view, channel), source);
        self.push(format!("set {channel} {source:#x}"));
    }
    fn clear_channels(&self, view: Handle) {
        self.channels.borrow_mut().retain(|k, _| k.0 != view);
        self.push("clear");
    }
    fn occupied_channels(&self, view: Handle) -> u64 {
        obs_core::view::occupied_mask(|i| self.get(view, i))
    }
    fn log_mutex_failed(&self) {
        self.push("log mutex");
    }
    fn source_get_ref(&self, source: Handle) -> Handle {
        self.push(format!("get_ref {source:#x}"));
        if source == 0 || self.dying.borrow().contains(&source) {
            0
        } else {
            source
        }
    }
    fn source_release(&self, source: Handle) {
        self.push(format!("release {source:#x}"));
    }
    fn source_activate(&self, source: Handle, view_type: u32) {
        self.push(format!("activate {source:#x} {view_type}"));
    }
    fn source_deactivate(&self, source: Handle, view_type: u32) {
        self.push(format!("deactivate {source:#x} {view_type}"));
    }
    fn source_video_render(&self, source: Handle) {
        self.push(format!("render {source:#x}"));
        if let Some((v, ch, s)) = self.fill_on_render.take() {
            self.channels.borrow_mut().insert((v, ch), s);
        }
    }
    fn source_removed(&self, source: Handle) -> bool {
        self.removed.borrow().contains(&source)
    }
    fn main_mix_info(&self) -> Handle {
        self.main_info.get()
    }
    fn mix_add(&self, view: Handle, ovi: Handle) -> Handle {
        self.push(format!("mix_add {view:#x} {ovi:#x}"));
        let video = self.next_video.get();
        self.next_video.set(video + 1);
        self.mixes.borrow_mut().push((view, ovi, video));
        video
    }
    fn mixes_lock(&self) {
        assert!(!self.mixes_locked.get());
        self.mixes_locked.set(true);
        self.push("mixes_lock");
    }
    fn mixes_unlock(&self) {
        assert!(self.mixes_locked.get());
        self.mixes_locked.set(false);
        self.push("mixes_unlock");
    }
    fn mix_count(&self) -> usize {
        self.mixes.borrow().len()
    }
    fn mix_view(&self, index: usize) -> Handle {
        self.mixes.borrow()[index].0
    }
    fn mix_clear_view(&self, index: usize) {
        self.mixes.borrow_mut()[index].0 = 0;
        self.push(format!("mix_clear {index}"));
    }
    fn mix_video(&self, index: usize) -> Handle {
        assert!(self.mixes_locked.get());
        self.mixes.borrow()[index].2
    }
    fn outputs_lock(&self) {
        assert!(!self.outputs_locked.get());
        assert!(!self.mixes_locked.get());
        self.outputs_locked.set(true);
        self.push("outputs_lock");
    }
    fn outputs_unlock(&self) {
        assert!(self.outputs_locked.get());
        self.outputs_locked.set(false);
        self.push("outputs_unlock");
    }
    fn output_first(&self) -> Handle {
        assert!(self.outputs_locked.get());
        self.outputs.borrow().first().copied().unwrap_or(0)
    }
    fn output_next(&self, output: Handle) -> Handle {
        assert!(self.outputs_locked.get());
        let outputs = self.outputs.borrow();
        let i = outputs.iter().position(|&o| o == output).unwrap();
        outputs.get(i + 1).copied().unwrap_or(0)
    }
    fn output_video(&self, output: Handle) -> Handle {
        assert!(self.outputs_locked.get());
        let _ = output;
        *self.output_videos.borrow().get(&output).unwrap_or(&0)
    }
    fn output_set_video(&self, output: Handle, video: Handle) {
        assert!(self.outputs_locked.get());
        self.output_videos.borrow_mut().insert(output, video);
        self.push(format!("output_set_video {output:#x} {video:#x}"));
    }
    fn encoders_lock(&self) {
        assert!(!self.encoders_locked.get());
        assert!(!self.outputs_locked.get());
        assert!(!self.mixes_locked.get());
        self.encoders_locked.set(true);
        self.push("encoders_lock");
    }
    fn encoders_unlock(&self) {
        assert!(self.encoders_locked.get());
        self.encoders_locked.set(false);
        self.push("encoders_unlock");
    }
    fn encoder_first(&self) -> Handle {
        assert!(self.encoders_locked.get());
        self.encoders.borrow().first().copied().unwrap_or(0)
    }
    fn encoder_next(&self, encoder: Handle) -> Handle {
        assert!(self.encoders_locked.get());
        let encoders = self.encoders.borrow();
        let i = encoders.iter().position(|&e| e == encoder).unwrap();
        encoders.get(i + 1).copied().unwrap_or(0)
    }
    fn encoder_media(&self, encoder: Handle) -> Handle {
        assert!(self.encoders_locked.get());
        *self.encoder_media.borrow().get(&encoder).unwrap_or(&0)
    }
    fn encoder_set_media(&self, encoder: Handle, media: Handle) {
        assert!(self.encoders_locked.get());
        self.encoder_media.borrow_mut().insert(encoder, media);
        self.push(format!("encoder_set_media {encoder:#x} {media:#x}"));
    }
    fn encoder_drop_fps_override(&self, encoder: Handle) {
        assert!(self.encoders_locked.get());
        self.encoder_fps_override.borrow_mut().remove(&encoder);
        self.push(format!("encoder_drop_fps_override {encoder:#x}"));
    }
    fn mix_info(&self, index: usize) -> Handle {
        self.mixes.borrow()[index].1
    }
}

// Tier 1 of the Rust-owned state, 1:1 with test/cmocka/test_view.c's cases:
// test_create_destroy (all channels empty), test_set_get_source,
// test_replace_and_clear, test_out_of_range_and_null, and test_view_independence
// (two views never share a channel or a type).

#[test]
fn state_create_destroy_is_empty() {
    let state = State::default();
    for channel in 0..MAX_CHANNELS {
        assert_eq!(state.channel(channel), 0);
    }
    assert_eq!(state.view_type(), 0);
}

#[test]
fn state_set_get_source() {
    let mut state = State::default();
    state.set_channel(3, 0xa0);
    assert_eq!(state.channel(3), 0xa0);
    assert_eq!(state.channel(2), 0);
}

#[test]
fn state_replace_and_clear() {
    let mut state = State::default();
    state.set_channel(0, 0xa0);
    state.set_channel(0, 0xb0);
    assert_eq!(state.channel(0), 0xb0);

    // The same source in two channels; clearing one keeps the other.
    state.set_channel(1, 0xb0);
    state.set_channel(0, 0);
    assert_eq!(state.channel(1), 0xb0);
    state.set_channel(1, 0);
    assert_eq!(state.channel(0), 0);
    assert_eq!(state.channel(1), 0);

    // Setting the source a channel already has keeps it.
    state.set_channel(5, 0xa0);
    state.set_channel(5, 0xa0);
    assert_eq!(state.channel(5), 0xa0);
}

#[test]
fn state_out_of_range_and_null() {
    let mut state = State::default();
    state.set_channel(MAX_CHANNELS, 0xa0);
    assert_eq!(state.channel(MAX_CHANNELS), 0);
    state.set_channel(0, 0);
    assert_eq!(state.channel(0), 0);
    state.set_channel(MAX_CHANNELS - 1, 0xb0);
    assert_eq!(state.channel(MAX_CHANNELS - 1), 0xb0);
}

#[test]
fn state_clear_channels() {
    let mut state = State::default();
    state.set_channel(0, 0xa0);
    state.set_channel(MAX_CHANNELS - 1, 0xb0);
    state.clear_channels();
    for channel in 0..MAX_CHANNELS {
        assert_eq!(state.channel(channel), 0);
    }
}

#[test]
fn state_views_are_independent() {
    let mut a = State::default();
    let mut b = State::default();
    a.set_channel(2, 0xa0);
    a.set_view_type(MAIN_VIEW);
    assert_eq!(b.channel(2), 0);
    assert_eq!(b.view_type(), 0);

    b.set_channel(2, 0xb0);
    b.set_view_type(AUX_VIEW);
    assert_eq!(a.channel(2), 0xa0);
    assert_eq!(a.view_type(), MAIN_VIEW);

    b.clear_channels();
    assert_eq!(a.channel(2), 0xa0);
}

#[test]
fn view_create_is_an_aux_view() {
    let h = Fake::new();
    let v = create(&h);
    assert_eq!(v, 0x1000);
    assert_eq!(h.take(), ["alloc 0x1000", "mutex_init 0x1000", "type 2"]);
    assert_eq!(h.view_type(v), AUX_VIEW);
}

#[test]
fn view_create_frees_when_the_mutex_fails() {
    let h = Fake::new();
    h.mutex_fails.set(true);
    assert_eq!(create(&h), 0);
    assert_eq!(
        h.take(),
        [
            "alloc 0x1000",
            "mutex_init 0x1000",
            "log mutex",
            "free 0x1000"
        ]
    );
}

#[test]
fn view_init_null_and_main() {
    let h = Fake::new();
    assert!(!init(&h, 0, MAIN_VIEW));
    assert!(h.take().is_empty());
    assert!(init(&h, 0x42, MAIN_VIEW));
    assert_eq!(h.take(), ["mutex_init 0x42", "type 1"]);
}

#[test]
fn view_set_source_order() {
    let h = Fake::new();
    let v = h.view();
    set_source(&h, v, 3, 0xa0);
    assert_eq!(
        h.take(),
        [
            "lock",
            "get_ref 0xa0",
            "set 3 0xa0",
            "unlock",
            "activate 0xa0 2"
        ]
    );
    set_source(&h, v, 3, 0xb0);
    assert_eq!(
        h.take(),
        [
            "lock",
            "get_ref 0xb0",
            "set 3 0xb0",
            "unlock",
            "activate 0xb0 2",
            "deactivate 0xa0 2",
            "release 0xa0",
        ]
    );
    set_source(&h, v, 3, 0);
    assert_eq!(
        h.take(),
        [
            "lock",
            "get_ref 0x0",
            "set 3 0x0",
            "unlock",
            "deactivate 0xb0 2",
            "release 0xb0",
        ]
    );
}

#[test]
fn view_set_source_that_is_being_destroyed_clears_the_channel() {
    let h = Fake::new();
    let v = h.view();
    set_source(&h, v, 0, 0xa0);
    h.take();
    h.dying.borrow_mut().push(0xb0);
    set_source(&h, v, 0, 0xb0);
    assert_eq!(h.get(v, 0), 0);
    assert_eq!(
        h.take(),
        [
            "lock",
            "get_ref 0xb0",
            "set 0 0x0",
            "unlock",
            "deactivate 0xa0 2",
            "release 0xa0",
        ]
    );
}

#[test]
fn view_channel_bounds_and_null() {
    let h = Fake::new();
    let v = h.view();
    set_source(&h, v, MAX_CHANNELS as u32, 0xa0);
    set_source(&h, 0, 0, 0xa0);
    assert_eq!(get_source(&h, v, MAX_CHANNELS as u32), 0);
    assert_eq!(get_source(&h, v, u32::MAX), 0);
    assert_eq!(get_source(&h, 0, 0), 0);
    render(&h, 0);
    remove(&h, 0);
    assert_eq!(add2(&h, 0, 0x5), 0);
    assert_eq!(add2(&h, v, 0), 0);
    free(&h, 0);
    destroy(&h, 0);
    assert!(h.take().is_empty());
    set_source(&h, v, MAX_CHANNELS as u32 - 1, 0xa0);
    assert_eq!(h.get(v, MAX_CHANNELS - 1), 0xa0);
}

#[test]
fn view_get_source_takes_a_reference_under_the_lock() {
    let h = Fake::new();
    let v = h.view();
    set_source(&h, v, 7, 0xa0);
    h.take();
    assert_eq!(get_source(&h, v, 7), 0xa0);
    assert_eq!(h.take(), ["lock", "get_ref 0xa0", "unlock"]);
    assert_eq!(get_source(&h, v, 8), 0);
    assert_eq!(h.take(), ["lock", "get_ref 0x0", "unlock"]);
}

#[test]
fn view_render_drops_removed_sources_without_deactivating() {
    let h = Fake::new();
    let v = h.view();
    set_source(&h, v, 1, 0xa0);
    set_source(&h, v, 4, 0xb0);
    h.take();
    h.removed.borrow_mut().push(0xa0);
    render(&h, v);
    assert_eq!(
        h.take(),
        ["lock", "release 0xa0", "set 1 0x0", "render 0xb0", "unlock"]
    );
    assert_eq!(h.get(v, 1), 0);
}

#[test]
fn view_free_and_destroy() {
    let h = Fake::new();
    let v = h.view();
    set_source(&h, v, 2, 0xa0);
    set_source(&h, v, 9, 0xb0);
    h.take();
    destroy(&h, v);
    assert_eq!(
        h.take(),
        [
            "deactivate 0xa0 2",
            "release 0xa0",
            "deactivate 0xb0 2",
            "release 0xb0",
            "clear",
            "mutex_destroy 0x1000",
            "free 0x1000",
        ]
    );
}

#[test]
fn detach_outputs_after_destroy() {
    let h = Fake::new();
    detach_outputs(&h, 0);
    assert_eq!(h.take(), ["mixes_lock", "mixes_unlock"]);
}

#[test]
fn detach_outputs_clears_each_matching_output_once() {
    let h = Fake::new();
    let a = h.view();
    let b = h.view();
    let va = add2(&h, a, 0x1);
    add2(&h, b, 0x2);
    let v3 = add2(&h, a, 0x3);
    *h.outputs.borrow_mut() = vec![0x10, 0x20, 0x30];
    h.output_videos.borrow_mut().insert(0x10, v3);
    h.output_videos.borrow_mut().insert(0x20, 0x99);
    h.output_videos.borrow_mut().insert(0x30, va);
    h.take();

    detach_outputs(&h, a);
    assert_eq!(
        h.take(),
        [
            "mixes_lock",
            "mixes_unlock",
            "outputs_lock",
            "output_set_video 0x10 0x0",
            "output_set_video 0x30 0x0",
            "outputs_unlock",
            "encoders_lock",
            "encoders_unlock",
        ]
    );
    // The cleared outputs no longer hold a video of the view.
    detach_outputs(&h, a);
    assert_eq!(
        h.take(),
        [
            "mixes_lock",
            "mixes_unlock",
            "outputs_lock",
            "outputs_unlock",
            "encoders_lock",
            "encoders_unlock",
        ]
    );
}

#[test]
fn detach_outputs_ignores_null_and_missing_matches() {
    let h = Fake::new();
    let a = h.view();
    add2(&h, a, 0x1);
    // A mix without a video is never collected.
    h.mixes.borrow_mut()[0].2 = 0;
    *h.outputs.borrow_mut() = vec![0x10, 0x20];
    h.output_videos.borrow_mut().insert(0x10, 0x77);
    h.output_videos.borrow_mut().insert(0x20, 0x78);
    h.take();

    // No mix video is collected, so the outputs lock is skipped even though
    // the output list is not empty.
    detach_outputs(&h, a);
    assert_eq!(h.take(), ["mixes_lock", "mixes_unlock"]);
}

#[test]
fn detach_outputs_without_mixes_skips_the_outputs_lock() {
    let h = Fake::new();
    let a = h.view();
    *h.outputs.borrow_mut() = vec![0x10];
    h.take();
    detach_outputs(&h, a);
    assert_eq!(h.take(), ["mixes_lock", "mixes_unlock"]);
}

#[test]
fn detach_outputs_null_view_matches_null_mixes() {
    let h = Fake::new();
    let a = h.view();
    let v = add2(&h, a, 0x1);
    // A mix whose view was cleared (NULL) is matched by the NULL view.
    h.mixes.borrow_mut()[0].0 = 0;
    *h.outputs.borrow_mut() = vec![0x10];
    h.output_videos.borrow_mut().insert(0x10, v);
    h.take();
    detach_outputs(&h, 0);
    assert_eq!(
        h.take(),
        [
            "mixes_lock",
            "mixes_unlock",
            "outputs_lock",
            "output_set_video 0x10 0x0",
            "outputs_unlock",
            "encoders_lock",
            "encoders_unlock",
        ]
    );
}

#[test]
fn detach_outputs_clears_an_output_once() {
    let h = Fake::new();
    let a = h.view();
    let v1 = add2(&h, a, 0x1);
    let v2 = add2(&h, a, 0x2);
    assert_ne!(v1, v2);
    *h.outputs.borrow_mut() = vec![0x10];
    h.output_videos.borrow_mut().insert(0x10, v2);
    h.take();
    detach_outputs(&h, a);
    assert_eq!(
        h.take(),
        [
            "mixes_lock",
            "mixes_unlock",
            "outputs_lock",
            "output_set_video 0x10 0x0",
            "outputs_unlock",
            "encoders_lock",
            "encoders_unlock",
        ]
    );
    assert_eq!(h.output_videos.borrow()[&0x10], 0);
}

/// #7707: an encoder on one of the view's videos is detached as the outputs
/// are, under the encoders lock, after the outputs lock is released; an
/// encoder on another video keeps it.
#[test]
fn detach_outputs_clears_matching_encoders() {
    let h = Fake::new();
    let a = h.view();
    let b = h.view();
    let va = add2(&h, a, 0x1);
    let vb = add2(&h, b, 0x2);
    *h.outputs.borrow_mut() = vec![0x10];
    h.output_videos.borrow_mut().insert(0x10, va);
    *h.encoders.borrow_mut() = vec![0x40, 0x50, 0x60];
    h.encoder_media.borrow_mut().insert(0x40, va);
    h.encoder_media.borrow_mut().insert(0x50, vb);
    h.take();

    detach_outputs(&h, a);
    assert_eq!(
        h.take(),
        [
            "mixes_lock",
            "mixes_unlock",
            "outputs_lock",
            "output_set_video 0x10 0x0",
            "outputs_unlock",
            "encoders_lock",
            "encoder_set_media 0x40 0x0",
            "encoder_drop_fps_override 0x40",
            "encoders_unlock",
        ]
    );
    assert_eq!(h.encoder_media.borrow()[&0x40], 0);
    assert_eq!(h.encoder_media.borrow()[&0x50], vb);
    assert!(!h.encoder_media.borrow().contains_key(&0x60));
}

/// #7707: a detached encoder also loses the child `video_t` its frame rate
/// divisor made of the view's video, right after its media, under the same
/// lock; an encoder with a divisor on another video keeps its child.
#[test]
fn detach_outputs_drops_the_divisor_child_of_matching_encoders() {
    let h = Fake::new();
    let a = h.view();
    let b = h.view();
    let va = add2(&h, a, 0x1);
    let vb = add2(&h, b, 0x2);
    *h.encoders.borrow_mut() = vec![0x40, 0x50];
    h.encoder_media.borrow_mut().insert(0x40, va);
    h.encoder_media.borrow_mut().insert(0x50, vb);
    h.encoder_fps_override.borrow_mut().insert(0x40, 0x4f);
    h.encoder_fps_override.borrow_mut().insert(0x50, 0x5f);
    h.take();

    detach_outputs(&h, a);
    assert_eq!(
        h.take(),
        [
            "mixes_lock",
            "mixes_unlock",
            "outputs_lock",
            "outputs_unlock",
            "encoders_lock",
            "encoder_set_media 0x40 0x0",
            "encoder_drop_fps_override 0x40",
            "encoders_unlock",
        ]
    );
    assert!(!h.encoder_fps_override.borrow().contains_key(&0x40));
    assert_eq!(h.encoder_fps_override.borrow()[&0x50], 0x5f);
}

#[test]
fn view_free_uses_the_view_type() {
    let h = Fake::new();
    assert!(init(&h, 0x77, MAIN_VIEW));
    set_source(&h, 0x77, 0, 0xa0);
    h.take();
    free(&h, 0x77);
    assert_eq!(
        h.take(),
        [
            "deactivate 0xa0 1",
            "release 0xa0",
            "clear",
            "mutex_destroy 0x77"
        ]
    );
}

#[test]
fn view_add_uses_the_main_mix() {
    let h = Fake::new();
    let v = h.view();
    assert_eq!(add(&h, v), 0);
    assert!(h.take().is_empty());
    h.main_info.set(0x55);
    assert_eq!(add(&h, v), 0x9000);
    assert_eq!(h.take(), [format!("mix_add {v:#x} 0x55")]);
    // A NULL view with a main mix: add2 refuses it.
    assert_eq!(add(&h, 0), 0);
    assert!(h.take().is_empty());
}

#[test]
fn view_remove_and_enum() {
    let h = Fake::new();
    let a = h.view();
    let b = h.view();
    add2(&h, a, 0x1);
    add2(&h, b, 0x2);
    add2(&h, a, 0x3);
    h.take();

    let mut seen = Vec::new();
    enum_video_info(&h, a, |ovi| {
        seen.push(ovi);
        true
    });
    assert_eq!(seen, [0x1, 0x3]);
    assert_eq!(h.take(), ["mixes_lock", "mixes_unlock"]);

    let mut seen = Vec::new();
    enum_video_info(&h, a, |ovi| {
        seen.push(ovi);
        false
    });
    assert_eq!(seen, [0x1]);
    h.take();

    remove(&h, a);
    assert_eq!(
        h.take(),
        [
            "mixes_lock",
            "mixes_unlock",
            "outputs_lock",
            "outputs_unlock",
            "encoders_lock",
            "encoders_unlock",
            "mixes_lock",
            "mix_clear 0",
            "mix_clear 2",
            "mixes_unlock",
        ]
    );
    let mut seen = Vec::new();
    enum_video_info(&h, a, |ovi| {
        seen.push(ovi);
        true
    });
    assert!(seen.is_empty());

    // NULL matches the mixes whose view was removed (no NULL check).
    let mut seen = Vec::new();
    enum_video_info(&h, 0, |ovi| {
        seen.push(ovi);
        true
    });
    assert_eq!(seen, [0x1, 0x3]);
}

/// #6576: render reads the occupied channels from one snapshot, so the
/// per-channel host read happens only for channels that hold a source, not
/// all `MAX_CHANNELS`.
#[test]
fn view_render_reads_only_occupied_channels() {
    let h = Fake::new();
    let v = h.view();
    set_source(&h, v, 0, 0xa0);
    set_source(&h, v, 63, 0xb0);
    h.take();
    h.channel_reads.set(0);
    render(&h, v);
    assert_eq!(h.take(), ["lock", "render 0xa0", "render 0xb0", "unlock"]);
    assert_eq!(h.channel_reads.get(), 2);
}

/// #6576: a channel a render callback fills above the current one is still
/// rendered in the same pass, as the C's per-channel re-read would.
#[test]
fn view_render_sees_a_channel_filled_by_an_earlier_render() {
    let h = Fake::new();
    let v = h.view();
    set_source(&h, v, 0, 0xa0);
    h.take();
    h.fill_on_render.set(Some((v, 63, 0xb0)));
    render(&h, v);
    assert_eq!(h.take(), ["lock", "render 0xa0", "render 0xb0", "unlock"]);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(64),
        ..ProptestConfig::default()
    })]

    /// The model of `obs_view_detach_outputs`: collect the non-NULL videos of
    /// the target's mixes under the mixes lock, then clear every output that
    /// holds one under the outputs lock. The host asserts the lock order and
    /// the no-nesting rule on every call, so a wrong order fails here too.
    #[test]
    fn detach_outputs_matches_the_model(
        mixes in prop::collection::vec((0usize..3, prop::bool::weighted(0.8)), 0..10),
        outputs in prop::collection::vec(0usize..4, 0..6),
        target in 0usize..3,
    ) {
        let h = Fake::new();
        let views: Vec<Handle> = (0..3).map(|_| h.view()).collect();
        let mut list = Vec::new();
        let mut video = 0x9000;
        for &(view, has_video) in &mixes {
            video += 1;
            list.push((views[view], video, if has_video { video } else { 0 }));
        }
        *h.mixes.borrow_mut() = list;
        // The core's outputs list holds each output once; duplicates would
        // make `output_next` return the same output again.
        let mut outs: Vec<Handle> = Vec::new();
        for &i in &outputs {
            let output = 0x100 + i as Handle;
            if !outs.contains(&output) {
                outs.push(output);
            }
        }
        *h.outputs.borrow_mut() = outs.clone();
        for (i, &output) in outs.iter().enumerate() {
            // Every second output holds one of the videos, the rest a foreign one.
            let video = if i % 2 == 0 { 0x9000 + 1 + (i as Handle % 12) } else { 0x99 };
            h.output_videos.borrow_mut().insert(output, video);
        }
        h.take();
        let before = h.output_videos.borrow().clone();
        detach_outputs(&h, views[target]);

        let matched: Vec<Handle> = h
            .mixes
            .borrow()
            .iter()
            .filter(|&&(view, _, video)| view == views[target] && video != 0)
            .map(|&(_, _, video)| video)
            .collect();
        for &output in &outs {
            let video = before[&output];
            let want = if matched.contains(&video) { 0 } else { video };
            assert_eq!(h.output_videos.borrow()[&output], want);
        }
        let mut log = vec!["mixes_lock".to_string(), "mixes_unlock".into()];
        if !matched.is_empty() {
            log.push("outputs_lock".into());
            for &output in &outs {
                if matched.contains(&before[&output]) {
                    log.push(format!("output_set_video {output:#x} 0x0"));
                }
            }
            log.push("outputs_unlock".into());
            log.push("encoders_lock".into());
            log.push("encoders_unlock".into());
        }
        assert_eq!(h.take(), log);
    }
}
