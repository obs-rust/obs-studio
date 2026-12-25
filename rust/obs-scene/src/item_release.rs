//! `obs_sceneitem_release` of `obs-sceneitem-release.c.h` and the static
//! `obs_sceneitem_destroy` it runs at the last reference.
//!
//! The safe core decides when the item is destroyed and the order of the
//! destroy's steps; C keeps the reference counter (its layout, its platform
//! `long` and the atomic) and every field the steps free, behind [`Item`].
use core::ffi::c_long;

/// One step of `obs_sceneitem_destroy`, numbered in the C's order. The values
/// are the ones `obs-sceneitem-release-fields.c.h` switches on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Step {
    /// `gs_texrender_destroy(item->item_render)` between
    /// `obs_enter_graphics()` and `obs_leave_graphics()`, only when set.
    Texrender = 0,
    /// `obs_data_release(item->private_settings)`.
    PrivateSettings = 1,
    /// The source's `"rename"` handler (`obs_sceneitem_hotkey_renamed`, item)
    /// disconnected. It goes before [`Hotkeys`](Self::Hotkeys): the
    /// disconnect waits for a running `"rename"` emission, whose handler sets
    /// the descriptions of the pair that step frees (#7741).
    RenameHandler = 2,
    /// `obs_hotkey_pair_unregister(item->toggle_visibility)`.
    Hotkeys = 3,
    /// `pthread_mutex_destroy(&item->actions_mutex)`.
    ActionsMutex = 4,
    /// `obs_source_release(item->show_transition)`, only when set.
    ShowTransition = 5,
    /// `obs_source_release(item->hide_transition)`, only when set.
    HideTransition = 6,
    /// `obs_source_release(item->source)`, only when set.
    Source = 7,
    /// `da_free(item->audio_actions)`.
    AudioActions = 8,
    /// `bfree(item)`: nothing touches the item after this.
    Free = 9,
}

impl Step {
    /// Every step, in the order the C runs them.
    pub const ORDER: [Self; 10] = [
        Self::Texrender,
        Self::PrivateSettings,
        Self::RenameHandler,
        Self::Hotkeys,
        Self::ActionsMutex,
        Self::ShowTransition,
        Self::HideTransition,
        Self::Source,
        Self::AudioActions,
        Self::Free,
    ];

    /// Whether the C runs this step only when its field is set.
    pub const fn conditional(self) -> bool {
        matches!(
            self,
            Self::Texrender | Self::ShowTransition | Self::HideTransition | Self::Source
        )
    }
}

/// A live scene item, as the release reaches it.
pub trait Item {
    /// `os_atomic_dec_long(&item->ref)`: the count after the decrement.
    fn decrement(&self) -> c_long;
    /// Whether the field of a [`conditional`](Step::conditional) step is set.
    fn has(&self, step: Step) -> bool;
    /// Run one destroy step.
    fn run(&self, step: Step);
}

/// `obs_sceneitem_release`: NULL does nothing; otherwise one decrement, and
/// the destroy only when it takes the count to exactly 0. A count already at
/// or below 0 goes on down without a destroy (characterized, not endorsed).
pub fn release(item: Option<&impl Item>) {
    let Some(item) = item else {
        return;
    };
    if item.decrement() == 0 {
        destroy(item);
    }
}

/// `obs_sceneitem_destroy`: each step in order, a conditional one only when
/// its field is set, asked right before it. The C's own `if (item)` is
/// always true here: the release has already used the item.
fn destroy(item: &impl Item) {
    for step in Step::ORDER {
        if !step.conditional() || item.has(step) {
            item.run(step);
        }
    }
}
