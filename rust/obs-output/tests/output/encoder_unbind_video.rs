//! Tier 1 for `obs_output::encoder_unbind_video` (#6166): the cases of
//! `test/cmocka/test_encoder_unbind_video.c` and
//! `test/cmocka/test_encoder_video_reset.c` on a model encoder, plus every
//! gate and the order of every read and write.
use obs_output::encoder_unbind_video::{Encoder, rebind, unbind};

const AUDIO: i32 = 0;
const VIDEO: i32 = 1;

/// A video by index.
type Video = u8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Kind,
    Lock,
    Unlock,
    Media,
    Active,
    Initialized,
    ShutDown,
    Set(Option<Video>),
    ClearOriginal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    kind: i32,
    locked: bool,
    active: bool,
    initialized: bool,
    media: Option<Video>,
    original: Option<Video>,
    /// What a shutdown puts back as the media (a GPU rescaled encoder's
    /// main video), if anything.
    shutdown_restores: Option<Video>,
    calls: Vec<Call>,
}

impl Model {
    fn bound(media: Option<Video>) -> Self {
        Self {
            kind: VIDEO,
            locked: false,
            active: false,
            initialized: false,
            media,
            original: media,
            shutdown_restores: None,
            calls: Vec::new(),
        }
    }
}

impl Encoder for Model {
    type Video = Video;

    fn kind(&mut self) -> i32 {
        self.calls.push(Call::Kind);
        self.kind
    }
    fn lock(&mut self) {
        assert!(!self.locked, "locked twice");
        self.locked = true;
        self.calls.push(Call::Lock);
    }
    fn unlock(&mut self) {
        assert!(self.locked, "unlocked while not locked");
        self.locked = false;
        self.calls.push(Call::Unlock);
    }
    fn media(&mut self) -> Option<Video> {
        assert!(self.locked, "media read outside the lock");
        self.calls.push(Call::Media);
        self.media
    }
    fn active(&mut self) -> bool {
        self.calls.push(Call::Active);
        self.active
    }
    fn initialized(&mut self) -> bool {
        assert!(self.locked, "initialized read outside the lock");
        self.calls.push(Call::Initialized);
        self.initialized
    }
    fn shut_down(&mut self) {
        assert!(self.locked, "shutdown outside the lock");
        self.calls.push(Call::ShutDown);
        if let Some(video) = self.shutdown_restores {
            self.media = Some(video);
        }
        self.initialized = false;
    }
    fn set_video(&mut self, video: Option<Video>) {
        assert!(self.locked, "set outside the lock");
        self.calls.push(Call::Set(video));
        self.media = video;
    }
    fn clear_original(&mut self) {
        assert!(self.locked, "original cleared outside the lock");
        self.calls.push(Call::ClearOriginal);
        self.original = None;
    }
}

/// The freed mixes of a reset.
const FREED: [Video; 2] = [1, 2];

#[test]
fn idle_encoder_on_a_freed_video_is_unbound() {
    let mut e = Model::bound(Some(1));
    assert_eq!(unbind(&mut e, &FREED), Some(1));
    assert_eq!(e.media, None);
    assert_eq!(e.original, None);
    assert!(!e.locked);
    assert_eq!(
        e.calls,
        [
            Call::Kind,
            Call::Lock,
            Call::Media,
            Call::Active,
            Call::Initialized,
            Call::Media,
            Call::Set(None),
            Call::ClearOriginal,
            Call::Unlock,
        ]
    );
}

#[test]
fn a_later_video_in_the_list_matches_too() {
    let mut e = Model::bound(Some(2));
    assert_eq!(unbind(&mut e, &FREED), Some(2));
    assert_eq!(e.media, None);
}

#[test]
fn initialized_encoder_is_shut_down_first() {
    let mut e = Model::bound(Some(1));
    e.initialized = true;
    assert_eq!(unbind(&mut e, &FREED), Some(1));
    assert!(!e.initialized);
    assert_eq!(
        e.calls,
        [
            Call::Kind,
            Call::Lock,
            Call::Media,
            Call::Active,
            Call::Initialized,
            Call::ShutDown,
            Call::Media,
            Call::Set(None),
            Call::ClearOriginal,
            Call::Unlock,
        ]
    );
}

/// A GPU rescaled encoder: its shutdown puts the main video back, and that
/// is what unbind returns.
#[test]
fn the_media_is_read_after_the_shutdown() {
    let mut e = Model::bound(Some(2));
    e.original = Some(1);
    e.initialized = true;
    e.shutdown_restores = Some(1);
    assert_eq!(unbind(&mut e, &FREED), Some(1));
    assert_eq!(e.media, None);
    assert_eq!(e.original, None);
}

#[test]
fn active_encoder_is_left_alone() {
    let mut e = Model::bound(Some(1));
    e.active = true;
    e.initialized = true;
    assert_eq!(unbind(&mut e, &FREED), None);
    assert_eq!(e.media, Some(1));
    assert_eq!(e.original, Some(1));
    assert!(e.initialized);
    assert_eq!(
        e.calls,
        [
            Call::Kind,
            Call::Lock,
            Call::Media,
            Call::Active,
            Call::Unlock
        ]
    );
}

#[test]
fn encoder_on_its_own_video_is_left_alone() {
    let mut e = Model::bound(Some(3));
    e.initialized = true;
    assert_eq!(unbind(&mut e, &FREED), None);
    assert_eq!(e.media, Some(3));
    assert_eq!(e.original, Some(3));
    assert!(e.initialized);
    assert_eq!(e.calls, [Call::Kind, Call::Lock, Call::Media, Call::Unlock]);
}

#[test]
fn encoder_without_video_is_left_alone() {
    let mut e = Model::bound(None);
    e.original = Some(1);
    assert_eq!(unbind(&mut e, &FREED), None);
    assert_eq!(e.original, Some(1));
    assert_eq!(e.calls, [Call::Kind, Call::Lock, Call::Media, Call::Unlock]);
}

#[test]
fn nothing_freed_leaves_it_alone() {
    let mut e = Model::bound(Some(1));
    assert_eq!(unbind(&mut e, &[]), None);
    assert_eq!(e.media, Some(1));
    assert_eq!(e.calls, [Call::Kind, Call::Lock, Call::Media, Call::Unlock]);
}

#[test]
fn audio_and_unknown_types_are_refused_before_the_lock() {
    for kind in [AUDIO, 2, -1, i32::MAX, i32::MIN] {
        let mut e = Model::bound(Some(1));
        e.kind = kind;
        e.initialized = true;
        assert_eq!(unbind(&mut e, &FREED), None, "type {kind}");
        assert_eq!(e.media, Some(1));
        assert!(e.initialized);
        assert_eq!(e.calls, [Call::Kind], "type {kind}");
    }
}

#[test]
fn rebind_binds_an_unbound_idle_encoder() {
    for video in [Some(5), None] {
        let mut e = Model::bound(None);
        rebind(&mut e, video);
        assert_eq!(e.media, video);
        assert!(!e.locked);
        assert_eq!(
            e.calls,
            [
                Call::Lock,
                Call::Media,
                Call::Initialized,
                Call::Active,
                Call::Set(video),
                Call::Unlock,
            ]
        );
    }
}

#[test]
fn rebind_leaves_a_bound_encoder_alone() {
    let mut e = Model::bound(Some(3));
    rebind(&mut e, Some(5));
    assert_eq!(e.media, Some(3));
    assert_eq!(e.calls, [Call::Lock, Call::Media, Call::Unlock]);
}

#[test]
fn rebind_leaves_an_initialized_encoder_alone() {
    let mut e = Model::bound(None);
    e.initialized = true;
    rebind(&mut e, Some(5));
    assert_eq!(e.media, None);
    assert_eq!(
        e.calls,
        [Call::Lock, Call::Media, Call::Initialized, Call::Unlock]
    );
}

#[test]
fn rebind_leaves_an_active_encoder_alone() {
    let mut e = Model::bound(None);
    e.active = true;
    rebind(&mut e, Some(5));
    assert_eq!(e.media, None);
    assert_eq!(
        e.calls,
        [
            Call::Lock,
            Call::Media,
            Call::Initialized,
            Call::Active,
            Call::Unlock
        ]
    );
}

/// `obs_reset_video()`: unbind from the freed mixes, then rebind to the new
/// one, twice in a row.
#[test]
fn a_reset_moves_the_encoder_each_time() {
    let mut e = Model::bound(Some(1));
    for (old, new) in [(1, 4), (4, 6)] {
        assert_eq!(unbind(&mut e, &[old]), Some(old));
        rebind(&mut e, Some(new));
        assert_eq!(e.media, Some(new));
        assert_eq!(e.original, None);
    }
}
