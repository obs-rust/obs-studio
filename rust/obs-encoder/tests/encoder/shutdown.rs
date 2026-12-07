//! Tier 1 (#6274): `obs_encoder_shutdown()` on a model encoder. Mirrors the
//! two cases of `test_encoder_shutdown.c` (the first initialize of an
//! encoder clears only its last error; a created encoder's shutdown destroys
//! the plugin data, resets the timing state and releases its paired
//! encoders), plus the GPU-rescaled mix walk (pass, stop, drop, last
//! reference, the index after an erase), a paired list that shrinks during
//! the walk, and the full order of every call.
use obs_encoder::shutdown::{Encoder, MixStep, shutdown};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    LockInit,
    PluginDestroy {
        data: u32,
        paired: usize,
        error: bool,
    },
    ClearData,
    ResetTiming,
    LockMixes,
    Restore,
    ReleaseRef(u32),
    Erase(u32),
    UnlockMixes,
    ReleasePaired(u32),
    FreePaired,
    ClearError,
    UnlockInit,
}

/// One core mix: its name, whether it is the encoder's, whether it is
/// encoder-only, and its encoder references.
#[derive(Clone, Copy, Debug)]
struct Mix {
    name: u32,
    mine: bool,
    encoder_only: bool,
    refs: i64,
}

#[derive(Debug, Default)]
struct Model {
    calls: Vec<Call>,
    data: Option<u32>,
    timing_set: bool,
    error: bool,
    init_locked: bool,
    mixes_locked: bool,
    mixes: Vec<Mix>,
    paired: Vec<u32>,
    paired_freed: bool,
    /// Each paired release also drops the list's last entry.
    shrink_paired: bool,
    restored: bool,
}

impl Encoder for Model {
    fn lock_init(&mut self) {
        assert!(!self.init_locked);
        self.init_locked = true;
        self.calls.push(Call::LockInit);
    }
    fn has_data(&mut self) -> bool {
        assert!(self.init_locked);
        self.data.is_some()
    }
    fn plugin_destroy(&mut self) {
        assert!(self.init_locked);
        self.calls.push(Call::PluginDestroy {
            data: self.data.expect("destroy without data"),
            paired: self.paired.len(),
            error: self.error,
        });
    }
    fn clear_data(&mut self) {
        self.data = None;
        self.calls.push(Call::ClearData);
    }
    fn reset_timing(&mut self) {
        self.timing_set = false;
        self.calls.push(Call::ResetTiming);
    }
    fn lock_mixes(&mut self) {
        assert!(!self.mixes_locked);
        self.mixes_locked = true;
        self.calls.push(Call::LockMixes);
    }
    fn mix_count(&mut self) -> usize {
        assert!(self.mixes_locked);
        self.mixes.len()
    }
    fn mix_step(&mut self, idx: usize) -> MixStep {
        assert!(self.mixes_locked);
        let mix = self.mixes[idx];
        if !mix.mine {
            MixStep::Skip
        } else if !mix.encoder_only {
            MixStep::Stop
        } else {
            MixStep::Drop
        }
    }
    fn restore_original_video(&mut self) {
        assert!(self.mixes_locked);
        self.restored = true;
        self.calls.push(Call::Restore);
    }
    fn release_mix_ref(&mut self, idx: usize) -> bool {
        assert!(self.mixes_locked);
        let mix = &mut self.mixes[idx];
        mix.refs -= 1;
        self.calls.push(Call::ReleaseRef(mix.name));
        mix.refs == 0
    }
    fn erase_mix(&mut self, idx: usize) {
        assert!(self.mixes_locked);
        let mix = self.mixes.remove(idx);
        self.calls.push(Call::Erase(mix.name));
    }
    fn unlock_mixes(&mut self) {
        assert!(self.mixes_locked);
        self.mixes_locked = false;
        self.calls.push(Call::UnlockMixes);
    }
    fn paired_count(&mut self) -> usize {
        assert!(self.init_locked);
        self.paired.len()
    }
    fn release_paired(&mut self, idx: usize) {
        self.calls.push(Call::ReleasePaired(self.paired[idx]));
        if self.shrink_paired {
            self.paired.pop();
        }
    }
    fn free_paired(&mut self) {
        self.paired.clear();
        self.paired_freed = true;
        self.calls.push(Call::FreePaired);
    }
    fn clear_last_error(&mut self) {
        assert!(self.init_locked);
        self.error = false;
        self.calls.push(Call::ClearError);
    }
    fn unlock_init(&mut self) {
        assert!(self.init_locked);
        self.init_locked = false;
        self.calls.push(Call::UnlockInit);
    }
}

fn mix(name: u32, mine: bool, encoder_only: bool, refs: i64) -> Mix {
    Mix {
        name,
        mine,
        encoder_only,
        refs,
    }
}

/// `first_initialize_clears_only_the_last_error`: no plugin data yet, so
/// only the last error is cleared, under the init mutex; the timing state
/// and the paired encoders are left for the plugin's create.
#[test]
fn without_data_only_the_last_error_is_cleared() {
    let mut model = Model {
        error: true,
        timing_set: true,
        paired: vec![7],
        mixes: vec![mix(1, true, true, 1)],
        ..Model::default()
    };
    shutdown(&mut model);
    assert_eq!(
        model.calls,
        [Call::LockInit, Call::ClearError, Call::UnlockInit]
    );
    assert!(!model.error);
    assert!(model.timing_set);
    assert_eq!(model.paired, [7]);
    assert!(!model.paired_freed);
    assert_eq!(model.mixes.len(), 1);
    assert!(!model.restored);
}

/// `created_texture_encoder_shutdown_releases_its_state`: the plugin's
/// destroy gets its own data with the paired encoder and the create's last
/// error still in place; afterwards the data is gone, the timing state is
/// reset and the paired weak encoder is released and the list freed. A raw
/// video_t has no encoder mix, so the walk finds nothing to release.
#[test]
fn with_data_the_plugin_state_is_released() {
    let mut model = Model {
        data: Some(42),
        error: true,
        timing_set: true,
        paired: vec![7],
        ..Model::default()
    };
    shutdown(&mut model);
    assert_eq!(
        model.calls,
        [
            Call::LockInit,
            Call::PluginDestroy {
                data: 42,
                paired: 1,
                error: true
            },
            Call::ClearData,
            Call::ResetTiming,
            Call::LockMixes,
            Call::UnlockMixes,
            Call::ReleasePaired(7),
            Call::FreePaired,
            Call::ClearError,
            Call::UnlockInit,
        ]
    );
    assert_eq!(model.data, None);
    assert!(!model.timing_set);
    assert!(model.paired_freed);
    assert!(!model.error);
    assert!(!model.init_locked && !model.mixes_locked);
}

#[test]
fn other_mixes_are_passed() {
    let mut model = Model {
        data: Some(1),
        mixes: vec![mix(1, false, true, 1), mix(2, false, false, 3)],
        ..Model::default()
    };
    shutdown(&mut model);
    assert!(!model.restored);
    assert_eq!(model.mixes.len(), 2);
    assert!(!model.calls.iter().any(|c| matches!(c, Call::ReleaseRef(_))));
}

/// The encoder's mix that is not encoder-only ends the walk: a later
/// encoder-only mix of the same video is not released.
#[test]
fn a_shared_mix_ends_the_walk() {
    let mut model = Model {
        data: Some(1),
        mixes: vec![
            mix(1, false, false, 1),
            mix(2, true, false, 1),
            mix(3, true, true, 1),
        ],
        ..Model::default()
    };
    shutdown(&mut model);
    assert!(!model.restored);
    assert_eq!(model.mixes.len(), 3);
    assert_eq!(model.mixes[2].refs, 1);
}

/// An encoder-only mix with other references loses one and stays.
#[test]
fn a_mix_with_more_references_stays() {
    let mut model = Model {
        data: Some(1),
        mixes: vec![mix(1, true, true, 3)],
        ..Model::default()
    };
    shutdown(&mut model);
    assert_eq!(
        &model.calls[4..8],
        [
            Call::LockMixes,
            Call::Restore,
            Call::ReleaseRef(1),
            Call::UnlockMixes
        ]
    );
    assert_eq!(model.mixes.len(), 1);
    assert_eq!(model.mixes[0].refs, 2);
}

/// The last reference erases and frees the mix; the walk goes on at the
/// next index, so the mix the erase moved into this one is passed over, as
/// in the C.
#[test]
fn the_last_reference_erases_the_mix_and_skips_the_next() {
    let mut model = Model {
        data: Some(1),
        mixes: vec![
            mix(1, true, true, 1),
            mix(2, true, true, 1),
            mix(3, true, true, 1),
        ],
        ..Model::default()
    };
    shutdown(&mut model);
    assert_eq!(
        &model.calls[4..],
        [
            Call::LockMixes,
            Call::Restore,
            Call::ReleaseRef(1),
            Call::Erase(1),
            Call::Restore,
            Call::ReleaseRef(3),
            Call::Erase(3),
            Call::UnlockMixes,
            Call::FreePaired,
            Call::ClearError,
            Call::UnlockInit,
        ]
    );
    assert_eq!(model.mixes.len(), 1);
    assert_eq!(model.mixes[0].name, 2);
}

/// The paired walk re-reads the length each time: a list that shrinks as
/// it is walked stops early, as the C loop does.
#[test]
fn a_shrinking_paired_list_is_re_read() {
    let mut model = Model {
        data: Some(1),
        paired: vec![1, 2, 3, 4],
        shrink_paired: true,
        ..Model::default()
    };
    shutdown(&mut model);
    let released: Vec<_> = model
        .calls
        .iter()
        .filter_map(|c| match c {
            Call::ReleasePaired(n) => Some(*n),
            _ => None,
        })
        .collect();
    assert_eq!(released, [1, 2]);
    assert!(model.paired_freed);
}

#[test]
fn every_paired_encoder_is_released_in_order() {
    let mut model = Model {
        data: Some(1),
        paired: vec![5, 6, 7],
        ..Model::default()
    };
    shutdown(&mut model);
    assert_eq!(
        &model.calls[6..],
        [
            Call::ReleasePaired(5),
            Call::ReleasePaired(6),
            Call::ReleasePaired(7),
            Call::FreePaired,
            Call::ClearError,
            Call::UnlockInit,
        ]
    );
}

/// Every route: with or without data, zero to three mixes of each kind,
/// zero to two paired encoders. The calls always start with the init lock
/// and end with the last error then the unlock; the mixes mutex is held
/// only around the walk; nothing runs without data but the last error.
#[test]
fn every_route_keeps_the_order() {
    let kinds = [
        (false, false, 1),
        (true, false, 1),
        (true, true, 1),
        (true, true, 2),
    ];
    for data in [false, true] {
        for count in 0..=3usize {
            for pick in 0..kinds.len().pow(count as u32) {
                for paired in 0..=2u32 {
                    let mut mixes = Vec::new();
                    let mut code = pick;
                    for name in 0..count {
                        let (mine, only, refs) = kinds[code % kinds.len()];
                        code /= kinds.len();
                        mixes.push(mix(name as u32, mine, only, refs));
                    }
                    let mut model = Model {
                        data: data.then_some(9),
                        mixes,
                        paired: (0..paired).collect(),
                        error: true,
                        ..Model::default()
                    };
                    shutdown(&mut model);
                    let calls = &model.calls;
                    assert_eq!(calls[0], Call::LockInit);
                    assert_eq!(
                        &calls[calls.len() - 2..],
                        [Call::ClearError, Call::UnlockInit]
                    );
                    if !data {
                        assert_eq!(calls.len(), 3);
                        continue;
                    }
                    let lock = calls.iter().position(|c| *c == Call::LockMixes).unwrap();
                    let unlock = calls.iter().position(|c| *c == Call::UnlockMixes).unwrap();
                    assert_eq!(lock, 4);
                    assert!(calls[lock + 1..unlock].iter().all(|c| matches!(
                        c,
                        Call::Restore | Call::ReleaseRef(_) | Call::Erase(_)
                    )));
                    assert_eq!(calls[calls.len() - 3], Call::FreePaired);
                    assert_eq!(calls.len() - unlock, 4 + paired as usize);
                    assert!(!model.init_locked && !model.mixes_locked);
                }
            }
        }
    }
}
