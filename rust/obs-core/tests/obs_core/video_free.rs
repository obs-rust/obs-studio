//! Tier 1: the safe core of `libobs/obs-video-free.c.h` (#6478).
//!
//! A recording `Host` poses as the core and the mixes it owns: it logs every
//! step in order and answers each from the test's script. That pins the C's
//! order — the resources released only when the mix had a video but the mix
//! freed either way, the walk inside the mix lock with the slots cleared, the
//! remaining-views warning only above zero, the encoder groups and the task
//! deque after the unlock, and the graphics teardown inside the context before
//! the device itself.

use obs_core::video_free::{Host, free_graphics, free_video, free_video_mix};

/// A mix handle: the index the fake knows it by.
type Mix = usize;

/// One call the core made, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    HasVideo(Mix),
    CloseVideo(Mix),
    FreeRenderTextures(Mix),
    FreeBuffers(Mix),
    ResetEncoderState(Mix),
    FreeMix(Mix),
    HasView(Mix),
    LockMixes,
    MixCount,
    MixAt(usize),
    ClearMixSlot(usize),
    FreeMixList,
    LogRemainingViews(usize),
    UnlockMixes,
    ReadyGroupCount,
    ReleaseReadyGroup(usize),
    FreeReadyGroups,
    FreeTasks,
    GraphicsPresent,
    EnterGraphics,
    DestroyGraphicsTexture,
    DestroyGraphicsSampler,
    DestroyGraphicsEffects,
    LeaveGraphics,
    DestroyGraphics,
}

/// What the core and its device answer.
#[derive(Debug, Clone, Default)]
struct Answers {
    /// The mixes that opened a video, by handle.
    with_video: Vec<Mix>,
    /// The mixes whose view outlived them, by handle.
    with_view: Vec<Mix>,
    /// The mix list, entry by entry: `None` is the state C could not hold.
    slots: Vec<Option<Mix>>,
    /// When set, the list length returned on each read, in order; the last one
    /// repeats once it is exhausted.
    counts: Vec<usize>,
    ready_groups: usize,
    graphics: bool,
}

#[derive(Debug, Default)]
struct Fake {
    answers: Answers,
    steps: Vec<Step>,
    reads: usize,
}

impl Fake {
    fn mixes(self, slots: Vec<Option<Mix>>) -> Self {
        Self {
            answers: Answers {
                slots,
                ..self.answers
            },
            ..self
        }
    }

    fn videos(self, handles: &[Mix]) -> Self {
        Self {
            answers: Answers {
                with_video: handles.to_vec(),
                ..self.answers
            },
            ..self
        }
    }

    fn views(self, handles: &[Mix]) -> Self {
        Self {
            answers: Answers {
                with_view: handles.to_vec(),
                ..self.answers
            },
            ..self
        }
    }

    fn ready_groups(self, count: usize) -> Self {
        Self {
            answers: Answers {
                ready_groups: count,
                ..self.answers
            },
            ..self
        }
    }

    fn graphics(self, present: bool) -> Self {
        Self {
            answers: Answers {
                graphics: present,
                ..self.answers
            },
            ..self
        }
    }

    fn counts(self, counts: &[usize]) -> Self {
        Self {
            answers: Answers {
                counts: counts.to_vec(),
                ..self.answers
            },
            ..self
        }
    }
}

impl Host for Fake {
    type Mix = Mix;

    fn has_video(&mut self, mix: Mix) -> bool {
        self.steps.push(Step::HasVideo(mix));
        self.answers.with_video.contains(&mix)
    }

    fn close_video(&mut self, mix: Mix) {
        self.steps.push(Step::CloseVideo(mix));
    }

    fn free_render_textures(&mut self, mix: Mix) {
        self.steps.push(Step::FreeRenderTextures(mix));
    }

    fn free_buffers(&mut self, mix: Mix) {
        self.steps.push(Step::FreeBuffers(mix));
    }

    fn reset_encoder_state(&mut self, mix: Mix) {
        self.steps.push(Step::ResetEncoderState(mix));
    }

    fn free_mix(&mut self, mix: Mix) {
        self.steps.push(Step::FreeMix(mix));
    }

    fn has_view(&mut self, mix: Mix) -> bool {
        self.steps.push(Step::HasView(mix));
        self.answers.with_view.contains(&mix)
    }

    fn lock_mixes(&mut self) {
        self.steps.push(Step::LockMixes);
    }

    fn unlock_mixes(&mut self) {
        self.steps.push(Step::UnlockMixes);
    }

    fn mix_count(&mut self) -> usize {
        self.steps.push(Step::MixCount);
        let read = self.reads;
        self.reads = self.reads.saturating_add(1);
        match self.answers.counts.get(read) {
            Some(count) => *count,
            None => match self.answers.counts.last() {
                Some(count) => *count,
                None => self.answers.slots.len(),
            },
        }
    }

    fn mix_at(&mut self, index: usize) -> Option<Mix> {
        self.steps.push(Step::MixAt(index));
        self.answers.slots.get(index).copied().flatten()
    }

    fn clear_mix_slot(&mut self, index: usize) {
        self.steps.push(Step::ClearMixSlot(index));
    }

    fn free_mix_list(&mut self) {
        self.steps.push(Step::FreeMixList);
    }

    fn log_remaining_views(&mut self, num_views: usize) {
        self.steps.push(Step::LogRemainingViews(num_views));
    }

    fn ready_group_count(&mut self) -> usize {
        self.steps.push(Step::ReadyGroupCount);
        self.answers.ready_groups
    }

    fn release_ready_group(&mut self, index: usize) {
        self.steps.push(Step::ReleaseReadyGroup(index));
    }

    fn free_ready_groups(&mut self) {
        self.steps.push(Step::FreeReadyGroups);
    }

    fn free_tasks(&mut self) {
        self.steps.push(Step::FreeTasks);
    }

    fn graphics_present(&mut self) -> bool {
        self.steps.push(Step::GraphicsPresent);
        self.answers.graphics
    }

    fn enter_graphics(&mut self) {
        self.steps.push(Step::EnterGraphics);
    }

    fn destroy_graphics_texture(&mut self) {
        self.steps.push(Step::DestroyGraphicsTexture);
    }

    fn destroy_graphics_sampler(&mut self) {
        self.steps.push(Step::DestroyGraphicsSampler);
    }

    fn destroy_graphics_effects(&mut self) {
        self.steps.push(Step::DestroyGraphicsEffects);
    }

    fn leave_graphics(&mut self) {
        self.steps.push(Step::LeaveGraphics);
    }

    fn destroy_graphics(&mut self) {
        self.steps.push(Step::DestroyGraphics);
    }
}

#[test]
fn a_mix_without_a_video_is_still_freed() {
    let mut fake = Fake::default();

    free_video_mix(&mut fake, 7);
    assert_eq!(fake.steps, [Step::HasVideo(7), Step::FreeMix(7)]);
}

#[test]
fn a_mix_with_a_video_releases_every_resource_in_order() {
    let mut fake = Fake::default().videos(&[3]);

    free_video_mix(&mut fake, 3);
    assert_eq!(
        fake.steps,
        [
            Step::HasVideo(3),
            Step::CloseVideo(3),
            Step::FreeRenderTextures(3),
            Step::FreeBuffers(3),
            Step::ResetEncoderState(3),
            Step::FreeMix(3),
        ]
    );
}

#[test]
fn free_video_walks_the_mixes_inside_the_lock_and_clears_every_slot() {
    let mut fake = Fake::default().mixes(vec![Some(1), Some(2)]).videos(&[2]);

    free_video(&mut fake);
    assert_eq!(
        fake.steps,
        [
            Step::LockMixes,
            Step::MixCount,
            Step::MixAt(0),
            Step::HasView(1),
            Step::HasVideo(1),
            Step::FreeMix(1),
            Step::ClearMixSlot(0),
            Step::MixCount,
            Step::MixAt(1),
            Step::HasView(2),
            Step::HasVideo(2),
            Step::CloseVideo(2),
            Step::FreeRenderTextures(2),
            Step::FreeBuffers(2),
            Step::ResetEncoderState(2),
            Step::FreeMix(2),
            Step::ClearMixSlot(1),
            Step::MixCount,
            Step::FreeMixList,
            Step::UnlockMixes,
            Step::ReadyGroupCount,
            Step::FreeReadyGroups,
            Step::FreeTasks,
        ]
    );
}

#[test]
fn the_length_is_read_again_before_every_step() {
    // The list shrinks under the walk, as a mix freed by another path leaves it.
    let mut fake = Fake::default()
        .mixes(vec![Some(1), Some(2)])
        .counts(&[2, 1]);
    free_video(&mut fake);

    assert_eq!(
        fake.steps
            .iter()
            .filter(|step| **step == Step::MixCount)
            .count(),
        2,
        "one read per iteration, the second ending the walk"
    );
}

#[test]
fn the_remaining_views_are_reported_only_above_zero() {
    let mut quiet = Fake::default().mixes(vec![Some(1), Some(2)]);
    free_video(&mut quiet);
    assert!(
        !quiet
            .steps
            .iter()
            .any(|step| matches!(step, Step::LogRemainingViews(_)))
    );

    let mut loud = Fake::default().mixes(vec![Some(1), Some(2)]).views(&[1, 2]);
    free_video(&mut loud);
    assert!(loud.steps.contains(&Step::LogRemainingViews(2)));
}

#[test]
fn the_warning_is_logged_inside_the_lock() {
    let mut fake = Fake::default().mixes(vec![Some(5)]).views(&[5]);

    free_video(&mut fake);
    let log = fake
        .steps
        .iter()
        .position(|step| *step == Step::LogRemainingViews(1))
        .expect("the warning");
    let unlock = fake
        .steps
        .iter()
        .position(|step| *step == Step::UnlockMixes)
        .expect("the unlock");
    assert!(
        log < unlock,
        "the list is freed and reported under its lock"
    );
}

#[test]
fn the_encoder_groups_and_the_tasks_are_freed_after_the_unlock() {
    let mut fake = Fake::default().mixes(vec![Some(1)]).ready_groups(2);

    free_video(&mut fake);
    assert_eq!(
        fake.steps.iter().rev().take(6).cloned().collect::<Vec<_>>(),
        [
            Step::FreeTasks,
            Step::FreeReadyGroups,
            Step::ReadyGroupCount,
            Step::ReleaseReadyGroup(1),
            Step::ReadyGroupCount,
            Step::ReleaseReadyGroup(0),
        ],
        "the group count is read again before each release, as the C loop does"
    );
}

#[test]
fn an_empty_list_still_takes_the_lock_and_frees_the_list_and_tasks() {
    let mut fake = Fake::default();

    free_video(&mut fake);
    assert_eq!(
        fake.steps,
        [
            Step::LockMixes,
            Step::MixCount,
            Step::FreeMixList,
            Step::UnlockMixes,
            Step::ReadyGroupCount,
            Step::FreeReadyGroups,
            Step::FreeTasks,
        ]
    );
}

#[test]
fn a_null_slot_is_skipped_but_its_slot_is_still_cleared() {
    let mut fake = Fake::default().mixes(vec![None, Some(4)]);

    free_video(&mut fake);
    assert_eq!(
        fake.steps,
        [
            Step::LockMixes,
            Step::MixCount,
            Step::MixAt(0),
            Step::ClearMixSlot(0),
            Step::MixCount,
            Step::MixAt(1),
            Step::HasView(4),
            Step::HasVideo(4),
            Step::FreeMix(4),
            Step::ClearMixSlot(1),
            Step::MixCount,
            Step::FreeMixList,
            Step::UnlockMixes,
            Step::ReadyGroupCount,
            Step::FreeReadyGroups,
            Step::FreeTasks,
        ]
    );
}

#[test]
fn without_a_device_free_graphics_touches_nothing() {
    let mut fake = Fake::default();

    free_graphics(&mut fake);
    assert_eq!(fake.steps, [Step::GraphicsPresent]);
}

#[test]
fn with_a_device_the_resources_go_inside_the_context_and_the_device_last() {
    let mut fake = Fake::default().graphics(true);

    free_graphics(&mut fake);
    assert_eq!(
        fake.steps,
        [
            Step::GraphicsPresent,
            Step::EnterGraphics,
            Step::DestroyGraphicsTexture,
            Step::DestroyGraphicsSampler,
            Step::DestroyGraphicsEffects,
            Step::LeaveGraphics,
            Step::DestroyGraphics,
        ]
    );
}
