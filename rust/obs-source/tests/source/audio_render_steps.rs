//! Tier 1: `obs_source_audio_render()` and its custom, submix and tick
//! steps (`obs_source::audio_render_steps`) on a recording model of the
//! source. Every access the core makes is recorded in order, so each test
//! pins the C's sequence: which fields are read where (the output buffer,
//! `audio_render` and `context.data` only behind the checks before them,
//! `audio_mixers` once per mix, `audio_ts` after a successful callback, the
//! input size only with a timestamp), the lock around what the C locks, the
//! callbacks outside it, and the byte counts of every clear, peek and copy.
//! The model fails a test when a field is written or a buffer touched under
//! the wrong lock state.

use std::cell::RefCell;

use obs_source::audio_render_steps::{
    self, CHANNEL_BYTES, Host, MAX_AUDIO_MIXES, audio_submix, custom_audio_render,
    process_audio_source_tick,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ev {
    HasBuffer,
    HasRender,
    HasData,
    HasMix,
    IsSubmix,
    Lock,
    Unlock,
    SetPending(bool),
    AudioTs,
    SetAudioTs(u64),
    AudioMixers,
    InputSize,
    PointOutput(usize, usize),
    ClearOutput(usize, usize),
    Render(u32, usize, usize),
    Volume(u32, usize, usize),
    PointPlane(usize),
    ClearMix(usize),
    Mix(usize, usize),
    /// channels, sample rate, ts, the planes handed over
    Output(usize, usize, u64, [usize; 8]),
    Peek(usize, usize),
    Copy(usize, usize, usize),
}

#[derive(Debug, Clone)]
struct Model {
    has_buffer: bool,
    has_render: bool,
    has_data: bool,
    has_mix: bool,
    submix: bool,
    audio_ts: u64,
    /// Each read of `audio_mixers` takes the next value; the last repeats.
    audio_mixers: Vec<u32>,
    input_size: usize,
    render: (bool, u64),
    mix: (bool, u64),
    /// The audio_mix callback moves plane 0 to this marker.
    redirect: Option<usize>,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            has_buffer: true,
            has_render: false,
            has_data: true,
            has_mix: false,
            submix: false,
            audio_ts: 1000,
            audio_mixers: vec![0x3f],
            input_size: CHANNEL_BYTES,
            render: (true, 1000),
            mix: (false, 0),
            redirect: None,
        }
    }
}

struct Rec {
    output_calls: core::cell::Cell<usize>,
    m: RefCell<Model>,
    reads: RefCell<usize>,
    locked: RefCell<bool>,
    log: RefCell<Vec<Ev>>,
}

impl Rec {
    fn new(m: Model) -> Self {
        Self {
            m: RefCell::new(m),
            output_calls: core::cell::Cell::new(0),
            reads: RefCell::new(0),
            locked: RefCell::new(false),
            log: RefCell::new(Vec::new()),
        }
    }
    fn push(&self, ev: Ev) {
        self.log.borrow_mut().push(ev);
    }
    fn locked(&self) -> bool {
        *self.locked.borrow()
    }
    fn log(&self) -> Vec<Ev> {
        self.log.borrow().clone()
    }
}

/// Planes as the model points them: 100 + channel, 0 unset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Planes([usize; 8]);

/// `audio_buf_mutex`, held.
struct Locked<'a>(&'a Rec);

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            assert!(self.0.locked(), "unlocked twice");
            *self.0.locked.borrow_mut() = false;
            self.0.push(Ev::Unlock);
        }
    }
}

impl Host for Rec {
    type Source = ();
    type Buffers<'a> = Locked<'a>;
    type Mix = Vec<(usize, usize)>;
    type Planes = Planes;

    fn has_output_buffer(&self, (): ()) -> bool {
        self.push(Ev::HasBuffer);
        self.m.borrow().has_buffer
    }
    fn has_audio_render(&self, (): ()) -> bool {
        self.push(Ev::HasRender);
        self.m.borrow().has_render
    }
    fn has_context_data(&self, (): ()) -> bool {
        self.push(Ev::HasData);
        self.m.borrow().has_data
    }
    fn has_audio_mix(&self, (): ()) -> bool {
        self.push(Ev::HasMix);
        self.m.borrow().has_mix
    }
    fn is_submix(&self, (): ()) -> bool {
        self.push(Ev::IsSubmix);
        self.m.borrow().submix
    }
    fn lock(&self, (): ()) -> Locked<'_> {
        assert!(!self.locked(), "locked twice");
        *self.locked.borrow_mut() = true;
        self.push(Ev::Lock);
        Locked(self)
    }
    fn set_audio_pending(&self, (): (), pending: bool) {
        self.push(Ev::SetPending(pending));
    }
    fn audio_ts(&self, _: &Locked<'_>) -> u64 {
        assert!(self.locked(), "audio_ts read without audio_buf_mutex");
        self.push(Ev::AudioTs);
        self.m.borrow().audio_ts
    }
    fn set_audio_ts(&self, _: &Locked<'_>, ts: u64) {
        assert!(self.locked(), "audio_ts written without audio_buf_mutex");
        self.push(Ev::SetAudioTs(ts));
        self.m.borrow_mut().audio_ts = ts;
    }
    fn audio_mixers(&self, (): ()) -> u32 {
        self.push(Ev::AudioMixers);
        let mut reads = self.reads.borrow_mut();
        let m = self.m.borrow();
        let value = m.audio_mixers[(*reads).min(m.audio_mixers.len() - 1)];
        *reads += 1;
        value
    }
    fn input_size(&self, _: &Locked<'_>) -> usize {
        assert!(self.locked(), "input read without audio_buf_mutex");
        self.push(Ev::InputSize);
        self.m.borrow().input_size
    }
    fn new_mix(&self) -> Vec<(usize, usize)> {
        Vec::new()
    }
    fn snapshot_output(
        &self,
        (): (),
        data: &mut Vec<(usize, usize)>,
        mix: usize,
        channels: usize,
    ) -> u32 {
        self.output_calls.set(self.output_calls.get() + 1);
        for channel in 0..channels {
            self.push(Ev::PointOutput(mix, channel));
            data.push((mix, channel));
        }
        self.audio_mixers(())
    }
    fn clear_output(&self, (): (), mix: usize, bytes: usize) {
        self.push(Ev::ClearOutput(mix, bytes));
    }
    fn audio_render(
        &self,
        (): (),
        data: &mut Vec<(usize, usize)>,
        mixers: u32,
        channels: usize,
        sample_rate: usize,
    ) -> (bool, u64) {
        assert!(!self.locked(), "audio_render called under audio_buf_mutex");
        assert_eq!(
            data.len(),
            MAX_AUDIO_MIXES * channels,
            "every buffer pointed"
        );
        self.push(Ev::Render(mixers, channels, sample_rate));
        self.m.borrow().render
    }
    fn apply_volume(&self, (): (), mixers: u32, channels: usize, sample_rate: usize) {
        assert!(self.locked(), "volume applied without audio_buf_mutex");
        self.push(Ev::Volume(mixers, channels, sample_rate));
    }
    fn new_planes(&self) -> Planes {
        Planes([0; 8])
    }
    fn point_plane(&self, (): (), data: &mut Planes, channel: usize) {
        self.push(Ev::PointPlane(channel));
        data.0[channel] = 100 + channel;
    }
    fn clear_mix_buffer(&self, (): (), bytes: usize) {
        self.push(Ev::ClearMix(bytes));
    }
    fn audio_mix(
        &self,
        (): (),
        data: &mut Planes,
        channels: usize,
        sample_rate: usize,
    ) -> (bool, u64) {
        assert!(!self.locked(), "audio_mix called under audio_buf_mutex");
        self.push(Ev::Mix(channels, sample_rate));
        if let Some(marker) = self.m.borrow().redirect {
            data.0[0] = marker;
        }
        self.m.borrow().mix
    }
    fn output_audio(&self, (): (), data: &Planes, channels: usize, sample_rate: usize, ts: u64) {
        assert!(!self.locked(), "audio output under audio_buf_mutex");
        self.push(Ev::Output(channels, sample_rate, ts, data.0));
    }
    fn peek_input(&self, (): (), _: &Locked<'_>, channel: usize, size: usize) {
        assert!(self.locked(), "input peeked without audio_buf_mutex");
        self.push(Ev::Peek(channel, size));
    }
    fn copy_output(&self, (): (), mix: usize, channel: usize, size: usize) {
        assert!(self.locked(), "mix copied without audio_buf_mutex");
        self.push(Ev::Copy(mix, channel, size));
    }
}

const RATE: usize = 48_000;
const SIZE: usize = CHANNEL_BYTES;

fn render(m: Model, mixers: u32, channels: usize) -> Vec<Ev> {
    let rec = Rec::new(m);
    audio_render_steps::audio_render(&rec, (), mixers, channels, RATE, SIZE);
    assert!(!rec.locked(), "left locked");
    rec.log()
}

fn custom(m: Model) -> Model {
    Model {
        has_render: true,
        ..m
    }
}

/// The custom render's events up to and including the callback.
fn custom_head(audio_mixers: &[u32], mixers: u32, channels: usize) -> Vec<Ev> {
    let mut want = Vec::new();
    for mix in 0..MAX_AUDIO_MIXES {
        for ch in 0..channels {
            want.push(Ev::PointOutput(mix, ch));
        }
        want.push(Ev::AudioMixers);
        let am = audio_mixers[mix.min(audio_mixers.len() - 1)];
        if am & mixers & (1 << mix) != 0 {
            want.push(Ev::ClearOutput(mix, CHANNEL_BYTES * channels));
        }
    }
    want.push(Ev::Render(mixers, channels, RATE));
    want
}

#[test]
fn no_output_buffer_is_pending_and_reads_nothing_else() {
    let log = render(
        Model {
            has_buffer: false,
            has_render: true,
            ..Model::default()
        },
        0x3f,
        2,
    );
    assert_eq!(log, [Ev::HasBuffer, Ev::SetPending(true)]);
}

#[test]
fn custom_render_without_data_is_pending() {
    let log = render(
        custom(Model {
            has_data: false,
            ..Model::default()
        }),
        0x3f,
        2,
    );
    assert_eq!(
        log,
        [
            Ev::HasBuffer,
            Ev::HasRender,
            Ev::HasData,
            Ev::SetPending(true)
        ]
    );
}

#[test]
fn custom_render_clears_before_and_after_and_applies_the_volume() {
    // On mixes 0 and 2; the tick has 0, 1 and 2.
    let log = render(
        custom(Model {
            audio_mixers: vec![0x05],
            render: (true, 77),
            ..Model::default()
        }),
        0x07,
        2,
    );
    let mut want = vec![Ev::HasBuffer, Ev::HasRender, Ev::HasData];
    want.extend(custom_head(&[0x05], 0x07, 2));
    want.extend([
        Ev::Lock,
        Ev::SetAudioTs(77),
        Ev::SetPending(false),
        Ev::AudioTs,
        // mixes 0, 1 and 2 of the tick, each its own read
        Ev::AudioMixers,
        Ev::AudioMixers,
        Ev::ClearOutput(1, 2 * CHANNEL_BYTES),
        Ev::AudioMixers,
        Ev::Volume(0x07, 2, RATE),
        Ev::Unlock,
    ]);
    assert_eq!(log, want);
}

#[test]
fn custom_render_failure_is_pending_with_no_timestamp() {
    let rec = Rec::new(custom(Model {
        render: (false, 99),
        ..Model::default()
    }));
    custom_audio_render(&rec, (), 0x3f, 2, RATE);
    let mut want = custom_head(&[0x3f], 0x3f, 2);
    // ts is not used when the callback failed; audio_ts is not read.
    want.extend([
        Ev::Lock,
        Ev::SetAudioTs(0),
        Ev::SetPending(true),
        Ev::Unlock,
    ]);
    assert_eq!(rec.log(), want);
}

#[test]
fn custom_render_with_no_timestamp_stops_after_the_callback() {
    let rec = Rec::new(custom(Model {
        render: (true, 0),
        ..Model::default()
    }));
    custom_audio_render(&rec, (), 0x3f, 2, RATE);
    let mut want = custom_head(&[0x3f], 0x3f, 2);
    want.extend([
        Ev::Lock,
        Ev::SetAudioTs(0),
        Ev::SetPending(false),
        Ev::AudioTs,
        Ev::Unlock,
    ]);
    assert_eq!(rec.log(), want);
}

#[test]
fn custom_render_with_no_tick_mixers_stops_after_the_callback() {
    let rec = Rec::new(custom(Model::default()));
    custom_audio_render(&rec, (), 0, 2, RATE);
    let mut want = custom_head(&[0x3f], 0, 2);
    want.extend([
        Ev::Lock,
        Ev::SetAudioTs(1000),
        Ev::SetPending(false),
        Ev::AudioTs,
        Ev::Unlock,
    ]);
    assert_eq!(rec.log(), want);
}

#[test]
fn custom_render_reads_audio_mixers_once_per_mix() {
    // Each read sees a new value: before the callback mix m reads value m,
    // after it the tick's mixes read values 6, 7 and 8.
    let seq = vec![0x01, 0x00, 0x04, 0x08, 0x10, 0x20, 0x00, 0x3f, 0x00];
    let rec = Rec::new(custom(Model {
        audio_mixers: seq.clone(),
        ..Model::default()
    }));
    custom_audio_render(&rec, (), 0x15, 1, RATE);
    let mut want = custom_head(&seq, 0x15, 1);
    want.extend([
        Ev::Lock,
        Ev::SetAudioTs(1000),
        Ev::SetPending(false),
        Ev::AudioTs,
        // mix 0 reads 0x00: cleared
        Ev::AudioMixers,
        Ev::ClearOutput(0, CHANNEL_BYTES),
        // mix 2 reads 0x3f: kept
        Ev::AudioMixers,
        // mix 4 reads 0x00 again: cleared
        Ev::AudioMixers,
        Ev::ClearOutput(4, CHANNEL_BYTES),
        Ev::Volume(0x15, 1, RATE),
        Ev::Unlock,
    ]);
    assert_eq!(rec.log(), want);
}

#[test]
fn custom_render_with_mixers_past_six_still_applies_the_volume() {
    let rec = Rec::new(custom(Model::default()));
    custom_audio_render(&rec, (), 0x40, 8, RATE);
    let mut want = custom_head(&[0x3f], 0x40, 8);
    want.extend([
        Ev::Lock,
        Ev::SetAudioTs(1000),
        Ev::SetPending(false),
        Ev::AudioTs,
        Ev::Volume(0x40, 8, RATE),
        Ev::Unlock,
    ]);
    assert_eq!(rec.log(), want);
}

#[test]
fn custom_render_with_no_channels_points_nothing() {
    let rec = Rec::new(custom(Model::default()));
    custom_audio_render(&rec, (), 0x01, 0, 1);
    let log = rec.log();
    assert!(!log.iter().any(|e| matches!(e, Ev::PointOutput(..))));
    assert_eq!(log[1], Ev::ClearOutput(0, 0));
    assert!(log.contains(&Ev::Volume(0x01, 0, 1)));
}

#[test]
fn submix_clears_the_mix_buffer_and_outputs_what_the_callback_left() {
    let rec = Rec::new(Model {
        mix: (true, 4242),
        redirect: Some(7),
        ..Model::default()
    });
    audio_submix(&rec, (), 3, 44_100);
    assert_eq!(
        rec.log(),
        [
            Ev::PointPlane(0),
            Ev::PointPlane(1),
            Ev::PointPlane(2),
            Ev::ClearMix(3 * CHANNEL_BYTES),
            Ev::Mix(3, 44_100),
            Ev::Output(3, 44_100, 4242, [7, 101, 102, 0, 0, 0, 0, 0]),
        ]
    );
}

#[test]
fn failed_submix_outputs_nothing() {
    let rec = Rec::new(Model {
        mix: (false, 4242),
        ..Model::default()
    });
    audio_submix(&rec, (), 2, RATE);
    assert_eq!(
        rec.log(),
        [
            Ev::PointPlane(0),
            Ev::PointPlane(1),
            Ev::ClearMix(2 * CHANNEL_BYTES),
            Ev::Mix(2, RATE),
        ]
    );
}

#[test]
fn tick_without_a_timestamp_is_pending_and_skips_the_input() {
    let rec = Rec::new(Model {
        audio_ts: 0,
        input_size: 0,
        ..Model::default()
    });
    process_audio_source_tick(&rec, (), 0x3f, 2, RATE, SIZE);
    assert_eq!(
        rec.log(),
        [
            Ev::IsSubmix,
            Ev::Lock,
            Ev::AudioTs,
            Ev::SetPending(true),
            Ev::Unlock
        ]
    );
}

#[test]
fn tick_with_short_input_is_pending() {
    let rec = Rec::new(Model {
        input_size: SIZE - 1,
        ..Model::default()
    });
    process_audio_source_tick(&rec, (), 0x3f, 2, RATE, SIZE);
    assert_eq!(
        rec.log(),
        [
            Ev::IsSubmix,
            Ev::Lock,
            Ev::AudioTs,
            Ev::InputSize,
            Ev::SetPending(true),
            Ev::Unlock
        ]
    );
}

/// The tick's events after the pending check for a source that is not a
/// submix, with `audio_mixers` read as `seq`.
fn tick_body(seq: &[u32], mixers: u32, channels: usize, size: usize) -> Vec<Ev> {
    let at = |i: usize| seq[i.min(seq.len() - 1)];
    let mut want = Vec::new();
    for ch in 0..channels {
        want.push(Ev::Peek(ch, size));
    }
    for mix in 1..MAX_AUDIO_MIXES {
        want.push(Ev::AudioMixers);
        let bit = 1 << mix;
        if at(mix - 1) & bit != 0 && mixers & bit != 0 {
            for ch in 0..channels {
                want.push(Ev::Copy(mix, ch, size));
            }
        } else {
            want.push(Ev::ClearOutput(mix, size.wrapping_mul(channels)));
        }
    }
    want.push(Ev::AudioMixers);
    if at(5) & 1 == 0 || mixers & 1 == 0 {
        want.push(Ev::ClearOutput(0, size.wrapping_mul(channels)));
    }
    want.extend([
        Ev::Volume(mixers, channels, RATE),
        Ev::SetPending(false),
        Ev::Unlock,
    ]);
    want
}

#[test]
fn tick_peeks_copies_or_clears_each_mix_and_applies_the_volume() {
    for (audio_mixers, mixers) in [
        (0x3f, 0x3f),
        (0x3f, 0x15),
        (0x14, 0x3f),
        (0x00, 0x3f),
        (0x3f, 0x00),
        (0x02, 0x03),
    ] {
        let rec = Rec::new(Model {
            audio_mixers: vec![audio_mixers],
            input_size: 2 * SIZE,
            ..Model::default()
        });
        process_audio_source_tick(&rec, (), mixers, 2, RATE, SIZE);
        let mut want = vec![Ev::IsSubmix, Ev::Lock, Ev::AudioTs, Ev::InputSize];
        want.extend(tick_body(&[audio_mixers], mixers, 2, SIZE));
        assert_eq!(rec.log(), want, "{audio_mixers:#x} {mixers:#x}");
    }
}

#[test]
fn tick_reads_audio_mixers_once_per_mix() {
    let seq = vec![0x02, 0x00, 0x08, 0x10, 0x00, 0x00];
    let rec = Rec::new(Model {
        audio_mixers: seq.clone(),
        ..Model::default()
    });
    process_audio_source_tick(&rec, (), 0x3f, 1, RATE, SIZE);
    let mut want = vec![Ev::IsSubmix, Ev::Lock, Ev::AudioTs, Ev::InputSize];
    want.extend(tick_body(&seq, 0x3f, 1, SIZE));
    assert_eq!(rec.log(), want);
    // mixes 1, 3 and 4 copied, 2 and 5 cleared, mix 0 cleared
    assert!(want.contains(&Ev::Copy(1, 0, SIZE)) && want.contains(&Ev::ClearOutput(0, SIZE)));
}

#[test]
fn tick_byte_counts_wrap_as_size_t() {
    let size = usize::MAX / 2 + 1;
    let rec = Rec::new(Model {
        audio_mixers: vec![0x00],
        input_size: usize::MAX,
        ..Model::default()
    });
    process_audio_source_tick(&rec, (), 0x3f, 2, RATE, size);
    let log = rec.log();
    assert!(log.contains(&Ev::Peek(1, size)));
    assert!(log.contains(&Ev::ClearOutput(5, 0)));
    assert!(log.contains(&Ev::ClearOutput(0, 0)));
}

#[test]
fn submix_tick_fills_mix_one_from_bit_zero_and_stops() {
    for (audio_mixers, copy) in [(0x01, true), (0x3e, false), (0x00, false), (0x3f, true)] {
        let rec = Rec::new(Model {
            submix: true,
            audio_mixers: vec![audio_mixers],
            ..Model::default()
        });
        // The tick's mixers do not matter to a submix source.
        process_audio_source_tick(&rec, (), 0x00, 2, RATE, SIZE);
        let mut want = vec![
            Ev::IsSubmix,
            Ev::Lock,
            Ev::AudioTs,
            Ev::InputSize,
            Ev::Peek(0, SIZE),
            Ev::Peek(1, SIZE),
            Ev::AudioMixers,
        ];
        if copy {
            want.extend([Ev::Copy(1, 0, SIZE), Ev::Copy(1, 1, SIZE)]);
        } else {
            want.push(Ev::ClearOutput(1, 2 * SIZE));
        }
        want.extend([Ev::SetPending(false), Ev::Unlock]);
        assert_eq!(rec.log(), want, "{audio_mixers:#x}");
    }
}

#[test]
fn tick_route_runs_the_submix_first_and_never_reads_context_data() {
    let log = render(
        Model {
            has_mix: true,
            submix: true,
            mix: (true, 5),
            ..Model::default()
        },
        0x01,
        1,
    );
    assert_eq!(
        log,
        [
            Ev::HasBuffer,
            Ev::HasRender,
            Ev::HasMix,
            Ev::PointPlane(0),
            Ev::ClearMix(CHANNEL_BYTES),
            Ev::Mix(1, RATE),
            Ev::Output(1, RATE, 5, [100, 0, 0, 0, 0, 0, 0, 0]),
            Ev::IsSubmix,
            Ev::Lock,
            Ev::AudioTs,
            Ev::InputSize,
            Ev::Peek(0, SIZE),
            Ev::AudioMixers,
            Ev::Copy(1, 0, SIZE),
            Ev::SetPending(false),
            Ev::Unlock,
        ]
    );
}

#[test]
fn tick_route_without_audio_mix_goes_straight_to_the_tick() {
    let log = render(Model::default(), 0x3f, 2);
    let mut want = vec![
        Ev::HasBuffer,
        Ev::HasRender,
        Ev::HasMix,
        Ev::IsSubmix,
        Ev::Lock,
        Ev::AudioTs,
        Ev::InputSize,
    ];
    want.extend(tick_body(&[0x3f], 0x3f, 2, SIZE));
    assert_eq!(log, want);
}

#[test]
fn custom_route_never_runs_the_submix_or_the_tick() {
    let log = render(
        custom(Model {
            has_mix: true,
            submix: true,
            ..Model::default()
        }),
        0x3f,
        2,
    );
    assert!(
        !log.iter()
            .any(|e| matches!(e, Ev::HasMix | Ev::IsSubmix | Ev::Mix(..) | Ev::Peek(..)))
    );
    assert_eq!(log.last(), Some(&Ev::Unlock));
}

#[test]
fn custom_render_snapshots_each_mix_once() {
    for channels in [2, 8] {
        let rec = Rec::new(custom(Model::default()));
        custom_audio_render(&rec, (), 0x3f, channels, RATE);
        assert_eq!(rec.output_calls.get(), MAX_AUDIO_MIXES);
    }
}
