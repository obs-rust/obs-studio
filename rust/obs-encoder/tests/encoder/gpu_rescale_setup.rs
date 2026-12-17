//! Tier 1 (#7077): `maybe_set_up_gpu_rescale()` on a model encoder and core.
//! Mirrors the cases of `test_encoder_gpu_rescale_setup.c` (no rescale asked
//! leaves the encoder's video alone; a request an existing mix serves reuses
//! it with one more reference; a new target creates one encoder-only mix on
//! the same view, which a second encoder with the same target shares; the
//! original video is the canvas video, not an encoder-only mix's) and of
//! `test_encoder_rescale_mix_race.c` (a matching mix added between the two
//! searches gains the reference and the new mix is freed), plus no current
//! mix, a failed creation, the first match winning and the full call order.
use obs_encoder::gpu_rescale_setup::{Encoder, Output, set_up};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Wanted,
    Target,
    CurrentMix,
    StoreOriginal,
    LockMixes,
    UseMix(u32),
    UnlockMixes,
    CreateMix {
        from: u32,
        target: Output,
        scale: i32,
    },
    ClaimMix {
        mix: u32,
        view: u32,
    },
    FreeMix(u32),
    AddMix(u32),
    UseNewMix(u32),
}

/// One core mix: its name (also its video's), view, scale type, output,
/// encoder references and whether it is encoder-only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mix {
    name: u32,
    view: u32,
    scale: i32,
    output: Output,
    refs: i64,
    encoder_only: bool,
}

const CANVAS: Output = Output {
    width: 1920,
    height: 1080,
    format: 3,
    colorspace: 2,
    range: 1,
};

const SCALED: Output = Output {
    width: 1280,
    height: 720,
    format: 3,
    colorspace: 2,
    range: 1,
};

fn canvas_mix(name: u32, view: u32) -> Mix {
    Mix {
        name,
        view,
        scale: 0,
        output: CANVAS,
        refs: 0,
        encoder_only: false,
    }
}

#[derive(Debug)]
struct Model {
    calls: Vec<Call>,
    /// The request asks for a rescale (with media).
    wanted: bool,
    /// The request's target output.
    target: Output,
    /// The encoder's scale type.
    scale: i32,
    /// The encoder's video: the name of the mix that renders it, if any.
    media: Option<u32>,
    original: Option<u32>,
    mixes: Vec<Mix>,
    locked: bool,
    /// The next mix created gets this name; None makes creation fail.
    next: Option<u32>,
    created: Vec<Mix>,
    freed: Vec<u32>,
    /// A mix another encoder adds while the setup creates its own.
    racer: Option<Mix>,
}

impl Model {
    fn new(wanted: bool, mixes: Vec<Mix>, media: u32) -> Self {
        Self {
            calls: Vec::new(),
            wanted,
            target: SCALED,
            scale: 2,
            media: Some(media),
            original: None,
            mixes,
            locked: false,
            next: Some(100),
            created: Vec::new(),
            freed: Vec::new(),
            racer: None,
        }
    }

    fn find(&self, name: u32) -> Option<Mix> {
        self.mixes
            .iter()
            .chain(self.created.iter())
            .copied()
            .find(|m| m.name == name)
    }

    fn refs(&self, name: u32) -> i64 {
        self.mixes.iter().find(|m| m.name == name).unwrap().refs
    }
}

impl Encoder for Model {
    type Mix = u32;

    fn wanted(&mut self) -> bool {
        self.calls.push(Call::Wanted);
        self.wanted
    }
    fn target(&mut self) -> Output {
        self.calls.push(Call::Target);
        self.target
    }
    fn current_mix(&mut self) -> Option<u32> {
        assert!(!self.locked, "get_mix_for_video() takes the mixes mutex");
        self.calls.push(Call::CurrentMix);
        let media = self.media?;
        self.mixes.iter().find(|m| m.name == media).map(|m| m.name)
    }
    fn encoder_only(&mut self, mix: u32) -> bool {
        self.find(mix).unwrap().encoder_only
    }
    fn store_original_video(&mut self) {
        self.calls.push(Call::StoreOriginal);
        self.original = self.media;
    }
    fn lock_mixes(&mut self) {
        assert!(!self.locked);
        self.locked = true;
        self.calls.push(Call::LockMixes);
    }
    fn mix_count(&mut self) -> usize {
        assert!(self.locked);
        self.mixes.len()
    }
    fn matches(&mut self, idx: usize, current: u32, target: &Output) -> bool {
        assert!(self.locked);
        let view = self.find(current).unwrap().view;
        let mix = self.mixes[idx];
        mix.view == view && mix.scale == self.scale && mix.output == *target
    }
    fn use_mix(&mut self, idx: usize) {
        assert!(self.locked);
        self.mixes[idx].refs += 1;
        self.media = Some(self.mixes[idx].name);
        self.calls.push(Call::UseMix(self.mixes[idx].name));
    }
    fn unlock_mixes(&mut self) {
        assert!(self.locked);
        self.locked = false;
        self.calls.push(Call::UnlockMixes);
    }
    fn create_mix(&mut self, current: u32, target: &Output) -> Option<u32> {
        assert!(!self.locked);
        self.calls.push(Call::CreateMix {
            from: current,
            target: *target,
            scale: self.scale,
        });
        if let Some(racer) = self.racer.take() {
            self.mixes.push(racer);
        }
        let name = self.next?;
        self.created.push(Mix {
            name,
            view: 0,
            scale: self.scale,
            output: *target,
            refs: 0,
            encoder_only: false,
        });
        Some(name)
    }
    fn claim_mix(&mut self, mix: u32, current: u32) {
        let view = self.find(current).unwrap().view;
        let new = self.created.iter_mut().find(|m| m.name == mix).unwrap();
        new.encoder_only = true;
        new.refs = 1;
        new.view = view;
        self.calls.push(Call::ClaimMix { mix, view });
    }
    fn free_mix(&mut self, mix: u32) {
        assert!(self.locked, "the C frees the new mix under the mutex");
        self.freed.push(mix);
        self.calls.push(Call::FreeMix(mix));
    }
    fn add_mix(&mut self, mix: u32) {
        assert!(self.locked);
        let new = self
            .created
            .iter()
            .copied()
            .find(|m| m.name == mix)
            .unwrap();
        self.mixes.push(new);
        self.calls.push(Call::AddMix(mix));
    }
    fn use_new_mix(&mut self, mix: u32) {
        assert!(self.locked);
        self.media = Some(mix);
        self.calls.push(Call::UseNewMix(mix));
    }
}

/// No rescale asked: only the decision runs, and the video is untouched.
#[test]
fn not_wanted_leaves_the_video() {
    let mut m = Model::new(false, vec![canvas_mix(1, 7)], 1);
    set_up(&mut m);
    assert_eq!(m.calls, [Call::Wanted]);
    assert_eq!(m.media, Some(1));
    assert_eq!(m.original, None);
    assert_eq!(m.mixes.len(), 1);
}

/// A video no mix renders: nothing more after the lookup.
#[test]
fn no_current_mix_stops() {
    let mut m = Model::new(true, vec![canvas_mix(1, 7)], 9);
    set_up(&mut m);
    assert_eq!(m.calls, [Call::Wanted, Call::Target, Call::CurrentMix]);
    assert_eq!(m.original, None);
}

/// A mix already serving the target is reused with one more reference.
#[test]
fn existing_mix_is_reused() {
    let scaled = Mix {
        name: 2,
        view: 7,
        scale: 2,
        output: SCALED,
        refs: 1,
        encoder_only: true,
    };
    let mut m = Model::new(true, vec![canvas_mix(1, 7), scaled], 1);
    set_up(&mut m);
    assert_eq!(
        m.calls,
        [
            Call::Wanted,
            Call::Target,
            Call::CurrentMix,
            Call::StoreOriginal,
            Call::LockMixes,
            Call::UseMix(2),
            Call::UnlockMixes,
        ]
    );
    assert_eq!(m.media, Some(2));
    assert_eq!(m.original, Some(1));
    assert_eq!(m.refs(2), 2);
    assert!(m.created.is_empty());
}

/// A mix on another view, with another scale type or another output does
/// not serve; the first one that does wins.
#[test]
fn only_a_serving_mix_matches_and_the_first_wins() {
    let base = Mix {
        name: 0,
        view: 7,
        scale: 2,
        output: SCALED,
        refs: 1,
        encoder_only: true,
    };
    let mixes = vec![
        canvas_mix(1, 7),
        Mix {
            name: 2,
            view: 8,
            ..base
        },
        Mix {
            name: 3,
            scale: 1,
            ..base
        },
        Mix {
            name: 4,
            output: Output { range: 2, ..SCALED },
            ..base
        },
        Mix { name: 5, ..base },
        Mix { name: 6, ..base },
    ];
    let mut m = Model::new(true, mixes, 1);
    set_up(&mut m);
    assert!(m.calls.contains(&Call::UseMix(5)));
    assert!(!m.calls.contains(&Call::UseMix(6)));
    assert_eq!(m.media, Some(5));
    assert_eq!(m.refs(5), 2);
    assert_eq!(m.refs(6), 1);
}

/// A new target creates one encoder-only mix on the current view with one
/// reference, and a second encoder with the same target shares it.
#[test]
fn new_target_creates_one_mix_a_second_encoder_shares() {
    let mut m = Model::new(true, vec![canvas_mix(1, 7)], 1);
    set_up(&mut m);
    assert_eq!(
        m.calls,
        [
            Call::Wanted,
            Call::Target,
            Call::CurrentMix,
            Call::StoreOriginal,
            Call::LockMixes,
            Call::UnlockMixes,
            Call::CreateMix {
                from: 1,
                target: SCALED,
                scale: 2
            },
            Call::ClaimMix { mix: 100, view: 7 },
            Call::LockMixes,
            Call::AddMix(100),
            Call::UseNewMix(100),
            Call::UnlockMixes,
        ]
    );
    assert_eq!(m.media, Some(100));
    assert_eq!(m.original, Some(1));
    let new = m.find(100).unwrap();
    assert!(new.encoder_only);
    assert_eq!((new.refs, new.view), (1, 7));
    assert_eq!(m.mixes.len(), 2);

    // The second encoder, on the same core.
    let mut second = Model::new(true, m.mixes.clone(), 1);
    second.next = Some(101);
    set_up(&mut second);
    assert_eq!(second.media, Some(100));
    assert_eq!(second.refs(100), 2);
    assert!(second.created.is_empty());
    assert_eq!(second.mixes.len(), 2);
}

/// An encoder already on an encoder-only mix keeps its original video.
#[test]
fn encoder_only_current_mix_keeps_the_original() {
    let current = Mix {
        name: 2,
        view: 7,
        scale: 1,
        output: CANVAS,
        refs: 1,
        encoder_only: true,
    };
    let mut m = Model::new(true, vec![canvas_mix(1, 7), current], 2);
    m.original = Some(1);
    set_up(&mut m);
    assert!(!m.calls.contains(&Call::StoreOriginal));
    assert_eq!(m.original, Some(1));
    assert_eq!(m.media, Some(100));
}

/// A failed creation ends the setup outside the mutex, the video unchanged.
#[test]
fn failed_creation_stops() {
    let mut m = Model::new(true, vec![canvas_mix(1, 7)], 1);
    m.next = None;
    set_up(&mut m);
    assert_eq!(
        m.calls.last(),
        Some(&Call::CreateMix {
            from: 1,
            target: SCALED,
            scale: 2
        })
    );
    assert!(!m.locked);
    assert_eq!(m.media, Some(1));
    assert_eq!(m.original, Some(1));
}

/// Another encoder adds a matching mix while this one creates its own: the
/// second search finds it, it gains the reference, and the new mix is freed
/// under the mutex, never added.
#[test]
fn race_shares_the_other_mix_and_frees_the_new_one() {
    let mut m = Model::new(true, vec![canvas_mix(1, 7)], 1);
    m.racer = Some(Mix {
        name: 50,
        view: 7,
        scale: 2,
        output: SCALED,
        refs: 1,
        encoder_only: true,
    });
    set_up(&mut m);
    assert_eq!(
        m.calls[m.calls.len() - 4..],
        [
            Call::LockMixes,
            Call::UseMix(50),
            Call::FreeMix(100),
            Call::UnlockMixes,
        ]
    );
    assert_eq!(m.media, Some(50));
    assert_eq!(m.refs(50), 2);
    assert_eq!(m.freed, [100]);
    assert_eq!(m.mixes.len(), 2);
}
