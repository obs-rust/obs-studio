//! Tier 3: the original C `obs_source_apply_audio_volume()`
//! (`source_audio_volume_apply.c`, the extracted file compiled renamed, with
//! the oracle's original `get_source_volume()`, volume decisions, placement
//! steps and multiply kernels) against the Rust export, each call on its own
//! real-layout source set to the same fields, queue and output samples.
//! Both lock `audio_actions_mutex` through the oracle's recording
//! `pthread_mutex_lock()`/`_unlock()` (the Rust side through the production
//! adapters). The fields after the call (the volume by its bits and the stop
//! times `get_source_volume()` writes included), the queue left, every
//! sample of the six mixes and eight channels by its bits, the lock and
//! unlock order with the queue's length at each, and every other byte of the
//! source must match (where a NaN sample meets a NaN volume, any NaN, as
//! in `volume_mul_parity`: which payload the C keeps depends on how the
//! kernels are compiled), over a grid of source states, queues, tick and source
//! mixers, channel counts and sample rates, and a proptest. Six mutants,
//! built on the same adapters and the same safe core, must not.
//!
//! Intentional difference (#3194): the Rust tick clear memsets only the
//! mixes in both `audio_mixers` and the tick's `mixers`, with a sample count
//! of `AUDIO_OUTPUT_FRAMES * channels` each; the C reference keeps the full
//! clear. The cases offer a non-custom source the buffer
//! `process_audio_source_tick()` leaves it (only those mixes and channels can
//! be nonzero, everything else zero), so the comparison stays bit-exact. A
//! custom `audio_render` source has no tick: both sides keep its full clear.
//!
//! One exclusion: on MSVC x64, where
//! `util_mul_div64()` is `_umul128()` and `_udiv128()`, the C's division
//! faults (the process dies) when an action's frame does not fit in 64 bits,
//! which takes a rate above 1e9 Hz; a random case that would reach one runs
//! at 1e9 Hz there instead (`audio_place_parity` has the same exclusion).
use core::ffi::{c_int, c_void};
use obs_source::audio_volume_apply::{self, Action, ActionKind, FRAMES, Host};
use obs_source::ffi::{source_audio_volume_apply as rust, source_muted_volume, source_volume_mul};
use proptest::prelude::*;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct Fields {
    audio_ts: u64,
    delay: [u64; 2],
    stop: [u64; 2],
    audio_mixers: u32,
    volume: f32,
    enabled: bool,
    muted: bool,
    key_enabled: [bool; 2],
    pressed: [bool; 2],
    /// `info.audio_render != NULL`: the custom full-clear path (#3194).
    custom: bool,
}

/// [`Fields`] with the volume by its bits.
type FieldsKey = (
    u64,
    [u64; 2],
    [u64; 2],
    u32,
    u32,
    bool,
    bool,
    [bool; 2],
    [bool; 2],
    bool,
);

impl Fields {
    /// Everything, the volume by its bits.
    fn key(&self) -> FieldsKey {
        (
            self.audio_ts,
            self.delay,
            self.stop,
            self.audio_mixers,
            self.volume.to_bits(),
            self.enabled,
            self.muted,
            self.key_enabled,
            self.pressed,
            self.custom,
        )
    }
}

/// `MAX_AUDIO_MIXES` and `MAX_AUDIO_CHANNELS` (`media-io/audio-io.h`).
const MIXES: usize = 6;
const CHANNELS_ALL: usize = 8;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct CAction {
    timestamp: u64,
    kind: c_int,
    vol: f32,
    set: bool,
}

const EVENTS: usize = 64;

#[repr(C)]
struct Log {
    events: u32,
    kind: [u32; EVENTS],
    queue: [u64; EVENTS],
}

unsafe extern "C" {
    fn oracle_avap_source_new() -> *mut c_void;
    fn oracle_avap_source_free(source: *mut c_void);
    fn oracle_avap_samples() -> usize;
    fn oracle_avap_set(
        source: *mut c_void,
        fields: *const Fields,
        actions: *const CAction,
        num_actions: usize,
        samples: *const f32,
    );
    fn oracle_avap_get(
        source: *const c_void,
        fields: *mut Fields,
        actions: *mut CAction,
        cap: usize,
        samples: *mut f32,
    ) -> usize;
    fn oracle_avap_same(a: *const c_void, b: *const c_void) -> bool;
    fn oracle_avap_watch(source: *mut c_void);
    fn oracle_avap_log(out: *mut Log);
    fn oracle_avap_apply(source: *mut c_void, mixers: u32, channels: usize, sample_rate: usize);

    // The production adapters, for the mutants.
    fn obs_source_audio_volume_apply_lock(source: *mut c_void);
    fn obs_source_audio_volume_apply_unlock(source: *mut c_void);
    fn obs_source_audio_volume_apply_action_count(source: *const c_void) -> usize;
    fn obs_source_audio_volume_apply_action_timestamp(source: *const c_void, index: usize) -> u64;
    fn obs_source_audio_volume_apply_action_type(source: *const c_void, index: usize) -> c_int;
    fn obs_source_audio_volume_apply_action_vol(source: *const c_void, index: usize) -> f32;
    fn obs_source_audio_volume_apply_action_set(source: *const c_void, index: usize) -> bool;
    fn obs_source_audio_volume_apply_erase_action(source: *mut c_void, index: usize);
    fn obs_source_audio_volume_apply_audio_ts(source: *const c_void) -> u64;
    fn obs_source_audio_volume_apply_audio_mixers(source: *const c_void) -> u32;
    fn obs_source_audio_volume_apply_has_audio_render(source: *const c_void) -> bool;
    fn obs_source_audio_volume_apply_set_volume(source: *mut c_void, volume: f32);
    fn obs_source_audio_volume_apply_set_muted(source: *mut c_void, muted: bool);
    fn obs_source_audio_volume_apply_set_push_to_talk_pressed(source: *mut c_void, pressed: bool);
    fn obs_source_audio_volume_apply_set_push_to_mute_pressed(source: *mut c_void, pressed: bool);
    fn obs_source_audio_volume_apply_clear(source: *mut c_void);
    fn obs_source_audio_volume_apply_clear_mix(source: *mut c_void, mix: usize, samples: usize);
    fn obs_source_audio_volume_apply_output(
        source: *mut c_void,
        mix: usize,
        channel: usize,
    ) -> *mut f32;
}

const VOL: c_int = 0;
const MUTE: c_int = 1;
const PTT: c_int = 2;
const PTM: c_int = 3;
const MS: u64 = 1_000_000;
const T: u64 = 10_000 * MS;
const TICK: u64 = 21_333_333;
const SEC: u64 = 1_000_000_000;

/// Whether `util_mul_div64()` is the 128-bit math that faults on overflow.
const UDIV128: bool = cfg!(all(target_env = "msvc", target_arch = "x86_64"));

/// The exports' core on the adapters, with one change each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mutant {
    /// An active mix 0 is left uncleared.
    SkipsMixZero,
    /// A mute action sets push-to-mute.
    MuteSetsPtm,
    /// The queue is read and written without the mutex.
    NoLock,
    /// The clear covers mix 0 only.
    ClearsMixZero,
    /// `get_source_volume()` is always asked at `audio_ts`.
    VolumeAtAudioTs,
    /// The block multiply covers one channel.
    OneChannelBlock,
}

const MUTANTS: [Mutant; 6] = [
    Mutant::SkipsMixZero,
    Mutant::MuteSetsPtm,
    Mutant::NoLock,
    Mutant::ClearsMixZero,
    Mutant::VolumeAtAudioTs,
    Mutant::OneChannelBlock,
];

#[derive(Debug, Clone, Copy)]
enum Side {
    C,
    Rust,
    Mutant(Mutant),
}

#[derive(Clone, Copy)]
struct Src(*mut c_void);

struct MutantHost(Mutant);

// SAFETY (every call): the oracle's live source with its buffers, called as
// the core calls the production host.
impl Host for MutantHost {
    type Source = Src;
    fn lock_actions(&self, s: Src) {
        if self.0 != Mutant::NoLock {
            unsafe { obs_source_audio_volume_apply_lock(s.0) }
        }
    }
    fn unlock_actions(&self, s: Src) {
        if self.0 != Mutant::NoLock {
            unsafe { obs_source_audio_volume_apply_unlock(s.0) }
        }
    }
    fn action_count(&self, s: Src) -> usize {
        unsafe { obs_source_audio_volume_apply_action_count(s.0) }
    }
    fn action(&self, s: Src, index: usize) -> Action {
        unsafe {
            let timestamp = obs_source_audio_volume_apply_action_timestamp(s.0, index);
            let kind = match obs_source_audio_volume_apply_action_type(s.0, index) {
                VOL => ActionKind::Volume(obs_source_audio_volume_apply_action_vol(s.0, index)),
                MUTE => ActionKind::Mute(obs_source_audio_volume_apply_action_set(s.0, index)),
                PTT => ActionKind::PushToTalk(obs_source_audio_volume_apply_action_set(s.0, index)),
                PTM => ActionKind::PushToMute(obs_source_audio_volume_apply_action_set(s.0, index)),
                _ => ActionKind::Other,
            };
            Action { timestamp, kind }
        }
    }
    fn erase_action(&self, s: Src, index: usize) {
        unsafe { obs_source_audio_volume_apply_erase_action(s.0, index) }
    }
    fn audio_ts(&self, s: Src) -> u64 {
        unsafe { obs_source_audio_volume_apply_audio_ts(s.0) }
    }
    fn audio_mixers(&self, s: Src) -> u32 {
        unsafe { obs_source_audio_volume_apply_audio_mixers(s.0) }
    }
    fn has_audio_render(&self, s: Src) -> bool {
        unsafe { obs_source_audio_volume_apply_has_audio_render(s.0) }
    }
    fn source_volume(&self, s: Src, os_time: u64) -> f32 {
        let os_time = if self.0 == Mutant::VolumeAtAudioTs {
            self.audio_ts(s)
        } else {
            os_time
        };
        unsafe { source_muted_volume::get_source_volume(s.0, os_time) }
    }
    fn set_volume(&self, s: Src, volume: f32) {
        unsafe { obs_source_audio_volume_apply_set_volume(s.0, volume) }
    }
    fn set_muted(&self, s: Src, muted: bool) {
        unsafe {
            if self.0 == Mutant::MuteSetsPtm {
                obs_source_audio_volume_apply_set_push_to_mute_pressed(s.0, muted);
            } else {
                obs_source_audio_volume_apply_set_muted(s.0, muted);
            }
        }
    }
    fn set_push_to_talk_pressed(&self, s: Src, pressed: bool) {
        unsafe { obs_source_audio_volume_apply_set_push_to_talk_pressed(s.0, pressed) }
    }
    fn set_push_to_mute_pressed(&self, s: Src, pressed: bool) {
        unsafe { obs_source_audio_volume_apply_set_push_to_mute_pressed(s.0, pressed) }
    }
    fn clear_output(&self, s: Src) {
        unsafe {
            if self.0 == Mutant::ClearsMixZero {
                let out = obs_source_audio_volume_apply_output(s.0, 0, 0);
                source_volume_mul::obs_source_volume_mul_block(out, FRAMES * 8, 0.0);
            } else {
                obs_source_audio_volume_apply_clear(s.0);
            }
        }
    }
    fn clear_output_mix(&self, s: Src, mix: usize, samples: usize) {
        unsafe {
            if self.0 == Mutant::ClearsMixZero {
                if mix == 0 {
                    let out = obs_source_audio_volume_apply_output(s.0, 0, 0);
                    source_volume_mul::obs_source_volume_mul_block(out, FRAMES * 8, 0.0);
                }
            } else if !(self.0 == Mutant::SkipsMixZero && mix == 0) {
                obs_source_audio_volume_apply_clear_mix(s.0, mix, samples);
            }
        }
    }
    fn mul_block(&self, s: Src, mix: usize, samples: usize, vol: f32) {
        let samples = if self.0 == Mutant::OneChannelBlock {
            FRAMES
        } else {
            samples
        };
        unsafe {
            let out = obs_source_audio_volume_apply_output(s.0, mix, 0);
            source_volume_mul::obs_source_volume_mul_block(out, samples, vol);
        }
    }
    fn mul_data(&self, s: Src, mix: usize, channel: usize, vol_data: &[f32; FRAMES]) {
        unsafe {
            let out = obs_source_audio_volume_apply_output(s.0, mix, channel);
            source_volume_mul::obs_source_volume_mul_data(out, vol_data.as_ptr(), FRAMES);
        }
    }
}

#[derive(Debug, Clone)]
struct Case {
    fields: Fields,
    actions: Vec<CAction>,
    mixers: u32,
    channels: usize,
    sample_rate: usize,
    seed: u32,
}

#[derive(Debug, PartialEq)]
struct Outcome {
    fields: FieldsKey,
    queue: Vec<(u64, c_int, u32, bool)>,
    samples: Vec<u32>,
    log: Vec<(u32, u64)>,
}

/// The samples a case starts with: a spread of values from its seed, with
/// zeros, signed zeros, subnormals, infinities and a NaN among them.
fn samples(seed: u32, n: usize) -> Vec<f32> {
    let mut x = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
    (0..n)
        .map(|i| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            match i % 257 {
                0 => 0.0,
                1 => -0.0,
                2 => f32::from_bits(1),
                3 => f32::INFINITY,
                4 => f32::NEG_INFINITY,
                5 => f32::NAN,
                _ => (f64::from(x >> 8) / f64::from(1_u32 << 23) - 1.0) as f32,
            }
        })
        .collect()
}

/// The buffer a non-custom source reaches the apply step with:
/// `process_audio_source_tick()` wrote mix 0, copied or cleared mixes 1 to 5
/// for the tick's `channels`, and left every other mix and channel zero. The
/// C reference clears the whole buffer; zeroing what the tick already left
/// zero keeps the comparison bit-exact (#3194). A custom source skips the
/// tick, so its samples stay as generated.
fn tick_precondition(case: &Case, mut samples: Vec<f32>) -> Vec<f32> {
    if case.fields.custom {
        return samples;
    }
    let active = case.fields.audio_mixers & case.mixers;
    for mix in 0..MIXES {
        for channel in 0..CHANNELS_ALL {
            if channel < case.channels && active & (1 << mix) != 0 {
                continue;
            }
            let base = (mix * CHANNELS_ALL + channel) * FRAMES;
            if let Some(plane) = samples.get_mut(base..base + FRAMES) {
                plane.fill(0.0);
            }
        }
    }
    samples
}

/// Runs one side on a fresh source; returns what it left and the source.
fn run(case: &Case, side: Side) -> (Outcome, *mut c_void) {
    // SAFETY: the oracle's fixtures, freed by the caller.
    unsafe {
        let n = oracle_avap_samples();
        let source = oracle_avap_source_new();
        let start = tick_precondition(case, samples(case.seed, n));
        oracle_avap_set(
            source,
            &case.fields,
            case.actions.as_ptr(),
            case.actions.len(),
            start.as_ptr(),
        );
        oracle_avap_watch(source);
        match side {
            Side::C => oracle_avap_apply(source, case.mixers, case.channels, case.sample_rate),
            Side::Rust => rust::obs_source_apply_audio_volume(
                source,
                case.mixers,
                case.channels,
                case.sample_rate,
            ),
            Side::Mutant(m) => audio_volume_apply::apply_audio_volume(
                &MutantHost(m),
                Src(source),
                case.mixers,
                case.channels,
                case.sample_rate,
            ),
        }
        let mut log = Log {
            events: 0,
            kind: [0; EVENTS],
            queue: [0; EVENTS],
        };
        oracle_avap_log(&mut log);
        oracle_avap_watch(core::ptr::null_mut());

        let mut fields = Fields::default();
        let mut queue = vec![CAction::default(); 16];
        let mut out = vec![0.0_f32; n];
        let count = oracle_avap_get(
            source,
            &mut fields,
            queue.as_mut_ptr(),
            queue.len(),
            out.as_mut_ptr(),
        );
        queue.truncate(count);
        let events = usize::try_from(log.events).unwrap();
        (
            Outcome {
                fields: fields.key(),
                queue: queue
                    .iter()
                    .map(|a| (a.timestamp, a.kind, a.vol.to_bits(), a.set))
                    .collect(),
                samples: out
                    .iter()
                    .zip(&start)
                    .map(|(s, before)| {
                        // A NaN sample times a NaN volume carries either
                        // payload (volume_mul_parity): any NaN matches there.
                        if s.is_nan() && before.is_nan() {
                            f32::NAN.to_bits()
                        } else {
                            s.to_bits()
                        }
                    })
                    .collect(),
                log: log.kind[..events]
                    .iter()
                    .copied()
                    .zip(log.queue[..events].iter().copied())
                    .collect(),
            },
            source,
        )
    }
}

/// The C and `side` on the case: whether they left the same.
fn same(case: &Case, side: Side) -> bool {
    let (c, c_source) = run(case, Side::C);
    let (other, other_source) = run(case, side);
    // SAFETY: both sources are live.
    let bytes = unsafe { oracle_avap_same(c_source, other_source) };
    // SAFETY: freed once each.
    unsafe {
        oracle_avap_source_free(c_source);
        oracle_avap_source_free(other_source);
    }
    c == other && bytes
}

/// Where two outcomes differ, without the samples that agree.
fn summary(c: &Outcome, r: &Outcome) -> String {
    let diff = c
        .samples
        .iter()
        .zip(&r.samples)
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(i, (a, b))| (i, f32::from_bits(*a), f32::from_bits(*b)))
        .take(4)
        .collect::<Vec<_>>();
    format!(
        "fields {:?} / {:?}\nqueue {:?} / {:?}\nlog {:?} / {:?}\nsamples (index, C, Rust) {diff:?}",
        c.fields, r.fields, c.queue, r.queue, c.log, r.log
    )
}

fn check(case: &Case) {
    let (c, c_source) = run(case, Side::C);
    let (r, r_source) = run(case, Side::Rust);
    // SAFETY: both sources are live, then freed once each.
    let bytes = unsafe { oracle_avap_same(c_source, r_source) };
    unsafe {
        oracle_avap_source_free(c_source);
        oracle_avap_source_free(r_source);
    }
    if c != r {
        let diff = c.samples.iter().zip(&r.samples).position(|(a, b)| a != b);
        panic!(
            "{case:?}\nfields {:?} / {:?}\nqueue {:?} / {:?}\nlog {:?} / {:?}\nfirst sample diff {diff:?}",
            c.fields, r.fields, c.queue, r.queue, c.log, r.log
        );
    }
    assert!(bytes, "{case:?}: the sources' other bytes differ");
}

fn action(timestamp: u64, kind: c_int, vol: f32, set: bool) -> CAction {
    CAction {
        timestamp,
        kind,
        vol,
        set,
    }
}

/// A timestamp at a frame of the tick that is a multiple of 48.
const fn at(frame: u64) -> u64 {
    T + frame * MS / 48
}

fn states() -> Vec<Fields> {
    let plain = Fields {
        audio_ts: T,
        volume: 1.0,
        enabled: true,
        ..Fields::default()
    };
    let with = |f: &dyn Fn(&mut Fields)| {
        let mut s = plain;
        f(&mut s);
        s
    };
    vec![
        plain,
        with(&|s| s.volume = 0.5),
        with(&|s| s.volume = 2.0),
        with(&|s| s.volume = 0.0),
        with(&|s| s.volume = -0.0),
        with(&|s| s.volume = f32::NAN),
        with(&|s| s.volume = 1.000_05),
        with(&|s| s.volume = 0.000_05),
        with(&|s| s.muted = true),
        with(&|s| s.enabled = false),
        with(&|s| s.key_enabled = [false, true]),
        with(&|s| {
            s.key_enabled = [false, true];
            s.pressed = [false, true];
            s.delay = [0, 300 * MS];
        }),
        with(&|s| {
            s.key_enabled = [true, false];
            s.pressed = [true, false];
            s.volume = 0.5;
        }),
        with(&|s| {
            s.key_enabled = [true, true];
            s.stop = [T + 5 * MS, T + 15 * MS];
            s.volume = 0.25;
        }),
        with(&|s| s.custom = true),
        with(&|s| {
            s.custom = true;
            s.muted = true;
        }),
    ]
}

fn queues() -> Vec<Vec<CAction>> {
    vec![
        vec![],
        vec![action(at(480), VOL, 0.5, false)],
        vec![action(T + TICK, VOL, 0.5, false)],
        vec![action(T + TICK - 1, VOL, 0.25, false)],
        vec![action(T - 5 * MS, VOL, 0.25, false)],
        vec![
            action(at(96), VOL, 0.5, false),
            action(at(960), VOL, 0.25, false),
            action(T + 30 * MS, VOL, 2.0, false),
            action(T, VOL, 4.0, false),
        ],
        vec![
            action(at(96), MUTE, 0.0, true),
            action(at(480), VOL, 0.5, false),
            action(at(960), MUTE, 0.0, false),
        ],
        vec![
            action(at(240), PTT, 0.0, true),
            action(at(720), PTT, 0.0, false),
        ],
        vec![action(at(480), PTM, 0.0, true)],
        vec![
            action(at(48), 7, 0.75, false),
            action(at(96), -1, 0.5, false),
        ],
        vec![
            action(at(480), VOL, 0.5, false),
            action(T - MS, VOL, 0.25, false),
        ],
        vec![
            action(T, VOL, f32::NAN, false),
            action(at(1008), MUTE, 0.0, true),
            action(T + TICK, PTM, 0.0, true),
            action(at(1056), PTT, 0.0, true),
        ],
    ]
}

const MIXERS: [u32; 5] = [0, 0x3f, 0x15, 0x01, 0x40];
const AUDIO_MIXERS: [u32; 4] = [0, 0x3f, 0x2a, 0x21];

#[test]
fn matches_c_over_states_queues_and_mixers() {
    let mut i = 0_u64;
    let mut ran = 0;
    for fields in states() {
        for actions in queues() {
            for mixers in MIXERS {
                for audio_mixers in AUDIO_MIXERS {
                    i += 1;
                    if !obs_c_oracle::parity::keep(i) {
                        continue;
                    }
                    let mut fields = fields;
                    fields.audio_mixers = audio_mixers;
                    check(&Case {
                        fields,
                        actions: actions.clone(),
                        mixers,
                        channels: 2,
                        sample_rate: 48_000,
                        seed: u32::try_from(i).unwrap(),
                    });
                    ran += 1;
                }
            }
        }
    }
    assert!(ran > 0);
}

#[test]
fn matches_c_over_channels_and_sample_rates() {
    let states = states();
    let queues = queues();
    for fields in [states[0], states[1], states[11]] {
        for actions in [&queues[0], &queues[1], &queues[5], &queues[7]] {
            for channels in [0, 1, 2, 6, 8] {
                for sample_rate in [48_000, 44_100, 1, 0, usize::MAX] {
                    let mut fields = fields;
                    fields.audio_mixers = 0x3f;
                    check(&Case {
                        fields,
                        actions: actions.clone(),
                        mixers: 0x15,
                        channels,
                        sample_rate,
                        seed: 7,
                    });
                }
            }
        }
    }
}

#[test]
fn matches_c_at_the_clocks_ends() {
    for audio_ts in [1, TICK, u64::MAX - TICK, u64::MAX - 1, u64::MAX] {
        for timestamp in [0, 1, audio_ts, audio_ts.wrapping_add(1), u64::MAX] {
            let fields = Fields {
                audio_ts,
                volume: 0.5,
                enabled: true,
                audio_mixers: 0x3f,
                ..Fields::default()
            };
            check(&Case {
                fields,
                actions: vec![action(timestamp, VOL, 0.25, false)],
                mixers: 0x3f,
                channels: 2,
                sample_rate: 48_000,
                seed: 3,
            });
        }
    }
}

#[test]
fn rejects_each_mutant() {
    let states = states();
    let queues = queues();
    let case = |fields: Fields, actions: &Vec<CAction>, mixers, audio_mixers| {
        let mut fields = fields;
        fields.audio_mixers = audio_mixers;
        Case {
            fields,
            actions: actions.clone(),
            mixers,
            channels: 2,
            sample_rate: 48_000,
            seed: 11,
        }
    };
    let witnesses = [
        (
            Mutant::SkipsMixZero,
            case(states[8], &queues[0], 0x3f, 0x01),
        ),
        (Mutant::MuteSetsPtm, case(states[0], &queues[6], 0x3f, 0x3f)),
        (Mutant::NoLock, case(states[1], &queues[0], 0x3f, 0x3f)),
        (
            Mutant::ClearsMixZero,
            case(states[8], &queues[0], 0x3f, 0x3f),
        ),
        (
            Mutant::VolumeAtAudioTs,
            case(states[10], &queues[7], 0x3f, 0x3f),
        ),
        (
            Mutant::OneChannelBlock,
            case(states[1], &queues[0], 0x3f, 0x3f),
        ),
    ];
    assert_eq!(witnesses.len(), MUTANTS.len());
    for (mutant, case) in &witnesses {
        assert!(same(case, Side::Rust), "{mutant:?}: the export differs");
        assert!(
            !same(case, Side::Mutant(*mutant)),
            "{mutant:?} matched the C"
        );
    }
}

fn any_fields() -> impl Strategy<Value = Fields> {
    let time = prop_oneof![
        prop::sample::select(vec![0, 1, T, T + TICK, u64::MAX]),
        (T - 50 * MS..T + 50 * MS),
        any::<u64>(),
    ];
    (
        (
            time.clone(),
            [time.clone(), time.clone()],
            [time.clone(), time],
        ),
        any::<u32>(),
        prop_oneof![
            prop::sample::select(vec![0.0_f32, -0.0, 1.0, 0.5, 2.0, 1.000_05, f32::NAN]),
            any::<u32>().prop_map(f32::from_bits),
        ],
        any::<[bool; 7]>(),
    )
        .prop_map(
            |((audio_ts, delay, stop), audio_mixers, volume, b)| Fields {
                audio_ts,
                delay,
                stop,
                audio_mixers,
                volume,
                enabled: b[0],
                muted: b[1],
                key_enabled: [b[2], b[3]],
                pressed: [b[4], b[5]],
                custom: b[6],
            },
        )
}

fn any_actions(audio_ts: u64) -> impl Strategy<Value = Vec<CAction>> {
    prop::collection::vec(
        (
            prop_oneof![
                (0_u64..40 * MS).prop_map(move |d| audio_ts.wrapping_add(d)),
                (0_u64..10 * MS).prop_map(move |d| audio_ts.wrapping_sub(d)),
                any::<u64>(),
            ],
            prop_oneof![0..4, any::<c_int>()],
            any::<u32>().prop_map(f32::from_bits),
            any::<bool>(),
        )
            .prop_map(|(timestamp, kind, vol, set)| action(timestamp, kind, vol, set)),
        0..8,
    )
}

/// Whether the C can fault on `case` when `udiv128`: an action not older
/// than `audio_ts` whose frame, `util_mul_div64(timestamp - audio_ts,
/// sample_rate, 1e9)`, passes 64 bits. Whether the loop stops before
/// reaching it does not matter; such a case is not run as drawn.
fn c_faults(case: &Case, udiv128: bool) -> bool {
    let audio_ts = case.fields.audio_ts;
    let rate = u128::try_from(case.sample_rate).unwrap();
    udiv128
        && case.actions.iter().any(|a| {
            a.timestamp >= audio_ts
                && u128::from(a.timestamp - audio_ts) * rate / u128::from(SEC)
                    > u128::from(u64::MAX)
        })
}

/// The random cases; with `udiv128`, one the C would fault on runs at 1e9 Hz.
fn random_cases(udiv128: bool) -> impl Strategy<Value = Case> {
    any_fields().prop_flat_map(move |fields| {
        (
            Just(fields),
            any_actions(fields.audio_ts),
            any::<u32>(),
            0_usize..=8,
            prop_oneof![
                prop::sample::select(vec![48_000_usize, 44_100, 0, 1]),
                any::<usize>()
            ],
            any::<u32>(),
        )
            .prop_map(
                move |(fields, actions, mixers, channels, sample_rate, seed)| {
                    let mut case = Case {
                        fields,
                        actions,
                        mixers,
                        channels,
                        sample_rate,
                        seed,
                    };
                    if c_faults(&case, udiv128) {
                        // 1e9 Hz: every frame is at most its offset, so fits.
                        case.sample_rate = usize::try_from(SEC).unwrap();
                    }
                    case
                },
            )
    })
}

/// No random case reaches a fault on MSVC x64, checked on every host: PR CI
/// does not run the MSVC lane, so a fault would show first on master (where
/// `obs-tests-core` died with `STATUS_INTEGER_OVERFLOW`).
#[test]
fn random_cases_never_fault_the_c_on_udiv128() {
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        cases: 4096,
        failure_persistence: None,
        ..ProptestConfig::default()
    });
    runner
        .run(&random_cases(true), |case| {
            prop_assert!(!c_faults(&case, true), "{case:?}");
            Ok(())
        })
        .unwrap();
}

#[test]
fn matches_c_on_random_cases() {
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        cases: obs_c_oracle::parity::cases(512),
        failure_persistence: None,
        ..ProptestConfig::default()
    });
    runner
        .run(&random_cases(UDIV128), |case| {
            let (c, c_source) = run(&case, Side::C);
            let (r, r_source) = run(&case, Side::Rust);
            // SAFETY: both live, then freed once each.
            let bytes = unsafe { oracle_avap_same(c_source, r_source) };
            unsafe {
                oracle_avap_source_free(c_source);
                oracle_avap_source_free(r_source);
            }
            prop_assert!(c == r, "{}\n{case:?}", summary(&c, &r));
            prop_assert!(bytes);
            Ok(())
        })
        .unwrap();
}
