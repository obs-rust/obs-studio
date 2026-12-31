//! The owner of a source's audio input buffers
//! (`obs_core::ffi::source_audio_buffers`, #7708) on C sources: each method
//! reads and writes the field it names, and the mutex is held exactly as long
//! as the value lives. What the output path does with it is compared with the
//! original C in `obs-source-seam` (`audio_output_parity`).

use std::ffi::{c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::NonNull;

use obs_c_oracle::source_audio_output as c;
use obs_c_oracle::source_audio_output::Init;
use obs_core::ffi::source_audio_buffers::{AudioBuffers, MAX_CHANNELS};

struct Source(NonNull<c_void>);

impl Source {
    fn new(init: Init) -> Self {
        // SAFETY: a new test source, and plain values.
        unsafe {
            let source = c::oracle_audio_output_new();
            c::oracle_audio_output_set_fields(source, &raw const init);
            Self(NonNull::new(source).unwrap())
        }
    }

    fn lock(&self) -> AudioBuffers {
        // SAFETY: a live source that outlives the value in every test, whose
        // mutex this thread does not hold.
        unsafe { AudioBuffers::lock(self.0) }
    }

    /// Every field, a hash of each buffer, and " free" or " held" at the end.
    fn state(&self) -> String {
        let mut out = vec![0u8; 131_072];
        // SAFETY: a live test source and a buffer of `out.len()` bytes.
        let len = unsafe {
            let text = out.as_mut_ptr().cast::<c_char>();
            c::oracle_audio_output_state(self.0.as_ptr(), text, out.len())
        };
        out.truncate(len);
        String::from_utf8(out).unwrap()
    }

    fn free(&self) -> bool {
        let state = self.state();
        assert!(state.ends_with(" free") || state.ends_with(" held"));
        state.ends_with(" free")
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        // SAFETY: a live test source, freed once.
        unsafe { c::oracle_audio_output_free(self.0.as_ptr()) }
    }
}

fn init() -> Init {
    Init {
        timing_adjust: 1,
        next_audio_sys_ts_min: 2,
        audio_ts: 3,
        resample_offset: 4,
        sync_offset: -5,
        last_sync_offset: -6,
        timing_set: true,
        last_output_frame_ts: 7,
        own_clock_timing_adjust: 8,
        own_clock_timing_set: true,
        own_clock_compensation: true,
        ..Init::default()
    }
}

#[test]
fn each_getter_reads_its_field() {
    let source = Source::new(init());
    let buffers = source.lock();
    assert_eq!(buffers.timing_adjust(), 1);
    assert_eq!(buffers.next_audio_sys_ts_min(), 2);
    assert_eq!(buffers.audio_ts(), 3);
    assert_eq!(buffers.resample_offset(), 4);
    assert_eq!(buffers.sync_offset(), -5);
    assert_eq!(buffers.last_sync_offset(), -6);
    assert!(buffers.timing_set());
    assert_eq!(buffers.last_output_frame_ts(), 7);
    assert_eq!(buffers.own_clock_timing_adjust(), 8);
    assert!(buffers.own_clock_timing_set());
    assert!(buffers.own_clock_compensation());
    drop(buffers);

    // the flags on their own: two of them swapped would show here
    for flag in 0..3 {
        let source = Source::new(Init {
            timing_set: flag == 0,
            own_clock_timing_set: flag == 1,
            own_clock_compensation: flag == 2,
            ..Init::default()
        });
        let buffers = source.lock();
        assert_eq!(
            [
                buffers.timing_set(),
                buffers.own_clock_timing_set(),
                buffers.own_clock_compensation()
            ],
            [flag == 0, flag == 1, flag == 2]
        );
    }
}

/// The setters bring an empty source to the state the C gives a source with the
/// same values.
#[test]
fn each_setter_stores_its_field() {
    let want = Source::new(init());
    want.lock().clear_last_input_size();

    let source = Source::new(Init::default());
    let buffers = source.lock();
    buffers.set_timing_adjust(1);
    buffers.set_next_audio_sys_ts_min(2);
    buffers.set_audio_ts(3);
    buffers.set_sync_offset(-5);
    buffers.set_last_output_frame_ts(7);
    buffers.set_resample_offset(4);
    buffers.set_last_sync_offset(-6);
    buffers.set_timing_set(true);
    buffers.set_own_clock_timing_adjust(8);
    buffers.set_own_clock_timing_set(true);
    buffers.set_own_clock_compensation(true);
    buffers.clear_last_input_size();
    assert_eq!(buffers.resample_offset(), 4);
    drop(buffers);

    assert_eq!(source.state(), want.state());
}

#[test]
fn the_mutex_is_held_for_as_long_as_the_value_lives() {
    let source = Source::new(Init::default());
    assert!(source.free());
    let buffers = source.lock();
    assert!(!source.free());
    drop(buffers);
    assert!(source.free());

    // also when the holder panics
    let result = catch_unwind(AssertUnwindSafe(|| {
        let buffers = source.lock();
        buffers.input_size(MAX_CHANNELS)
    }));
    assert!(result.is_err(), "a channel past the last one");
    assert!(source.free());
}

#[test]
fn held_leaves_the_mutex_to_its_caller() {
    let source = Source::new(init());
    // SAFETY: a live test source.
    unsafe { c::oracle_audio_output_lock(source.0.as_ptr()) };
    // SAFETY: a live source that outlives the value; the mutex is held.
    let buffers = unsafe { AudioBuffers::held(source.0) };
    assert_eq!(buffers.audio_ts(), 3);
    assert!(!source.free());
    // SAFETY: this thread holds the mutex.
    unsafe { c::oracle_audio_output_unlock(source.0.as_ptr()) };
    assert!(source.free());
}

#[test]
fn each_channel_has_its_own_buffer() {
    let source = Source::new(Init::default());
    let buffers = source.lock();
    let samples = [0x5au8; 64];
    for channel in 0..MAX_CHANNELS {
        // SAFETY: at most 64 readable bytes outside the buffers.
        unsafe { buffers.push_back(channel, samples.as_ptr().cast(), 8 * channel) };
    }
    // SAFETY: 8 readable bytes outside the buffers.
    unsafe { buffers.place(0, 16, samples.as_ptr().cast(), 8) };
    buffers.pop_front(2, 4);
    buffers.pop_back(3, 20);
    let sizes: Vec<usize> = (0..MAX_CHANNELS).map(|c| buffers.input_size(c)).collect();
    assert_eq!(sizes, [24, 8, 12, 4, 32, 40, 48, 56]);
}

/// The buffer a C step is handed is the channel's own.
#[test]
fn input_is_the_buffer_of_its_channel() {
    let source = Source::new(Init::default());
    let buffers = source.lock();
    let samples = [0x5au8; 64];
    for channel in 0..MAX_CHANNELS {
        // SAFETY: 8 * channel readable bytes outside the buffers.
        unsafe { buffers.push_back(channel, samples.as_ptr().cast(), 8 * channel) };
        // SAFETY: a deque of the live source, whose mutex is held.
        assert_eq!(unsafe { (*buffers.input(channel)).size }, 8 * channel);
    }
    let result = catch_unwind(AssertUnwindSafe(|| buffers.input(MAX_CHANNELS)));
    assert!(result.is_err(), "a channel past the last one");
}

/// The flag is read with the mutex free and with another holder.
#[test]
fn the_own_clock_flag_is_read_without_the_mutex() {
    for flag in [false, true] {
        let source = Source::new(Init {
            timing_set: !flag,
            own_clock_timing_set: !flag,
            own_clock_compensation: flag,
            ..Init::default()
        });
        // SAFETY: a live source.
        let read = || unsafe { AudioBuffers::own_clock_compensation_unlocked(source.0) };
        assert_eq!(read(), flag);
        let buffers = source.lock();
        assert_eq!(read(), flag);
        drop(buffers);
        assert!(source.free());
    }
}

/// What a discard step writes through each address arrives in the field of that
/// name, as C reads it.
#[test]
fn the_discard_steps_get_the_fields_of_the_source() {
    use obs_c_oracle::audio_callback as tick;

    let core = tick::CoreInit::default();
    let init = tick::SourceInit {
        audio_ts: 0x11,
        frames: 3,
        ..tick::SourceInit::default()
    };
    let state = |world: *mut c_void| {
        let mut out = vec![0u8; 65_536];
        // SAFETY: a live world and a buffer of `out.len()` bytes.
        let len = unsafe { tick::oracle_tick_state(world, out.as_mut_ptr().cast(), out.len()) };
        out.truncate(len);
        let all = String::from_utf8(out).unwrap();
        all.split("|src ").nth(1).unwrap().to_owned()
    };
    // SAFETY: a world of this test's own with one source of two channels.
    unsafe {
        let world = tick::oracle_tick_new(48_000, 2, &raw const core);
        let id = tick::oracle_tick_add_source(world, &raw const init);
        let source = NonNull::new(tick::oracle_tick_source(world, id)).unwrap();
        let before = state(world);
        assert!(before.contains(" ready nostop untimed "), "{before}");

        let buffers = AudioBuffers::lock(source);
        let input = buffers.discard_input();
        assert_eq!(input.buf, buffers.input(0));
        assert_eq!((*input.buf).size, 12);
        assert_eq!(*input.audio_ts, 0x11);
        assert_eq!(*input.last_size, 7);
        drop(buffers);

        // one flag at a time: two of them swapped would show
        *input.pending = true;
        assert!(state(world).contains(" pending nostop untimed "));
        *input.pending = false;
        *input.pending_stop = true;
        assert!(state(world).contains(" ready stop untimed "));
        *input.pending_stop = false;
        *input.timing_set = true;
        assert!(state(world).contains(" ready nostop timed "));
        tick::oracle_tick_free(world);
    }
}
