//! The pure source predicates of `obs-scenes-source-predicates.c.h` (#7326):
//! `scene_transition_active()`, whether a scene item's show or hide
//! transition is running, and `source_has_audio()`, whether a source's output
//! flags say it carries audio.
//!
//! A transition is active when it is there (not NULL) and its audio side is
//! running or, only when that is not, its video side is: the video flag is
//! never read while the audio one answers. A source has audio when its flags
//! hold `OBS_SOURCE_AUDIO` or `OBS_SOURCE_COMPOSITE`. C keeps the two atomics
//! and the flags behind [`TransitionState`] and the flags argument. No
//! intentional differences.

/// `OBS_SOURCE_AUDIO` (`obs-source.h`).
pub const SOURCE_AUDIO: u32 = 1 << 1;
/// `OBS_SOURCE_COMPOSITE` (`obs-source.h`).
pub const SOURCE_COMPOSITE: u32 = 1 << 6;

/// The reads of [`transition_active`].
pub trait TransitionState {
    /// A transition source that is there.
    type Transition: Copy;

    /// `os_atomic_load_bool(&transition->transitioning_audio)`.
    fn transitioning_audio(&mut self, transition: Self::Transition) -> bool;
    /// `os_atomic_load_bool(&transition->transitioning_video)`.
    fn transitioning_video(&mut self, transition: Self::Transition) -> bool;
}

/// `scene_transition_active(transition)`; `None` is NULL.
pub fn transition_active<T: TransitionState>(t: &mut T, transition: Option<T::Transition>) -> bool {
    transition.is_some_and(|tr| t.transitioning_audio(tr) || t.transitioning_video(tr))
}

/// `source_has_audio()` over the source's `info.output_flags`.
pub fn has_audio(output_flags: u32) -> bool {
    output_flags & (SOURCE_AUDIO | SOURCE_COMPOSITE) != 0
}
