//! Tier 3, #3194: what a muted source's ticks clear, on the C code and on
//! the Rust exports. Each tick is `obs_source_audio_render()` followed by
//! `obs_source_apply_audio_volume()` (the first's oracle replaces the call
//! with a recorder), on a source of the real layout.
//!
//! - The cost: once a clear has covered every mix and channel, the next one
//!   covers only what the ticks wrote since.
//! - The contract: every mix and channel reads zero after a muted tick,
//!   whatever the ticks before wrote, with changing mixers and channel
//!   counts, for sources with and without an `audio_render` callback, and
//!   whatever a plugin writes through `obs_source_get_audio_mix()`.
//! - The reference for every sample is a source that takes the full clear on
//!   each muted tick, as the original does.

use core::ffi::c_void;

use obs_source::ffi::source_audio_buffer_getters::obs_source_get_audio_mix;
use obs_source::ffi::source_audio_render_steps::obs_source_audio_render;
use obs_source::ffi::source_audio_volume_apply::obs_source_apply_audio_volume;
use proptest::prelude::*;

/// `struct oracle_rs_fields`.
#[repr(C)]
#[derive(Default)]
struct Fields {
    audio_ts: u64,
    audio_mixers: u32,
    output_flags: u32,
    input_bytes: usize,
    input_skip: usize,
    has_output: bool,
    has_mix_buf: bool,
    audio_render: bool,
    audio_mix: bool,
    has_data: bool,
    audio_pending: bool,
}

/// `struct oracle_rs_script`.
#[repr(C)]
#[derive(Default)]
struct Script {
    render_ok: bool,
    render_ts: u64,
    mix_ok: bool,
    mix_ts: u64,
    clobber: u32,
    clob_mixers: u32,
    clob_ts: u64,
}

unsafe extern "C" {
    fn oracle_rs_source_new(fields: *const Fields, seed: u32) -> *mut c_void;
    fn oracle_rs_source_free(source: *mut c_void);
    fn oracle_rs_out_samples() -> usize;
    fn oracle_rs_out(source: *mut c_void) -> *mut f32;
    fn oracle_rs_set_volume(source: *mut c_void, audio_mixers: u32, volume: f32, muted: bool);
    fn oracle_rs_queue_volume(source: *mut c_void, volume: f32);
    fn oracle_rs_shared(source: *const c_void) -> bool;
    fn oracle_rs_forget_zero(source: *mut c_void);
    fn oracle_obs_source_get_audio_mix(source: *const c_void, audio: *mut c_void);
    fn oracle_rs_watch(source: *mut c_void, script: *const Script);
    fn oracle_rs_render(s: *mut c_void, mixers: u32, channels: usize, rate: usize, size: usize);
    fn oracle_avap_apply(source: *mut c_void, mixers: u32, channels: usize, sample_rate: usize);
}

const TS: u64 = 10_000_000_000_000;
const RATE: usize = 48_000;
const FRAMES: usize = 1024;
const TICK: usize = FRAMES * 4;
const MIXES: usize = 6;
const MAX_CHANNELS: usize = 8;
const MARK: f32 = -7.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    C,
    Rust,
    /// The C code with the full clear on every tick.
    Reference,
}

#[derive(Debug, Clone, Copy)]
struct Tick {
    audio_mixers: u32,
    mixers: u32,
    channels: usize,
    volume: f32,
    muted: bool,
}

const MUTED: Tick = Tick {
    audio_mixers: 1,
    mixers: 1,
    channels: 2,
    volume: 1.0,
    muted: true,
};

/// A source whose buffers start with noise.
struct Source {
    side: Side,
    raw: *mut c_void,
}

impl Source {
    fn new(side: Side, custom: bool) -> Self {
        let fields = Fields {
            audio_ts: TS,
            input_bytes: TICK,
            has_output: true,
            audio_render: custom,
            has_data: custom,
            ..Fields::default()
        };
        // SAFETY: live fields; the source is freed on drop.
        let raw = unsafe { oracle_rs_source_new(&fields, 3194) };
        Self { side, raw }
    }

    fn samples(&mut self) -> &mut [f32] {
        // SAFETY: the live source's buffers, one allocation of that length.
        unsafe { core::slice::from_raw_parts_mut(oracle_rs_out(self.raw), oracle_rs_out_samples()) }
    }

    /// The buffers as a plugin gets them.
    fn public_mix(&self) -> [[*mut f32; MAX_CHANNELS]; MIXES] {
        let mut mix = [[core::ptr::null_mut(); MAX_CHANNELS]; MIXES];
        let out = (&raw mut mix).cast();
        // SAFETY: a live source; `mix` has struct obs_source_audio_mix's
        // layout.
        unsafe {
            match self.side {
                Side::C | Side::Reference => oracle_obs_source_get_audio_mix(self.raw, out),
                Side::Rust => obs_source_get_audio_mix(self.raw, out),
            }
        }
        mix
    }

    fn render(&mut self, t: Tick) {
        let script = Script {
            render_ok: true,
            render_ts: TS,
            // No mark of the recorder in the buffers.
            clobber: 16,
            ..Script::default()
        };
        // SAFETY: a live source with output buffers and a tick of input.
        unsafe {
            oracle_rs_set_volume(self.raw, t.audio_mixers, t.volume, t.muted);
            oracle_rs_watch(self.raw, &script);
            match self.side {
                Side::C | Side::Reference => {
                    oracle_rs_render(self.raw, t.mixers, t.channels, RATE, TICK)
                }
                Side::Rust => obs_source_audio_render(self.raw, t.mixers, t.channels, RATE, TICK),
            }
        }
    }

    fn apply(&mut self, t: Tick) {
        // SAFETY: as in `render`.
        unsafe {
            match self.side {
                Side::C => oracle_avap_apply(self.raw, t.mixers, t.channels, RATE),
                Side::Reference => {
                    oracle_rs_forget_zero(self.raw);
                    oracle_avap_apply(self.raw, t.mixers, t.channels, RATE);
                }
                Side::Rust => obs_source_apply_audio_volume(self.raw, t.mixers, t.channels, RATE),
            }
        }
    }

    fn tick(&mut self, t: Tick) {
        self.render(t);
        self.apply(t);
    }

    /// A tick whose volume step finds a mark in every sample: how many it
    /// clears. The marks it leaves are zeroed again.
    fn cleared_by(&mut self, t: Tick) -> usize {
        self.render(t);
        self.samples().fill(MARK);
        self.apply(t);
        let cleared = self.samples().iter().filter(|s| **s == 0.0).count();
        self.samples().fill(0.0);
        cleared
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        // SAFETY: made by `oracle_rs_source_new`, freed once.
        unsafe { oracle_rs_source_free(self.raw) };
    }
}

fn is_silent(source: &mut Source) -> bool {
    source.samples().iter().all(|s| s.to_bits() == 0)
}

/// The clears of two stereo ticks, then on 3 mixes, in 5.1, and in stereo.
fn clears(source: &mut Source) -> [usize; 5] {
    let three = Tick {
        audio_mixers: 0b10_0101,
        mixers: 0b11_1111,
        ..MUTED
    };
    let surround = Tick {
        channels: 6,
        ..MUTED
    };
    [MUTED, MUTED, three, surround, MUTED].map(|t| source.cleared_by(t))
}

#[test]
fn a_repeated_muted_tick_clears_only_what_it_wrote() {
    for side in [Side::C, Side::Rust] {
        // Another test can hand out a source with the same table entry: take
        // the next source then. All stay alive, so each has its own address.
        let mut sources = Vec::new();
        let cleared = loop {
            assert!(sources.len() < 100, "every source counts as shared");
            let mut source = Source::new(side, false);
            let cleared = clears(&mut source);
            // SAFETY: a live source.
            let shared = unsafe { oracle_rs_shared(source.raw) };
            sources.push(source);
            if !shared {
                break cleared;
            }
        };
        let every = MIXES * MAX_CHANNELS;
        let expected = [every, 2, 6, 6, 2].map(|channels| channels * FRAMES);
        assert_eq!(cleared, expected, "{side:?}");
    }
}

/// A source whose buffers a plugin has keeps the full clear.
#[test]
fn a_shared_source_keeps_the_full_clear() {
    // All alive at once: a freed address would keep its table entry.
    for source in &mut [Side::C, Side::Rust].map(|side| Source::new(side, false)) {
        source.tick(MUTED);
        source.public_mix();
        assert_eq!(clears(source), [MIXES * MAX_CHANNELS * FRAMES; 5]);
    }
}

#[test]
fn a_custom_render_keeps_the_full_clear() {
    for side in [Side::C, Side::Rust] {
        let mut source = Source::new(side, true);
        for _ in 0..3 {
            assert_eq!(
                source.cleared_by(MUTED),
                MIXES * MAX_CHANNELS * FRAMES,
                "{side:?}: the callback can write every buffer"
            );
        }
    }
}

/// A queued volume multiplies all of the source's mixes, also those the tick
/// left out and cleared, and an infinite one makes NaN of their zeros.
#[test]
fn a_mix_multiplied_by_a_queued_volume_is_cleared_again() {
    for side in [Side::C, Side::Rust] {
        let mut source = Source::new(side, false);
        source.tick(MUTED);
        let both = Tick {
            audio_mixers: 0b11,
            channels: 8,
            muted: false,
            ..MUTED
        };
        // SAFETY: a live source.
        unsafe { oracle_rs_queue_volume(source.raw, f32::INFINITY) };
        source.tick(both);
        assert!(source.samples().iter().any(|s| s.is_nan()), "{side:?}");
        source.tick(MUTED);
        assert!(is_silent(&mut source), "{side:?}");
    }
}

/// A plugin's writes through the public pointers, in a channel the stereo
/// ticks do not touch, are cleared by the next muted tick. The pointers stay
/// valid as long as the source, so they are used again without a new call.
#[test]
fn a_write_through_the_public_mix_is_cleared() {
    // All alive at once: a freed address would keep its table entry.
    for source in &mut [Side::Reference, Side::C, Side::Rust].map(|side| Source::new(side, false)) {
        let side = source.side;
        source.tick(MUTED);
        assert!(is_silent(source), "{side:?}");
        let mix = source.public_mix();
        for tick in 0..4 {
            // SAFETY: mix 0, channel 7 and mix 5, channel 2 of the live source.
            unsafe {
                mix[0][7].write(1.0);
                mix[5][2].add(FRAMES - 1).write(-0.0);
            }
            source.tick(MUTED);
            assert!(is_silent(source), "{side:?}, tick {tick}");
        }
    }
}

fn same_bits(a: &mut Source, b: &mut Source) -> bool {
    let b = b.samples();
    a.samples()
        .iter()
        .zip(b.iter())
        .all(|(a, b)| a.to_bits() == b.to_bits())
}

/// Before which tick a plugin asks for the buffers, and what it writes there
/// before that tick and each one after it.
type Plugin = Option<(usize, usize, usize, usize)>;

fn plugin() -> impl Strategy<Value = Plugin> {
    proptest::option::of((0usize..12, 0..MIXES, 0..MAX_CHANNELS, 0..FRAMES))
}

fn ticks() -> impl Strategy<Value = Vec<Tick>> {
    // An infinite volume makes NaN of a zero.
    let volume = prop_oneof![Just(0.0f32), Just(0.5), Just(1.0), Just(f32::INFINITY)];
    let tick = (0u32..64, 0u32..64, 1usize..=8, volume, any::<bool>()).prop_map(
        |(audio_mixers, mixers, channels, volume, muted)| Tick {
            audio_mixers,
            mixers,
            channels,
            volume,
            muted,
        },
    );
    proptest::collection::vec(tick, 1..12)
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(64),
        ..ProptestConfig::default()
    })]

    /// Silence after every clear, and the reference's bits after every tick.
    #[test]
    fn a_muted_tick_leaves_every_mix_silent(
        ticks in ticks(),
        custom in any::<bool>(),
        plugin in plugin(),
    ) {
        let mut reference = Source::new(Side::Reference, custom);
        let mut sides = [Source::new(Side::C, custom), Source::new(Side::Rust, custom)];
        let mut kept = Vec::new();
        for (i, t) in ticks.iter().enumerate() {
            if let Some((first, mix, channel, frame)) = plugin {
                if i == first {
                    kept.push(reference.public_mix()[mix][channel]);
                    kept.extend(sides.iter().map(|s| s.public_mix()[mix][channel]));
                }
                for buffer in &kept {
                    // SAFETY: a channel of a live source, `frame` below its
                    // length.
                    unsafe { buffer.add(frame).write(1.0) };
                }
            }
            reference.tick(*t);
            if t.muted || t.volume == 0.0 {
                prop_assert!(is_silent(&mut reference), "tick {}", i);
            }
            for side in &mut sides {
                side.tick(*t);
                prop_assert!(same_bits(side, &mut reference), "{:?}, tick {}", side.side, i);
            }
        }
    }
}
