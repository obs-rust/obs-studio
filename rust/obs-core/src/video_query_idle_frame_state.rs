//! Safe core of `libobs/obs-video-query-idle-frame-state.c.h` (#7439):
//! `obs_video_query_idle_frame_state()`, the snapshot of the display and
//! callback state that `output_frames()` takes once per graphics tick,
//! before it locks `mixes_mutex`. Its result feeds
//! [`crate::video_idle_skip::can_skip_idle_render`].
//!
//! When the core data is valid, the display list is walked under
//! `displays_mutex`, from the first display along `next`, counting the
//! enabled ones. A non-empty list sets the caller's `saw_display`, which is
//! never cleared here, and `display_managed` is its value after that update
//! (false with no `saw_display`). With invalid core data the displays are not
//! read and `displays_mutex` is not taken. Then, in every case, the draw and
//! rendered callback counts are read under `draw_callbacks_mutex`. The two
//! mutexes are never nested.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

/// What the query saw (`struct obs_video_idle_frame_state`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct IdleFrameState {
    /// A display was seen, now or on an earlier tick (`*saw_display`).
    pub display_managed: bool,
    /// Displays currently enabled.
    pub enabled_displays: usize,
    /// Main draw callbacks registered.
    pub draw_callbacks: usize,
    /// Main rendered callbacks registered.
    pub rendered_callbacks: usize,
}

/// The core data the query reads.
pub trait Host {
    /// A `struct obs_display *`.
    type Display: Copy;
    /// `obs->data.valid`.
    fn valid(&mut self) -> bool;
    /// Lock `obs->data.displays_mutex`.
    fn lock_displays(&mut self);
    /// Unlock `obs->data.displays_mutex`.
    fn unlock_displays(&mut self);
    /// `obs->data.first_display`, `None` for NULL.
    fn first_display(&mut self) -> Option<Self::Display>;
    /// `display->next`, `None` for NULL.
    fn next_display(&mut self, display: Self::Display) -> Option<Self::Display>;
    /// `obs_display_enabled(display)`.
    fn display_enabled(&mut self, display: Self::Display) -> bool;
    /// Lock `obs->data.draw_callbacks_mutex`.
    fn lock_callbacks(&mut self);
    /// Unlock `obs->data.draw_callbacks_mutex`.
    fn unlock_callbacks(&mut self);
    /// `obs->data.draw_callbacks.num`.
    fn draw_callbacks(&mut self) -> usize;
    /// `obs->data.rendered_callbacks.num`.
    fn rendered_callbacks(&mut self) -> usize;
}

/// `struct obs_video_idle_frame_state obs_video_query_idle_frame_state(bool *saw_display)`;
/// `None` is a NULL `saw_display`.
pub fn query<H: Host>(host: &mut H, mut saw_display: Option<&mut bool>) -> IdleFrameState {
    let mut state = IdleFrameState::default();

    if host.valid() {
        host.lock_displays();
        let mut display = host.first_display();
        if display.is_some()
            && let Some(saw) = saw_display.as_deref_mut()
        {
            *saw = true;
        }
        while let Some(current) = display {
            if host.display_enabled(current) {
                state.enabled_displays = state.enabled_displays.wrapping_add(1);
            }
            display = host.next_display(current);
        }
        host.unlock_displays();

        state.display_managed = saw_display.is_some_and(|saw| *saw);
    }

    host.lock_callbacks();
    state.draw_callbacks = host.draw_callbacks();
    state.rendered_callbacks = host.rendered_callbacks();
    host.unlock_callbacks();

    state
}
