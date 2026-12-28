//! Tier 3: the original C `obs_source_audio_render()`
//! (`source_audio_render_steps.c`, the extracted file compiled renamed, with
//! `custom_audio_render()`, `audio_submix()`, `process_audio_source_tick()`
//! and the oracle's original plan decisions) against the Rust export, each
//! call on its own real-layout source set to the same fields, buffers and
//! input. Both sides go through the oracle's recorders: `audio_buf_mutex`'s
//! lock and unlock, every memset and memcpy, `deque_peek_front()`,
//! `obs_source_apply_audio_volume()`, `obs_source_output_audio()` (every
//! field of the block and its planes) and the plugin's `audio_render` and
//! `audio_mix` (their arguments, the buffers they get, and a pattern they
//! write). With the clobber bits set, the callbacks rewrite `audio_mixers`
//! and `audio_ts`, every memset and memcpy rotates `audio_mixers`, every
//! lock flips `audio_ts`, and `audio_mix` moves a plane, so a field read in
//! another place than the C's changes the outcome. The fields after the
//! call, every sample of the output and mix buffers by its bits, the event
//! log, the deques and every other byte of the source must match, over a
//! grid of routes, masks and clobbers, a grid of the pending checks with
//! sizes and channel counts, and a proptest. Six mutants, built on the same
//! adapters and the same safe core, must not.
//! No intentional differences or exclusions.

use core::ffi::c_void;
use core::mem::ManuallyDrop;
use core::ptr::NonNull;

use obs_core::ffi::source_audio_buffers::AudioBuffers;
use obs_source::audio_render_steps::{self, Host, MAX_AUDIO_MIXES};
use obs_source::ffi::source_audio_render_steps::{self as rust, AudioMix, AudioOutputData};
use obs_util::ffi::deque::deque;
use proptest::prelude::*;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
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

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct Script {
    render_ok: bool,
    render_ts: u64,
    mix_ok: bool,
    mix_ts: u64,
    clobber: u32,
    clob_mixers: u32,
    clob_ts: u64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Event {
    kind: u32,
    x: [u64; 4],
}

const EVENTS: usize = 128;

#[repr(C)]
struct Log {
    events: u32,
    event: [Event; EVENTS],
}

unsafe extern "C" {
    fn oracle_rs_source_new(fields: *const Fields, seed: u32) -> *mut c_void;
    fn oracle_rs_source_free(source: *mut c_void);
    fn oracle_rs_out_samples() -> usize;
    fn oracle_rs_mix_samples() -> usize;
    fn oracle_rs_get(source: *const c_void, fields: *mut Fields, out: *mut f32, mix: *mut f32);
    fn oracle_rs_same(a: *const c_void, b: *const c_void) -> bool;
    fn oracle_rs_watch(source: *mut c_void, script: *const Script);
    fn oracle_rs_log(out: *mut Log);
    fn oracle_rs_render(
        source: *mut c_void,
        mixers: u32,
        channels: usize,
        sample_rate: usize,
        size: usize,
    );

    // The production adapters, for the mutants.
    fn obs_source_audio_render_steps_has_output_buffer(source: *const c_void) -> bool;
    fn obs_source_audio_render_steps_has_audio_render(source: *const c_void) -> bool;
    fn obs_source_audio_render_steps_has_context_data(source: *const c_void) -> bool;
    fn obs_source_audio_render_steps_has_audio_mix(source: *const c_void) -> bool;
    fn obs_source_audio_render_steps_is_submix(source: *const c_void) -> bool;
    fn obs_source_audio_render_steps_set_audio_pending(source: *mut c_void, pending: bool);
    fn obs_source_audio_render_steps_audio_mixers(source: *const c_void) -> u32;
    fn obs_source_audio_render_steps_snapshot(
        source: *const c_void,
        mix: usize,
        row: *mut *mut f32,
        channels: usize,
    ) -> u32;
    fn obs_source_audio_render_steps_mix_buf(source: *mut c_void, channel: usize) -> *mut f32;
    fn obs_source_audio_render_steps_clear_output(source: *mut c_void, mix: usize, bytes: usize);
    fn obs_source_audio_render_steps_clear_mix_buf(source: *mut c_void, bytes: usize);
    fn obs_source_audio_render_steps_peek_input(
        source: *mut c_void,
        input: *mut deque,
        channel: usize,
        size: usize,
    );
    fn obs_source_audio_render_steps_copy_output(
        source: *mut c_void,
        mix: usize,
        channel: usize,
        size: usize,
    );
    fn obs_source_audio_render_steps_audio_render(
        source: *mut c_void,
        ts: *mut u64,
        audio_data: *mut AudioMix,
        mixers: u32,
        channels: usize,
        sample_rate: usize,
    ) -> bool;
    fn obs_source_audio_render_steps_audio_mix(
        source: *mut c_void,
        ts: *mut u64,
        audio_data: *mut AudioOutputData,
        channels: usize,
        sample_rate: usize,
    ) -> bool;
    fn obs_source_audio_render_steps_apply_volume(
        source: *mut c_void,
        mixers: u32,
        channels: usize,
        sample_rate: usize,
    );
    fn obs_source_audio_render_steps_output_audio(
        source: *mut c_void,
        audio_data: *const AudioOutputData,
        channels: usize,
        sample_rate: usize,
        ts: u64,
    );
}

const OBS_SOURCE_SUBMIX: u32 = 1 << 12;
const T: u64 = 10_000_000_000_000;
const T2: u64 = 1_234_567_890_123;
const TICK: usize = 4096;
const RATE: usize = 48_000;
const NONE: AudioOutputData = AudioOutputData {
    data: [core::ptr::null_mut(); 8],
};

/// The exports' core on the adapters, with one change each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mutant {
    /// `audio_mixers` is read once, at the first read.
    MixersOnce,
    /// `audio_buf_mutex` is never taken.
    NoLock,
    /// Every clear covers one channel.
    ClearOneChannel,
    /// `audio_ts` reads the value from before the lock.
    TsBeforeLock,
    /// The submix flag reads as clear.
    NoSubmix,
    /// The output gets the mix buffer's planes, not the callback's.
    OutputOwnPlanes,
}

const MUTANTS: [Mutant; 6] = [
    Mutant::MixersOnce,
    Mutant::NoLock,
    Mutant::ClearOneChannel,
    Mutant::TsBeforeLock,
    Mutant::NoSubmix,
    Mutant::OutputOwnPlanes,
];

#[derive(Debug, Clone, Copy)]
enum Side {
    C,
    Rust,
    Mutant(Mutant),
}

#[derive(Clone, Copy)]
struct Src(*mut c_void);

struct MutantHost {
    mutant: Mutant,
    mixers: core::cell::Cell<Option<u32>>,
    ts: core::cell::Cell<Option<u64>>,
}

/// `audio_buf_mutex`, taken unless the mutant leaves it out.
struct MaybeLocked {
    buffers: ManuallyDrop<AudioBuffers>,
    locked: bool,
}

impl MaybeLocked {
    /// # Safety
    /// A live, non-null source whose mutex this thread does not hold.
    unsafe fn new(source: *mut c_void, locked: bool) -> Self {
        let source = NonNull::new(source).unwrap();
        // SAFETY: the caller's; without the lock, only this thread uses the
        // oracle's source.
        let buffers = unsafe {
            if locked {
                ManuallyDrop::new(AudioBuffers::lock(source))
            } else {
                AudioBuffers::held(source)
            }
        };
        Self { buffers, locked }
    }
}

impl Drop for MaybeLocked {
    fn drop(&mut self) {
        if self.locked {
            // SAFETY: locked in `new`, and dropped only here.
            unsafe { ManuallyDrop::drop(&mut self.buffers) }
        }
    }
}

// SAFETY (every call): the oracle's live source with the buffers its route
// needs, called as the core calls the production host.
impl Host for MutantHost {
    type Source = Src;
    type Mix = AudioMix;
    type Planes = AudioOutputData;
    type Buffers<'a> = MaybeLocked;

    fn has_output_buffer(&self, s: Src) -> bool {
        unsafe { obs_source_audio_render_steps_has_output_buffer(s.0) }
    }
    fn has_audio_render(&self, s: Src) -> bool {
        unsafe { obs_source_audio_render_steps_has_audio_render(s.0) }
    }
    fn has_context_data(&self, s: Src) -> bool {
        unsafe { obs_source_audio_render_steps_has_context_data(s.0) }
    }
    fn has_audio_mix(&self, s: Src) -> bool {
        unsafe { obs_source_audio_render_steps_has_audio_mix(s.0) }
    }
    fn is_submix(&self, s: Src) -> bool {
        if self.mutant == Mutant::TsBeforeLock {
            self.ts.set(Some(
                unsafe { MaybeLocked::new(s.0, false) }.buffers.audio_ts(),
            ));
        }
        self.mutant != Mutant::NoSubmix && unsafe { obs_source_audio_render_steps_is_submix(s.0) }
    }
    fn lock(&self, s: Src) -> MaybeLocked {
        unsafe { MaybeLocked::new(s.0, self.mutant != Mutant::NoLock) }
    }
    fn set_audio_pending(&self, s: Src, pending: bool) {
        unsafe { obs_source_audio_render_steps_set_audio_pending(s.0, pending) }
    }
    fn audio_ts(&self, held: &MaybeLocked) -> u64 {
        if let (Mutant::TsBeforeLock, Some(ts)) = (self.mutant, self.ts.get()) {
            return ts;
        }
        held.buffers.audio_ts()
    }
    fn set_audio_ts(&self, held: &MaybeLocked, ts: u64) {
        held.buffers.set_audio_ts(ts);
    }
    fn audio_mixers(&self, s: Src) -> u32 {
        if self.mutant == Mutant::MixersOnce
            && let Some(m) = self.mixers.get()
        {
            return m;
        }
        let m = unsafe { obs_source_audio_render_steps_audio_mixers(s.0) };
        self.mixers.set(Some(m));
        m
    }
    fn input_size(&self, held: &MaybeLocked) -> usize {
        held.buffers.input_size(0)
    }
    fn new_mix(&self) -> AudioMix {
        AudioMix {
            output: [NONE; MAX_AUDIO_MIXES],
        }
    }
    fn snapshot_output(
        &self,
        source: Self::Source,
        data: &mut AudioMix,
        mix: usize,
        channels: usize,
    ) -> u32 {
        let row = data.output[mix].data.as_mut_ptr();
        // SAFETY: the source is live and the adapter bounds the write to one row.
        let mask = unsafe { obs_source_audio_render_steps_snapshot(source.0, mix, row, channels) };
        if self.mutant == Mutant::MixersOnce {
            return self.audio_mixers(source);
        }
        mask
    }
    fn clear_output(&self, s: Src, mix: usize, bytes: usize) {
        let bytes = if self.mutant == Mutant::ClearOneChannel {
            bytes.min(TICK)
        } else {
            bytes
        };
        unsafe { obs_source_audio_render_steps_clear_output(s.0, mix, bytes) }
    }
    fn audio_render(
        &self,
        s: Src,
        data: &mut AudioMix,
        mixers: u32,
        channels: usize,
        sample_rate: usize,
    ) -> (bool, u64) {
        let mut ts = 0;
        let ok = unsafe {
            obs_source_audio_render_steps_audio_render(
                s.0,
                &mut ts,
                data,
                mixers,
                channels,
                sample_rate,
            )
        };
        (ok, ts)
    }
    fn apply_volume(&self, s: Src, mixers: u32, channels: usize, sample_rate: usize) {
        unsafe { obs_source_audio_render_steps_apply_volume(s.0, mixers, channels, sample_rate) }
    }
    fn new_planes(&self) -> AudioOutputData {
        NONE
    }
    fn point_plane(&self, s: Src, data: &mut AudioOutputData, channel: usize) {
        data.data[channel] = unsafe { obs_source_audio_render_steps_mix_buf(s.0, channel) };
    }
    fn clear_mix_buffer(&self, s: Src, bytes: usize) {
        let bytes = if self.mutant == Mutant::ClearOneChannel {
            bytes.min(TICK)
        } else {
            bytes
        };
        unsafe { obs_source_audio_render_steps_clear_mix_buf(s.0, bytes) }
    }
    fn audio_mix(
        &self,
        s: Src,
        data: &mut AudioOutputData,
        channels: usize,
        sample_rate: usize,
    ) -> (bool, u64) {
        let mut ts = 0;
        let ok = unsafe {
            obs_source_audio_render_steps_audio_mix(s.0, &mut ts, data, channels, sample_rate)
        };
        (ok, ts)
    }
    fn output_audio(
        &self,
        s: Src,
        data: &AudioOutputData,
        channels: usize,
        sample_rate: usize,
        ts: u64,
    ) {
        let mut own = NONE;
        if self.mutant == Mutant::OutputOwnPlanes {
            for (ch, slot) in own.data.iter_mut().enumerate().take(channels) {
                *slot = unsafe { obs_source_audio_render_steps_mix_buf(s.0, ch) };
            }
        }
        let data = if self.mutant == Mutant::OutputOwnPlanes {
            &own
        } else {
            data
        };
        unsafe { obs_source_audio_render_steps_output_audio(s.0, data, channels, sample_rate, ts) }
    }
    fn peek_input(&self, s: Src, held: &MaybeLocked, channel: usize, size: usize) {
        unsafe {
            obs_source_audio_render_steps_peek_input(
                s.0,
                held.buffers.input(channel),
                channel,
                size,
            );
        }
    }
    fn copy_output(&self, s: Src, mix: usize, channel: usize, size: usize) {
        unsafe { obs_source_audio_render_steps_copy_output(s.0, mix, channel, size) }
    }
}

#[derive(Debug, Clone, Copy)]
struct Case {
    fields: Fields,
    script: Script,
    mixers: u32,
    channels: usize,
    sample_rate: usize,
    size: usize,
    seed: u32,
}

#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    fields: Fields,
    out: Vec<u32>,
    mix: Vec<u32>,
    log: Vec<Event>,
}

/// Runs one side on a fresh source; returns what it left and the source.
fn run(case: &Case, side: Side) -> (Outcome, *mut c_void) {
    // SAFETY: the oracle's fixtures, freed by the caller.
    unsafe {
        let source = oracle_rs_source_new(&case.fields, case.seed);
        oracle_rs_watch(source, &case.script);
        match side {
            Side::C => oracle_rs_render(
                source,
                case.mixers,
                case.channels,
                case.sample_rate,
                case.size,
            ),
            Side::Rust => rust::obs_source_audio_render(
                source,
                case.mixers,
                case.channels,
                case.sample_rate,
                case.size,
            ),
            Side::Mutant(mutant) => audio_render_steps::audio_render(
                &MutantHost {
                    mutant,
                    mixers: core::cell::Cell::new(None),
                    ts: core::cell::Cell::new(None),
                },
                Src(source),
                case.mixers,
                case.channels,
                case.sample_rate,
                case.size,
            ),
        }
        let mut log = Log {
            events: 0,
            event: [Event::default(); EVENTS],
        };
        oracle_rs_log(&mut log);
        oracle_rs_watch(core::ptr::null_mut(), core::ptr::null());

        let mut fields = Fields::default();
        let mut out = vec![0.0_f32; oracle_rs_out_samples()];
        let mut mix = vec![0.0_f32; oracle_rs_mix_samples()];
        oracle_rs_get(source, &mut fields, out.as_mut_ptr(), mix.as_mut_ptr());
        let events = usize::try_from(log.events).unwrap();
        (
            Outcome {
                fields,
                out: out.iter().map(|s| s.to_bits()).collect(),
                mix: mix.iter().map(|s| s.to_bits()).collect(),
                log: log.event[..events].to_vec(),
            },
            source,
        )
    }
}

/// The C and `side` on the case: their outcomes and whether the sources'
/// other bytes match.
fn compare(case: &Case, side: Side) -> (Outcome, Outcome, bool) {
    let (c, c_source) = run(case, Side::C);
    let (other, other_source) = run(case, side);
    // SAFETY: both sources are live, then freed once each.
    let bytes = unsafe { oracle_rs_same(c_source, other_source) };
    unsafe {
        oracle_rs_source_free(c_source);
        oracle_rs_source_free(other_source);
    }
    (c, other, bytes)
}

fn summary(c: &Outcome, r: &Outcome) -> String {
    let first = |a: &[u32], b: &[u32]| a.iter().zip(b).position(|(x, y)| x != y);
    format!(
        "fields {:?} / {:?}\nlog {:?}\n / {:?}\nfirst output diff {:?}, first mix diff {:?}",
        c.fields,
        r.fields,
        c.log,
        r.log,
        first(&c.out, &r.out),
        first(&c.mix, &r.mix)
    )
}

fn check(case: &Case) {
    let (c, r, bytes) = compare(case, Side::Rust);
    assert!(c == r, "{case:?}\n{}", summary(&c, &r));
    assert!(bytes, "{case:?}: the sources' other bytes differ");
}

/// A case that keeps every buffer access in range: the mix buffer with
/// `audio_mix`, and every channel holding the same input.
fn case(
    route: u32,
    audio_mixers: u32,
    mixers: u32,
    clobber: u32,
    channels: usize,
    size: usize,
    seed: u32,
) -> Case {
    let bit = |i: u32| route & (1 << i) != 0;
    Case {
        fields: Fields {
            audio_ts: if bit(5) { 0 } else { T },
            audio_mixers,
            output_flags: if bit(4) { OBS_SOURCE_SUBMIX } else { 0 } | 0x2,
            input_bytes: match route >> 6 & 3 {
                0 => size,
                1 => size.saturating_sub(4),
                2 => 2 * TICK,
                _ => 0,
            },
            input_skip: (seed as usize % 3) * 1000,
            has_output: !bit(0),
            has_mix_buf: bit(3),
            audio_render: bit(1),
            audio_mix: bit(3),
            has_data: !bit(2),
            audio_pending: seed.is_multiple_of(2),
        },
        script: Script {
            render_ok: route >> 8 & 3 != 0,
            render_ts: match route >> 8 & 3 {
                0 => 7,
                1 => 0,
                _ => T2,
            },
            mix_ok: bit(10),
            mix_ts: T2.wrapping_add(u64::from(seed)),
            clobber,
            clob_mixers: audio_mixers.rotate_left(3) ^ 0x2a,
            clob_ts: T,
        },
        mixers,
        channels,
        sample_rate: RATE,
        size,
        seed,
    }
}

const MASKS: [u32; 5] = [0, 0x01, 0x02, 0x14, 0x3f];
/// None; the callbacks, the rotation and the moved plane; and the flip of
/// `audio_ts` at the lock too (which leaves it 0, so the tick is pending).
const CLOBBERS: [u32; 3] = [0, 0xb, 0xf];
const TICK_MASKS: [u32; 5] = [0, 0x01, 0x15, 0x3f, 0x40];

/// Every route (output buffer, audio_render, data, audio_mix, submix flag,
/// callbacks' results) against the masks, with and without clobbers.
fn route_grid() -> Vec<Case> {
    let mut cases = Vec::new();
    let mut i = 0_u64;
    // Without an output buffer nothing else is read: one such route.
    for route in (0..32_u32).filter(|r| r & 1 == 0 || *r == 1) {
        for result in [0_u32, 1 << 8, 2 << 8 | 1 << 10] {
            for &audio_mixers in &MASKS {
                for &mixers in &TICK_MASKS {
                    for clobber in CLOBBERS {
                        i += 1;
                        if !obs_c_oracle::parity::keep(i) {
                            continue;
                        }
                        let seed = u32::try_from(i).unwrap();
                        cases.push(case(
                            route | result,
                            audio_mixers,
                            mixers,
                            clobber,
                            2,
                            TICK,
                            seed,
                        ));
                    }
                }
            }
        }
    }
    cases
}

/// The pending checks (timestamp, input), tick sizes and channel counts on
/// the three routes that reach them.
fn tick_grid() -> Vec<Case> {
    let mut cases = Vec::new();
    let mut i = 0_u64;
    for route in [0_u32, 1 << 3, 1 << 3 | 1 << 4, 1 << 4, 1 << 1 | 2 << 8] {
        for unset in [0, 1 << 5] {
            for input in 0..4_u32 {
                for size in [TICK, 0, 8] {
                    for channels in [0, 1, 2, 8] {
                        for clobber in CLOBBERS {
                            i += 1;
                            if !obs_c_oracle::parity::keep(i) {
                                continue;
                            }
                            let seed = u32::try_from(i).unwrap();
                            cases.push(case(
                                route | unset | input << 6 | 1 << 10,
                                0x3f,
                                0x15,
                                clobber,
                                channels,
                                size,
                                seed,
                            ));
                        }
                    }
                }
            }
        }
    }
    cases
}

#[test]
fn matches_c_over_routes_masks_and_clobbers() {
    for case in route_grid() {
        check(&case);
    }
}

#[test]
fn matches_c_over_pending_checks_sizes_and_channels() {
    for case in tick_grid() {
        check(&case);
    }
}

#[test]
fn matches_c_with_odd_sample_rates_and_timestamps() {
    for sample_rate in [0, 1, 44_100, usize::MAX] {
        for audio_ts in [1, u64::MAX] {
            for route in [1 << 1 | 2 << 8, 1 << 3 | 1 << 10, 1 << 3 | 1 << 4 | 1 << 10] {
                let mut c = case(route, 0x3f, 0x3f, 0, 2, TICK, 3);
                c.sample_rate = sample_rate;
                c.fields.audio_ts = audio_ts;
                c.script.render_ts = audio_ts;
                c.script.mix_ts = audio_ts;
                check(&c);
            }
        }
    }
}

#[test]
fn mutants_differ_from_c() {
    let cases: Vec<Case> = route_grid().into_iter().chain(tick_grid()).collect();
    let mut surviving: Vec<Mutant> = MUTANTS.to_vec();
    for case in &cases {
        if surviving.is_empty() {
            break;
        }
        let (c, c_source) = run(case, Side::C);
        surviving.retain(|&mutant| {
            let (m, m_source) = run(case, Side::Mutant(mutant));
            // SAFETY: both sources are live; `m_source` is freed right below.
            let bytes = unsafe { oracle_rs_same(c_source, m_source) };
            // SAFETY: `m_source` was allocated by `run` above and is freed once.
            unsafe { oracle_rs_source_free(m_source) };
            c == m && bytes
        });
        // SAFETY: `c_source` was allocated by `run` above and is freed once.
        unsafe { oracle_rs_source_free(c_source) };
    }
    assert!(
        surviving.is_empty(),
        "{surviving:?} matched the C on every case"
    );
}

#[test]
fn matches_c_on_random_cases() {
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256),
        failure_persistence: None,
        ..ProptestConfig::default()
    });
    let strategy = (
        0_u32..2048,
        any::<u32>(),
        any::<u32>(),
        0_u32..16,
        0_usize..=8,
        prop_oneof![Just(TICK), 0_usize..=TICK],
        any::<u32>(),
        any::<u64>(),
    );
    runner
        .run(
            &strategy,
            |(route, audio_mixers, mixers, clobber, channels, size, seed, ts)| {
                let mut case = case(route, audio_mixers, mixers, clobber, channels, size, seed);
                if ts.is_multiple_of(3) {
                    case.fields.audio_ts = ts;
                    case.script.render_ts = ts.rotate_left(7);
                }
                let (c, r, bytes) = compare(&case, Side::Rust);
                prop_assert!(c == r, "{}\n{case:?}", summary(&c, &r));
                prop_assert!(bytes);
                Ok(())
            },
        )
        .unwrap();
}

#[test]
fn custom_render_preserves_sparse_masks_across_full_width_rows() {
    for channels in [0, 1, 2, 7, 8] {
        check(&case(0x202, 0x15, 0x2b, 0xff, channels, TICK, 91));
    }
}
