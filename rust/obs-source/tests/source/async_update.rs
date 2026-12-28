//! Tier 1: `obs_source::async_update` over a recording model of an async
//! source: `async_rendered`, the current frame `obs_source_get_frame()`
//! takes, the first texture (its format and size, destroyed and created),
//! the frame's format and timestamp, `async_decoupled`, `async_unbuffered`,
//! `audio_buf_mutex` with `timing_adjust` and `timing_set`, the canvas
//! frame time, `async_update_texture`, taken with the frame under
//! `async_mutex` (#7690), `set_async_texture_size()`,
//! `update_async_textures()`,
//! `async_textures_stale`, `async_last_rendered_ts` and
//! `obs_source_release_frame()`, one access at a time, mirroring the
//! `test_source_async_update_video` cases: the frame uploaded and given
//! back, no upload, already rendered, no frame, the re-anchor routes, and
//! the textures fitted to the frame before the upload (#7435), and
//! the BGRX/BGRA swaps around every other format pair. The model fails a
//! test on a field or call touched with `audio_buf_mutex` in the wrong
//! state (only the frame time, the timestamp and the timing fields under
//! it).
use obs_source::async_update::{
    Host, check_to_swap_bgrx_bgra, recreate_async_texture, update_async_video,
};
use obs_source::conversion_plan::{gs_color_format as gs, video_format as vf};
use std::cell::RefCell;

const SEC: u64 = 1_000_000_000;
const T: u64 = 1000 * SEC;
const NOW: u64 = 7000 * SEC;
const FRAME: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Rendered,
    SetRendered(bool),
    LockAsync,
    UnlockAsync,
    GetFrame,
    Release(u32),
    TexFormat,
    TexWidth,
    TexHeight,
    Destroy,
    Create(u32, u32, i32),
    FrameFormat(u32),
    Timestamp(u32),
    Decoupled,
    Unbuffered,
    LockAudio,
    UnlockAudio,
    FrameTime,
    SetAdjust(u64),
    SetTimingSet(bool),
    UpdateTexture,
    SetUpdateTexture(bool),
    Fit(u32),
    Upload(u32),
    SetStale(bool),
    SetLastTs(u64),
}

struct State {
    rendered: bool,
    cur: Option<u32>,
    tex_format: i32,
    tex_cx: u32,
    tex_cy: u32,
    frame_format: i32,
    ts: u64,
    decoupled: bool,
    unbuffered: bool,
    update_texture: bool,
    /// what `set_async_texture_size()` returns
    fit: bool,
    audio_locked: bool,
    async_locked: bool,
    events: Vec<Event>,
}

struct Model {
    s: RefCell<State>,
}

impl Model {
    /// A source with a BGRA 4x3 texture and a BGRA frame at `T`, not yet
    /// rendered this tick, buffered, coupled, with the upload pending.
    fn new() -> Self {
        Model {
            s: RefCell::new(State {
                rendered: false,
                cur: Some(FRAME),
                tex_format: gs::BGRA,
                tex_cx: 4,
                tex_cy: 3,
                frame_format: vf::BGRA,
                ts: T,
                decoupled: false,
                unbuffered: false,
                update_texture: true,
                fit: true,
                audio_locked: false,
                async_locked: false,
                events: Vec::new(),
            }),
        }
    }
    fn with(self, f: impl FnOnce(&mut State)) -> Self {
        f(&mut self.s.borrow_mut());
        self
    }
    fn push(&self, event: Event) {
        self.s.borrow_mut().events.push(event);
    }
    fn events(&self) -> Vec<Event> {
        std::mem::take(&mut self.s.borrow_mut().events)
    }
    #[track_caller]
    fn unlocked(&self, what: &str) {
        assert!(
            !self.s.borrow().audio_locked,
            "{what} under audio_buf_mutex"
        );
        assert!(!self.s.borrow().async_locked, "{what} under async_mutex");
    }
    #[track_caller]
    fn async_held(&self, what: &str) {
        let s = self.s.borrow();
        assert!(!s.audio_locked, "{what} under audio_buf_mutex");
        assert!(s.async_locked, "{what} without async_mutex");
    }
    #[track_caller]
    fn held(&self, what: &str) {
        assert!(
            self.s.borrow().audio_locked,
            "{what} without audio_buf_mutex"
        );
    }
}

/// `async_mutex`, held.
struct AsyncLocked<'a>(&'a Model);

impl Drop for AsyncLocked<'_> {
    fn drop(&mut self) {
        self.0.s.borrow_mut().async_locked = false;
        self.0.push(Event::UnlockAsync);
    }
}

/// `audio_buf_mutex`, held.
struct Locked<'a>(&'a Model);

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.0.held("unlock");
            self.0.s.borrow_mut().audio_locked = false;
            self.0.push(Event::UnlockAudio);
        }
    }
}

impl Host for Model {
    type Source = ();
    type Buffers<'a> = Locked<'a>;
    type Frame = u32;
    type Guard<'a> = AsyncLocked<'a>;
    fn lock_async(&self, (): ()) -> AsyncLocked<'_> {
        self.unlocked("async_mutex");
        self.s.borrow_mut().async_locked = true;
        self.push(Event::LockAsync);
        AsyncLocked(self)
    }
    fn async_rendered(&self, (): ()) -> bool {
        self.unlocked("async_rendered");
        self.push(Event::Rendered);
        self.s.borrow().rendered
    }
    fn set_async_rendered(&self, (): (), rendered: bool) {
        self.unlocked("async_rendered");
        self.push(Event::SetRendered(rendered));
        self.s.borrow_mut().rendered = rendered;
    }
    fn get_frame(&self, (): ()) -> Option<u32> {
        self.async_held("obs_source_get_frame()");
        self.push(Event::GetFrame);
        self.s.borrow_mut().cur.take()
    }
    fn release_frame(&self, (): (), frame: u32) {
        self.unlocked("obs_source_release_frame()");
        self.push(Event::Release(frame));
    }
    fn texture_color_format(&self, (): ()) -> i32 {
        self.unlocked("the texture format");
        self.push(Event::TexFormat);
        self.s.borrow().tex_format
    }
    fn texture_width(&self, (): ()) -> u32 {
        self.unlocked("the texture width");
        self.push(Event::TexWidth);
        self.s.borrow().tex_cx
    }
    fn texture_height(&self, (): ()) -> u32 {
        self.unlocked("the texture height");
        self.push(Event::TexHeight);
        self.s.borrow().tex_cy
    }
    fn destroy_texture(&self, (): ()) {
        self.unlocked("gs_texture_destroy()");
        self.push(Event::Destroy);
        // A destroyed texture has no size: a second read would see it.
        let mut s = self.s.borrow_mut();
        s.tex_cx = 0;
        s.tex_cy = 0;
        s.tex_format = gs::UNKNOWN;
    }
    fn create_texture(&self, (): (), cx: u32, cy: u32, format: i32) {
        self.unlocked("gs_texture_create()");
        self.push(Event::Create(cx, cy, format));
        let mut s = self.s.borrow_mut();
        s.tex_cx = cx;
        s.tex_cy = cy;
        s.tex_format = format;
    }
    fn frame_format(&self, frame: u32) -> i32 {
        self.unlocked("frame->format");
        self.push(Event::FrameFormat(frame));
        self.s.borrow().frame_format
    }
    fn timestamp(&self, frame: u32) -> u64 {
        self.push(Event::Timestamp(frame));
        self.s.borrow().ts
    }
    fn async_decoupled(&self, (): ()) -> bool {
        self.unlocked("async_decoupled");
        self.push(Event::Decoupled);
        self.s.borrow().decoupled
    }
    fn async_unbuffered(&self, (): ()) -> bool {
        self.unlocked("async_unbuffered");
        self.push(Event::Unbuffered);
        self.s.borrow().unbuffered
    }
    fn lock_audio(&self, (): ()) -> Locked<'_> {
        self.unlocked("lock");
        self.s.borrow_mut().audio_locked = true;
        self.push(Event::LockAudio);
        Locked(self)
    }
    fn frame_time(&self) -> u64 {
        self.held("the frame time");
        self.push(Event::FrameTime);
        NOW
    }
    fn set_timing_adjust(&self, _: &Locked<'_>, adjust: u64) {
        self.held("timing_adjust");
        self.push(Event::SetAdjust(adjust));
    }
    fn set_timing_set(&self, _: &Locked<'_>, set: bool) {
        self.held("timing_set");
        self.push(Event::SetTimingSet(set));
    }
    fn async_update_texture(&self, (): ()) -> bool {
        self.async_held("async_update_texture");
        self.push(Event::UpdateTexture);
        self.s.borrow().update_texture
    }
    fn set_async_update_texture(&self, (): (), update: bool) {
        self.async_held("async_update_texture");
        self.push(Event::SetUpdateTexture(update));
        self.s.borrow_mut().update_texture = update;
    }
    fn fit_textures(&self, (): (), frame: u32) -> bool {
        self.unlocked("set_async_texture_size()");
        self.push(Event::Fit(frame));
        self.s.borrow().fit
    }
    fn update_async_textures(&self, (): (), frame: u32) {
        self.unlocked("update_async_textures()");
        self.push(Event::Upload(frame));
    }
    fn set_async_textures_stale(&self, (): (), stale: bool) {
        self.unlocked("async_textures_stale");
        self.push(Event::SetStale(stale));
    }
    fn set_async_last_rendered_ts(&self, (): (), ts: u64) {
        self.unlocked("async_last_rendered_ts");
        self.push(Event::SetLastTs(ts));
    }
}

use Event::*;

/// The re-anchor under the lock.
const REANCHOR: [Event; 6] = [
    LockAudio,
    FrameTime,
    Timestamp(FRAME),
    SetAdjust(NOW - T),
    SetTimingSet(true),
    UnlockAudio,
];

/// The textures fitted to the frame, the upload and the flag it clears.
const UPLOAD: [Event; 3] = [Fit(FRAME), Upload(FRAME), SetStale(false)];

/// The swap check with no swap.
const NO_SWAP: [Event; 2] = [TexFormat, FrameFormat(FRAME)];

/// The end: the timestamp again, stored, the frame given back.
const DONE: [Event; 3] = [Timestamp(FRAME), SetLastTs(T), Release(FRAME)];

fn seq(parts: &[&[Event]]) -> Vec<Event> {
    parts.iter().flat_map(|p| p.iter().copied()).collect()
}

/// The frame taken with its `async_update_texture`, which was set.
const START: [Event; 7] = [
    Rendered,
    SetRendered(true),
    LockAsync,
    GetFrame,
    UpdateTexture,
    SetUpdateTexture(false),
    UnlockAsync,
];
/// The same with the flag not set.
const START_NO_UPDATE: [Event; 6] = [
    Rendered,
    SetRendered(true),
    LockAsync,
    GetFrame,
    UpdateTexture,
    UnlockAsync,
];

// --- obs_source_update_async_video() ---------------------------------------

#[test]
fn update_uploads_reanchors_and_releases() {
    let m = Model::new();
    update_async_video(&m, ());
    assert_eq!(
        m.events(),
        seq(&[&START, &NO_SWAP, &[Decoupled], &REANCHOR, &UPLOAD, &DONE])
    );
    assert!(m.s.borrow().rendered);
    assert!(!m.s.borrow().update_texture);
    assert!(!m.s.borrow().audio_locked);
}

#[test]
fn update_without_upload_still_reanchors_and_releases() {
    let m = Model::new().with(|s| s.update_texture = false);
    update_async_video(&m, ());
    assert_eq!(
        m.events(),
        seq(&[&START_NO_UPDATE, &NO_SWAP, &[Decoupled], &REANCHOR, &DONE])
    );
}

/// `obs_source_show_preloaded_video()` remade the textures for another
/// frame and they could not be fitted back to this one (no texture): no
/// upload, the flags cleared as after one (#7435).
#[test]
fn update_skips_the_upload_when_the_textures_do_not_fit() {
    let m = Model::new().with(|s| s.fit = false);
    update_async_video(&m, ());
    assert_eq!(
        m.events(),
        seq(&[
            &START,
            &NO_SWAP,
            &[Decoupled],
            &REANCHOR,
            &[Fit(FRAME), SetStale(false)],
            &DONE
        ])
    );
    assert!(!m.s.borrow().update_texture);
}

#[test]
fn update_already_rendered_does_nothing() {
    let m = Model::new().with(|s| s.rendered = true);
    update_async_video(&m, ());
    assert_eq!(m.events(), vec![Rendered]);
    assert_eq!(m.s.borrow().cur, Some(FRAME));
}

#[test]
fn update_twice_takes_the_frame_once() {
    let m = Model::new();
    update_async_video(&m, ());
    m.events();
    update_async_video(&m, ());
    assert_eq!(m.events(), vec![Rendered]);
}

#[test]
fn update_without_a_frame_sets_only_rendered() {
    let m = Model::new().with(|s| s.cur = None);
    update_async_video(&m, ());
    assert_eq!(
        m.events(),
        [
            Rendered,
            SetRendered(true),
            LockAsync,
            GetFrame,
            UnlockAsync
        ]
    );
    assert!(m.s.borrow().rendered);
    // The flag belongs to the next frame.
    assert!(m.s.borrow().update_texture);
}

#[test]
fn update_decoupled_reads_unbuffered() {
    // Decoupled and buffered: async_unbuffered read, re-anchored.
    let m = Model::new().with(|s| s.decoupled = true);
    update_async_video(&m, ());
    assert_eq!(
        m.events(),
        seq(&[
            &START,
            &NO_SWAP,
            &[Decoupled, Unbuffered],
            &REANCHOR,
            &UPLOAD,
            &DONE
        ])
    );
}

#[test]
fn update_decoupled_unbuffered_keeps_the_timing() {
    let m = Model::new().with(|s| {
        s.decoupled = true;
        s.unbuffered = true;
    });
    update_async_video(&m, ());
    assert_eq!(
        m.events(),
        seq(&[&START, &NO_SWAP, &[Decoupled, Unbuffered], &UPLOAD, &DONE])
    );
}

#[test]
fn update_coupled_never_reads_unbuffered() {
    // async_unbuffered is set without a lock: a coupled source never reads
    // it, whatever it holds.
    let m = Model::new().with(|s| s.unbuffered = true);
    update_async_video(&m, ());
    assert_eq!(
        m.events(),
        seq(&[&START, &NO_SWAP, &[Decoupled], &REANCHOR, &UPLOAD, &DONE])
    );
}

#[test]
fn update_timing_adjust_wraps() {
    // A frame stamped after the canvas clock: the C's unsigned difference.
    let m = Model::new().with(|s| s.ts = NOW + 5);
    update_async_video(&m, ());
    let events = m.events();
    assert!(events.contains(&SetAdjust(NOW.wrapping_sub(NOW + 5))));
    assert!(events.contains(&SetLastTs(NOW + 5)));
}

#[test]
fn update_swaps_before_the_reanchor() {
    let m = Model::new().with(|s| s.frame_format = vf::BGRX);
    update_async_video(&m, ());
    assert_eq!(
        m.events(),
        seq(&[
            &START,
            &NO_SWAP,
            &[TexWidth, TexHeight, Destroy, Create(4, 3, gs::BGRX)],
            &[Decoupled],
            &REANCHOR,
            &UPLOAD,
            &DONE
        ])
    );
    assert_eq!(m.s.borrow().tex_format, gs::BGRX);
}

// --- check_to_swap_bgrx_bgra() ---------------------------------------------

#[test]
fn swap_bgra_texture_bgrx_frame() {
    let m = Model::new().with(|s| s.frame_format = vf::BGRX);
    check_to_swap_bgrx_bgra(&m, (), FRAME);
    assert_eq!(
        m.events(),
        vec![
            TexFormat,
            FrameFormat(FRAME),
            TexWidth,
            TexHeight,
            Destroy,
            Create(4, 3, gs::BGRX)
        ]
    );
}

#[test]
fn swap_bgrx_texture_bgra_frame() {
    let m = Model::new().with(|s| {
        s.tex_format = gs::BGRX;
        s.frame_format = vf::BGRA;
    });
    check_to_swap_bgrx_bgra(&m, (), FRAME);
    assert_eq!(
        m.events(),
        vec![
            TexFormat,
            FrameFormat(FRAME),
            TexWidth,
            TexHeight,
            Destroy,
            Create(4, 3, gs::BGRA)
        ]
    );
}

#[test]
fn no_swap_for_any_other_pair() {
    let textures = [
        gs::UNKNOWN,
        gs::R8,
        gs::RGBA,
        gs::BGRX,
        gs::BGRA,
        gs::R10G10B10A2,
        gs::RGBA16F,
        gs::BGRA_UNORM,
        -1,
        i32::MAX,
    ];
    let frames = [
        0,
        vf::I420,
        vf::NV12,
        vf::RGBA,
        vf::BGRA,
        vf::BGRX,
        9,
        -1,
        i32::MAX,
    ];
    for &tex in &textures {
        for &frame in &frames {
            let swap =
                (tex == gs::BGRX && frame == vf::BGRA) || (tex == gs::BGRA && frame == vf::BGRX);
            let m = Model::new().with(|s| {
                s.tex_format = tex;
                s.frame_format = frame;
            });
            check_to_swap_bgrx_bgra(&m, (), FRAME);
            let events = m.events();
            if swap {
                assert_eq!(events.len(), 6, "texture {tex}, frame {frame}");
            } else {
                assert_eq!(events, NO_SWAP.to_vec(), "texture {tex}, frame {frame}");
            }
        }
    }
}

// --- recreate_async_texture() ----------------------------------------------

#[test]
fn recreate_reads_the_size_before_destroying() {
    let m = Model::new().with(|s| {
        s.tex_cx = 1920;
        s.tex_cy = 1080;
    });
    recreate_async_texture(&m, (), gs::RGBA);
    assert_eq!(
        m.events(),
        vec![TexWidth, TexHeight, Destroy, Create(1920, 1080, gs::RGBA)]
    );
}

#[test]
fn recreate_keeps_a_zero_size() {
    // A texture gs_texture_get_width()/height() report as 0 (or NULL) is
    // recreated at 0 x 0, as the C does.
    let m = Model::new().with(|s| {
        s.tex_cx = 0;
        s.tex_cy = 0;
    });
    recreate_async_texture(&m, (), gs::BGRX);
    assert_eq!(
        m.events(),
        vec![TexWidth, TexHeight, Destroy, Create(0, 0, gs::BGRX)]
    );
}
