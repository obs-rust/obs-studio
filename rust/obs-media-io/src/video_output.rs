//! Intentional C difference: replacements do not inherit old scaler buffers.
//!
//! Intentional C differences: scaler creation rechecks duplicate inputs,
//! and self-disconnection does not skip the following video subscriber.
//! Inputs with an equal conversion share one scaler, so a frame is converted
//! once and copied for the others. C converts it for each input. Each input
//! still has its own buffers, because its callback may write into the frame.
//!
//! Safe core of `libobs/media-io/video-io.c`.
//!
//! The video thread, the cache, and the input list live here. The C ABI
//! shims and the FFmpeg scaler calls live in [`crate::ffi::video_io`].
//!
//! Intentional differences from the C file, also listed in `rust/README.md`:
//! cache frames are zeroed (`VideoFrame` allocates with `vec`), where C's
//! `bmalloc` leaves them uninitialized. `close` on a frame-rate-divisor
//! child stops the root and frees only the child; C frees the parent's
//! cache and mutexes too. The stop flag is an atomic; C uses a plain
//! `bool`. `connect` on a null output returns false; C crashes in
//! `get_root` before the null check. A null `get_skipped_frames` or
//! `get_total_frames` returns 0; C dereferences the handle. A null `info`
//! or out-pointer to `open` returns `VIDEO_OUTPUT_INVALIDPARAM`; C crashes.
//! A null frame pointer to `lock_frame` returns true and writes nothing;
//! C crashes in `memcpy`.

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

use obs_util::ffi::tsan;
use obs_util::threading::Sem;

use crate::platform::ReMutex;
use crate::video_frame::VideoFrame;
use crate::video_io::{MAX_AV_PLANES, VideoFormat, video_format_from_c};

const MAX_CACHE: usize = 16;
const MAX_CONVERT_BUFFERS: usize = 3;
const VIDEO_RANGE_FULL: i32 = 2;
const VIDEO_CS_DEFAULT: i32 = 0;
const VIDEO_CS_709: i32 = 2;
const VIDEO_CS_SRGB: i32 = 3;
const VIDEO_CS_2100_PQ: i32 = 4;
const VIDEO_CS_2100_HLG: i32 = 5;

/// One frame the callback is allowed to read. The pointers stay valid until
/// the callback returns: the source buffer lives in the cache, and a convert
/// buffer lives on the input, which the input lock still owns.
#[derive(Clone, Copy)]
pub(crate) struct FrameView {
    pub data: [*mut u8; MAX_AV_PLANES],
    pub linesize: [u32; MAX_AV_PLANES],
    pub timestamp: u64,
}

/// `struct video_scale_info` as plain integers. The shim copies the C struct.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct RawScale {
    pub format: i32,
    pub width: u32,
    pub height: u32,
    pub range: i32,
    pub colorspace: i32,
}

pub(crate) enum ScalerFail {
    BadConversion,
    Failed,
}

/// What [`VideoHost::create_scaler`] builds. The FFmpeg object stays in the
/// shim; this trait is the only thing the core calls.
pub(crate) trait Scaler: Send {
    fn scale(&mut self, src: &FrameView, dst: &mut VideoFrame) -> bool;
}

/// Host services the core cannot name without the C ABI: the profiler, the
/// log, the callback, and the scaler. Implemented in `ffi`.
pub(crate) trait VideoHost: Send + Sync {
    fn thread_start(&self);
    fn profile_begin(&self);
    fn profile_end(&self);
    fn reenable(&self);
    fn deliver(&self, callback: usize, param: usize, frame: &FrameView);
    fn warn_scale_failed(&self);
    fn scaler_error(&self, bad_conversion: bool);
    fn log_skipped(&self, skipped: i64, total: i64);
    fn create_scaler(&self, dst: &RawScale, src: &RawScale) -> Result<Box<dyn Scaler>, ScalerFail>;
}

/// Parameters `video_output_open` accepted. `cache_size` is already clamped.
pub(crate) struct OpenInfo {
    pub format: i32,
    pub width: u32,
    pub height: u32,
    pub cache_size: usize,
    pub range: i32,
    pub colorspace: i32,
}

struct Slot {
    frame: Option<VideoFrame>,
    timestamp: u64,
    skipped: i32,
    count: i32,
}

struct Data {
    slots: Vec<Slot>,
    cache_size: usize,
    available: usize,
    first_added: usize,
    last_added: usize,
}

/// Holds `Shared::data`. The lock orders a slot's frame between the graphics
/// thread, which fills it after `lock_frame`, and the video thread, which reads
/// it before `advance_frame_slot` hands the slot back. TSan does not see a std
/// `Mutex`, so this tells it what the lock orders, as `ReMutex` does (#7380).
struct DataGuard<'a> {
    guard: MutexGuard<'a, Data>,
    mutex: &'a Mutex<Data>,
}

impl<'a> DataGuard<'a> {
    fn lock(mutex: &'a Mutex<Data>) -> Self {
        let guard = mutex.lock().unwrap_or_else(|err| err.into_inner());
        tsan::acquire(mutex);
        Self { guard, mutex }
    }
}

impl Drop for DataGuard<'_> {
    fn drop(&mut self) {
        // Runs before `guard` unlocks.
        tsan::release(self.mutex);
    }
}

impl core::ops::Deref for DataGuard<'_> {
    type Target = Data;
    fn deref(&self) -> &Data {
        &self.guard
    }
}

impl core::ops::DerefMut for DataGuard<'_> {
    fn deref_mut(&mut self) -> &mut Data {
        &mut self.guard
    }
}

struct Input {
    id: u64,
    callback: usize,
    param: usize,
    divisor: u32,
    counter: u32,
    /// A grouped encoder's phase starts at the group's start frame: frames
    /// rendered before this timestamp are not delivered and do not move
    /// `counter`. 0 when the input has no pending phase.
    start_timestamp: u64,
    /// ID of the [`Converter`] this input takes its frames from. `None` gets
    /// the output's own frame.
    converter: Option<u64>,
    /// Pre-boxed convert frames allocated once in `connect()` so `prepare_input`
    /// moves a pointer out and back in O(1) with zero per-frame allocation.
    buffers: [Option<Box<VideoFrame>>; MAX_CONVERT_BUFFERS],
    /// C's `cur_frame`, which starts at 0 and is incremented before use, so
    /// the first scaled frame is buffer 1.
    cur: usize,
    /// `frame_gen` of the last `cur_frame()` pass that visited this
    /// registration. 0 means never visited (or cleared on generation wrap).
    last_visited_gen: u64,
}

/// A scaler shared by every input with this conversion. `disconnect()` drops it
/// with its last input.
struct Converter {
    id: u64,
    conversion: RawScale,
    /// Out of the list only while `scale` runs.
    scaler: Option<Box<dyn Scaler>>,
    /// The converted frame for the inputs that still have to get it.
    /// `connect()` allocates it for the second input.
    shared: Option<Box<VideoFrame>>,
    /// `frame_gen` of the frame that `shared` holds, or that failed. 0: none.
    shared_gen: u64,
    shared_ok: bool,
}

struct InputsState {
    inputs: Vec<Input>,
    converters: Vec<Converter>,
    /// Monotonic registration ID; starts at 1 (0 is never assigned).
    next_id: u64,
    /// Bumped whenever `connect()` or `disconnect()` mutates `inputs`.
    topology_version: u64,
    /// Monotonic per-frame generation counter; 0 is reserved as sentinel.
    frame_gen: u64,
    /// `(callback, param)` pairs of registrations that were already visited in
    /// the active `cur_frame()` pass and then removed by `disconnect()` before
    /// `cur_frame()` finished. Empty in steady state (zero allocations).
    disconnected_visited: Vec<(usize, usize)>,
    /// True while `cur_frame()` is actively iterating `inputs`.
    in_frame: bool,
}

impl InputsState {
    fn new() -> Self {
        Self {
            inputs: Vec::new(),
            converters: Vec::new(),
            next_id: 1,
            topology_version: 0,
            frame_gen: 0,
            disconnected_visited: Vec::new(),
            in_frame: false,
        }
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        if self.next_id == 0 {
            self.next_id = 1;
        }
        id
    }

    fn advance_frame_gen(&mut self) -> u64 {
        self.frame_gen = self.frame_gen.wrapping_add(1);
        if self.frame_gen == 0 {
            for input in &mut self.inputs {
                input.last_visited_gen = 0;
            }
            for converter in &mut self.converters {
                converter.shared_gen = 0;
            }
            self.frame_gen = 1;
        }
        self.frame_gen
    }

    fn has_input(&self, callback: usize, param: usize) -> bool {
        self.inputs
            .iter()
            .any(|input| input.callback == callback && input.param == param)
    }

    /// The converter for `conversion`, for one more input. It takes `created`
    /// only when there is none yet: a reentrant `connect()` may have added it.
    fn join_converter(
        &mut self,
        conversion: RawScale,
        created: &mut Option<Box<dyn Scaler>>,
        new_frame: impl FnOnce() -> Box<VideoFrame>,
    ) -> u64 {
        let existing = self
            .converters
            .iter_mut()
            .find(|converter| converter.conversion == conversion);
        if let Some(converter) = existing {
            converter.shared.get_or_insert_with(new_frame);
            return converter.id;
        }
        let scaler = created.take().expect("a new conversion has a scaler");
        let id = self.alloc_id();
        self.converters.push(Converter {
            id,
            conversion,
            scaler: Some(scaler),
            shared: None,
            shared_gen: 0,
            shared_ok: false,
        });
        id
    }

    /// Whether another input with this conversion still takes this frame.
    fn others_take(&self, id: u64, converter: u64, timestamp: u64) -> bool {
        self.inputs.iter().any(|input| {
            input.id != id
                && input.converter == Some(converter)
                && input.last_visited_gen != self.frame_gen
                && input.counter == 0
                && input.start_timestamp <= timestamp
        })
    }

    fn converter_for(&self, conversion: &RawScale) -> Option<u64> {
        self.converters
            .iter()
            .find(|converter| converter.conversion == *conversion)
            .map(|converter| converter.id)
    }
}

struct FrameAbortGuard<'a> {
    inputs: &'a ReMutex<InputsState>,
    armed: bool,
}

impl Drop for FrameAbortGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            let mut guard = self.inputs.lock();
            guard.with_mut(|state| {
                state.in_frame = false;
                if !state.disconnected_visited.is_empty() {
                    state.disconnected_visited.clear();
                }
            });
        }
    }
}

/// What one input needs for this frame. The scaler and the convert buffer
/// come out of the list so `scale` can log without holding `&mut` on it.
enum Prep {
    Next,
    Direct {
        callback: usize,
        param: usize,
    },
    /// Another input's turn already converted this frame. `None`: it failed.
    Converted {
        callback: usize,
        param: usize,
        view: Option<FrameView>,
    },
    Scale {
        id: u64,
        hint_idx: usize,
        converter: u64,
        callback: usize,
        param: usize,
        cur: usize,
        scaler: Box<dyn Scaler>,
        buffer: Box<VideoFrame>,
    },
}

enum Scaled {
    Gone,
    Failed,
    Ready(FrameView),
}

struct Shared {
    data: Mutex<Data>,
    inputs: ReMutex<InputsState>,
    sem: std::pin::Pin<Box<Sem>>,
    stop: AtomicBool,
    skipped: AtomicI64,
    total: AtomicI64,
    raw_active: AtomicBool,
    gpu_refs: AtomicI64,
    width: u32,
    height: u32,
    format: i32,
    range: i32,
    colorspace: i32,
    host: Box<dyn VideoHost>,
}

/// One root video output. A frame-rate-divisor child is not this type; the
/// shim keeps the child and forwards calls here.
pub(crate) struct VideoOutput {
    shared: Arc<Shared>,
    join: Mutex<Option<JoinHandle<()>>>,
}

impl VideoOutput {
    pub(crate) fn open(
        info: OpenInfo,
        frame_time: u64,
        host: Box<dyn VideoHost>,
    ) -> Result<Self, ()> {
        let format = video_format_from_c(info.format).unwrap_or(VideoFormat::None);
        let mut slots = Vec::with_capacity(MAX_CACHE);
        for i in 0..MAX_CACHE {
            let frame = if i < info.cache_size {
                Some(VideoFrame::new(format, info.width, info.height))
            } else {
                None
            };
            slots.push(Slot {
                frame,
                timestamp: 0,
                skipped: 0,
                count: 0,
            });
        }
        let sem = Sem::try_new(0).ok_or(())?;
        let shared = Arc::new(Shared {
            data: Mutex::new(Data {
                slots,
                cache_size: info.cache_size,
                available: info.cache_size,
                first_added: 0,
                last_added: 0,
            }),
            inputs: ReMutex::new(InputsState::new()),
            sem,
            stop: AtomicBool::new(false),
            skipped: AtomicI64::new(0),
            total: AtomicI64::new(0),
            raw_active: AtomicBool::new(false),
            gpu_refs: AtomicI64::new(0),
            width: info.width,
            height: info.height,
            format: info.format,
            range: info.range,
            colorspace: info.colorspace,
            host,
        });
        let thread_shared = Arc::clone(&shared);
        let handle = thread::Builder::new()
            .spawn(move || thread_main(thread_shared, frame_time))
            .map_err(|_| ())?;
        Ok(Self {
            shared,
            join: Mutex::new(Some(handle)),
        })
    }

    pub(crate) fn stop(&self) {
        if self.shared.stop.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = self.shared.sem.post();
        let handle = self
            .join
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }

    pub(crate) fn stopped(&self) -> bool {
        self.shared.stop.load(Ordering::SeqCst)
    }

    pub(crate) fn active(&self) -> bool {
        self.shared.raw_active.load(Ordering::SeqCst)
    }

    pub(crate) fn skipped_frames(&self) -> u32 {
        self.shared.skipped.load(Ordering::SeqCst) as u32
    }

    pub(crate) fn total_frames(&self) -> u32 {
        self.shared.total.load(Ordering::SeqCst) as u32
    }

    pub(crate) fn inc_texture_frames(&self) {
        self.shared.total.fetch_add(1, Ordering::SeqCst);
    }

    pub(crate) fn inc_texture_skipped_frames(&self) {
        self.shared.skipped.fetch_add(1, Ordering::SeqCst);
    }

    pub(crate) fn inc_texture_encoders(&self) {
        let new = self.shared.gpu_refs.fetch_add(1, Ordering::SeqCst) + 1;
        if new == 1 && !self.shared.raw_active.load(Ordering::SeqCst) {
            self.reset_frames();
        }
    }

    pub(crate) fn dec_texture_encoders(&self) {
        let new = self.shared.gpu_refs.fetch_sub(1, Ordering::SeqCst) - 1;
        if new == 0 && !self.shared.raw_active.load(Ordering::SeqCst) {
            self.shared.host.log_skipped(
                self.shared.skipped.load(Ordering::SeqCst),
                self.shared.total.load(Ordering::SeqCst),
            );
        }
    }

    fn reset_frames(&self) {
        self.shared.skipped.store(0, Ordering::SeqCst);
        self.shared.total.store(0, Ordering::SeqCst);
    }

    pub(crate) fn connect(
        &self,
        conversion: Option<RawScale>,
        divisor: u32,
        callback: usize,
        param: usize,
    ) -> bool {
        if callback == 0 || divisor == 0 {
            return false;
        }
        let from = self.output_scale();
        let mut guard = self.shared.inputs.lock();
        // Decide under `&mut`, then drop that borrow before the host runs.
        // `create_scaler` calls `blog`, and a log handler on this thread can
        // connect again. The guard stays held so other threads still wait,
        // matching the C input mutex around `video_input_init`.
        let prepared = guard.with_mut(|state| {
            if state.has_input(callback, param) {
                return None;
            }
            let mut conversion = conversion.unwrap_or(from);
            if conversion.width == 0 {
                conversion.width = from.width;
            }
            if conversion.height == 0 {
                conversion.height = from.height;
            }
            let scale = needs_scaler(&conversion, &from);
            let create = scale && state.converter_for(&conversion).is_none();
            Some((conversion, scale, create))
        });
        let Some((conversion, scale, create)) = prepared else {
            return false;
        };
        let mut created = if create {
            let scaler = match self.shared.host.create_scaler(&conversion, &from) {
                Ok(scaler) => scaler,
                Err(ScalerFail::BadConversion) => {
                    self.shared.host.scaler_error(true);
                    return false;
                }
                Err(ScalerFail::Failed) => {
                    self.shared.host.scaler_error(false);
                    return false;
                }
            };
            Some(scaler)
        } else {
            None
        };
        let new_frame = || {
            let format = video_format_from_c(conversion.format).unwrap_or(VideoFormat::None);
            Box::new(VideoFrame::new(format, conversion.width, conversion.height))
        };
        let buffers = std::array::from_fn(|_| scale.then(new_frame));
        // Declared after `guard`, so a scaler this call does not need is
        // dropped before the lock is released, but outside `with_mut`.
        guard.with_mut(|state| {
            // Scaler creation may reenter connect through a log callback.
            // Recheck after it returns so the same input is stored only once.
            if state.has_input(callback, param) {
                return false;
            }
            let converter = if scale {
                Some(state.join_converter(conversion, &mut created, new_frame))
            } else {
                None
            };
            let first = state.inputs.is_empty();
            let id = state.alloc_id();
            let last_visited_gen =
                if state.in_frame && state.disconnected_visited.contains(&(callback, param)) {
                    state.frame_gen
                } else {
                    0
                };
            state.inputs.push(Input {
                id,
                callback,
                param,
                divisor,
                counter: 0,
                start_timestamp: 0,
                converter,
                buffers,
                cur: 0,
                last_visited_gen,
            });
            state.topology_version = state.topology_version.wrapping_add(1);
            if first {
                if self.shared.gpu_refs.load(Ordering::SeqCst) == 0 {
                    self.reset_frames();
                }
                self.shared.raw_active.store(true, Ordering::SeqCst);
            }
            true
        })
    }

    pub(crate) fn disconnect(&self, callback: usize, param: usize) -> bool {
        if callback == 0 {
            return false;
        }
        let mut guard = self.shared.inputs.lock();
        let removed = guard.with_mut(|state| {
            let idx = state
                .inputs
                .iter()
                .position(|input| input.callback == callback && input.param == param)?;
            let input = state.inputs.remove(idx);
            if let Some(id) = input.converter
                && !state.inputs.iter().any(|other| other.converter == Some(id))
            {
                state.converters.retain(|converter| converter.id != id);
            }
            state.topology_version = state.topology_version.wrapping_add(1);
            if state.in_frame && input.last_visited_gen == state.frame_gen {
                let key = (input.callback, input.param);
                if !state.disconnected_visited.contains(&key) {
                    state.disconnected_visited.push(key);
                }
            }
            Some(state.inputs.is_empty())
        });
        let Some(empty) = removed else {
            return false;
        };
        if empty {
            self.shared.raw_active.store(false, Ordering::SeqCst);
            if self.shared.gpu_refs.load(Ordering::SeqCst) == 0 {
                self.shared.host.log_skipped(
                    self.shared.skipped.load(Ordering::SeqCst),
                    self.shared.total.load(Ordering::SeqCst),
                );
            }
        }
        true
    }

    /// C's `video_output_align_frame_rate_divisor`: the next frame at or after
    /// `start_timestamp` is the first of a new divisor phase.
    pub(crate) fn align_divisor(
        &self,
        start_timestamp: u64,
        callback: usize,
        param: usize,
    ) -> bool {
        if callback == 0 {
            return false;
        }
        let mut guard = self.shared.inputs.lock();
        guard.with_mut(|state| {
            let Some(input) = state
                .inputs
                .iter_mut()
                .find(|input| input.callback == callback && input.param == param)
            else {
                return false;
            };
            input.counter = 0;
            input.start_timestamp = start_timestamp;
            true
        })
    }

    pub(crate) fn lock_frame(&self, count: i32, timestamp: u64) -> Option<FrameView> {
        let mut data_guard = DataGuard::lock(&self.shared.data);
        let data = &mut *data_guard;
        if data.available == 0 {
            let slot = &mut data.slots[data.last_added];
            slot.count = slot.count.wrapping_add(count);
            slot.skipped = slot.skipped.wrapping_add(count);
            return None;
        }
        if data.available != data.cache_size {
            data.last_added += 1;
            if data.last_added == data.cache_size {
                data.last_added = 0;
            }
        }
        let slot = &mut data.slots[data.last_added];
        slot.timestamp = timestamp;
        slot.count = count;
        slot.skipped = 0;
        let frame = slot.frame.as_mut().expect("locked slot has a frame");
        Some(frame_view(frame, timestamp))
    }

    pub(crate) fn unlock_frame(&self) {
        let mut data_guard = DataGuard::lock(&self.shared.data);
        let data = &mut *data_guard;
        data.available = data.available.wrapping_sub(1);
        let _ = self.shared.sem.post();
    }

    fn output_scale(&self) -> RawScale {
        RawScale {
            format: self.shared.format,
            width: self.shared.width,
            height: self.shared.height,
            range: self.shared.range,
            colorspace: self.shared.colorspace,
        }
    }
}

impl Drop for VideoOutput {
    fn drop(&mut self) {
        self.stop();
    }
}

fn thread_main(shared: Arc<Shared>, frame_time: u64) {
    shared.host.thread_start();
    loop {
        if shared.sem.wait() != 0 {
            break;
        }
        if shared.stop.load(Ordering::SeqCst) {
            break;
        }
        shared.host.profile_begin();
        while !shared.stop.load(Ordering::SeqCst) && !cur_frame(&shared, frame_time) {
            shared.total.fetch_add(1, Ordering::SeqCst);
        }
        shared.total.fetch_add(1, Ordering::SeqCst);
        shared.host.profile_end();
        shared.host.reenable();
    }
}

fn cur_frame(shared: &Shared, frame_time: u64) -> bool {
    let source = {
        let mut data_guard = DataGuard::lock(&shared.data);
        let data = &mut *data_guard;
        let slot = &mut data.slots[data.first_added];
        let timestamp = slot.timestamp;
        let frame = slot.frame.as_mut().expect("cache slot has a frame");
        frame_view(frame, timestamp)
    };

    deliver_to_inputs(shared, &source);
    advance_frame_slot(shared, frame_time)
}

fn deliver_to_inputs(shared: &Shared, source: &FrameView) {
    let mut guard = shared.inputs.lock();
    let mut abort_guard = FrameAbortGuard {
        inputs: &shared.inputs,
        armed: true,
    };
    // Callbacks may remove inputs and reconnect the same callback/param.
    // Visit each registration at most once via `frame_gen`, and defer a
    // replacement of an already visited callback/param until the next
    // frame (tracked via `disconnected_visited` only when a visited
    // registration is disconnected during this pass). New subscribers with
    // a different callback/param still receive this frame.
    let mut cursor = 0usize;
    let (frame_gen, mut observed_version) = guard.with_mut(|state| {
        let frame_gen = state.advance_frame_gen();
        state.in_frame = true;
        if !state.disconnected_visited.is_empty() {
            state.disconnected_visited.clear();
        }
        (frame_gen, state.topology_version)
    });
    loop {
        let prep = guard.with_mut(|state| {
            if state.topology_version != observed_version {
                observed_version = state.topology_version;
                cursor = 0;
            }
            while cursor < state.inputs.len() {
                let idx = cursor;
                cursor += 1;
                if state.inputs[idx].last_visited_gen != frame_gen {
                    state.inputs[idx].last_visited_gen = frame_gen;
                    return Some(prepare_input(state, idx, source.timestamp));
                }
            }
            state.in_frame = false;
            if !state.disconnected_visited.is_empty() {
                state.disconnected_visited.clear();
            }
            None
        });
        let Some(prep) = prep else {
            abort_guard.armed = false;
            break;
        };
        match prep {
            Prep::Next => {}
            Prep::Direct { callback, param } => {
                // The `&mut` has ended. The guard stays held, so other
                // threads still wait. This thread's callback may connect.
                shared.host.deliver(callback, param, source);
            }
            Prep::Converted {
                callback,
                param,
                view,
            } => match view {
                Some(view) => shared.host.deliver(callback, param, &view),
                None => shared.host.warn_scale_failed(),
            },
            Prep::Scale {
                id,
                hint_idx,
                converter,
                callback,
                param,
                cur,
                mut scaler,
                mut buffer,
            } => {
                // `video_scaler_scale` blogs when `sws_scale` fails. The
                // scaler and the buffer are not in the list for that call.
                let ok = scaler.scale(source, &mut buffer);
                let scaled = guard.with_mut(|state| {
                    let others = state.others_take(id, converter, source.timestamp);
                    let Some(converter) = state.converters.iter_mut().find(|c| c.id == converter)
                    else {
                        return Scaled::Gone;
                    };
                    converter.scaler = Some(scaler);
                    converter.shared_gen = 0;
                    converter.shared_ok = ok;
                    if !ok {
                        converter.shared_gen = frame_gen;
                    } else if others && let Some(shared) = &mut converter.shared {
                        // Before the callback, which may write into `buffer`.
                        shared.copy_same(&buffer);
                        converter.shared_gen = frame_gen;
                    }
                    let input = match state.inputs.get_mut(hint_idx) {
                        Some(input) if input.id == id => input,
                        _ => match state.inputs.iter_mut().find(|input| input.id == id) {
                            Some(input) => input,
                            None => return Scaled::Gone,
                        },
                    };
                    let slot = input.buffers[cur].insert(buffer);
                    if ok {
                        Scaled::Ready(frame_view(slot, source.timestamp))
                    } else {
                        Scaled::Failed
                    }
                });
                match scaled {
                    Scaled::Ready(view) => shared.host.deliver(callback, param, &view),
                    Scaled::Failed => shared.host.warn_scale_failed(),
                    Scaled::Gone => {}
                }
            }
        }
    }
}

fn advance_frame_slot(shared: &Shared, frame_time: u64) -> bool {
    let mut data_guard = DataGuard::lock(&shared.data);
    let data = &mut *data_guard;
    let slot = &mut data.slots[data.first_added];
    slot.timestamp = slot.timestamp.wrapping_add(frame_time);
    slot.count = slot.count.wrapping_sub(1);
    let complete = slot.count == 0;
    let skipped_flag = slot.skipped > 0;
    if complete {
        data.first_added += 1;
        if data.first_added == data.cache_size {
            data.first_added = 0;
        }
        data.available += 1;
        if data.available == data.cache_size {
            data.last_added = data.first_added;
        }
    } else if skipped_flag {
        slot.skipped = slot.skipped.wrapping_sub(1);
        shared.skipped.fetch_add(1, Ordering::SeqCst);
    }
    complete
}

fn prepare_input(state: &mut InputsState, hint_idx: usize, timestamp: u64) -> Prep {
    let input = &mut state.inputs[hint_idx];
    // A grouped encoder's phase starts at the group's start frame: the frames
    // rendered before it are dropped and leave the counter alone.
    if input.start_timestamp != 0 {
        if timestamp < input.start_timestamp {
            return Prep::Next;
        }
        input.start_timestamp = 0;
    }
    let skip = input.counter;
    input.counter = input.counter.wrapping_add(1);
    if input.counter == input.divisor {
        input.counter = 0;
    }
    if skip != 0 {
        return Prep::Next;
    }
    let callback = input.callback;
    let param = input.param;
    let Some(converter_id) = input.converter else {
        return Prep::Direct { callback, param };
    };
    input.cur += 1;
    if input.cur == MAX_CONVERT_BUFFERS {
        input.cur = 0;
    }
    let id = input.id;
    let cur = input.cur;
    let others = state.others_take(id, converter_id, timestamp);
    let buffer = &mut state.inputs[hint_idx].buffers[cur];
    let converter = state
        .converters
        .iter_mut()
        .find(|converter| converter.id == converter_id)
        .expect("a scaled input has its converter");
    if converter.shared_gen == state.frame_gen {
        let view = converter.shared_ok.then(|| {
            let buffer = buffer.as_mut().expect("convert buffer present");
            let shared = converter.shared.as_mut().expect("shared frame present");
            if others {
                buffer.copy_same(shared);
            } else {
                // The last one takes the frame itself. An input that connects
                // in its callback converts the source again.
                std::mem::swap(buffer, shared);
                converter.shared_gen = 0;
            }
            frame_view(buffer, timestamp)
        });
        return Prep::Converted {
            callback,
            param,
            view,
        };
    }
    Prep::Scale {
        id,
        hint_idx,
        converter: converter_id,
        callback,
        param,
        cur,
        scaler: converter.scaler.take().expect("scaler present"),
        buffer: buffer.take().expect("convert buffer present"),
    }
}

fn frame_view(frame: &mut VideoFrame, timestamp: u64) -> FrameView {
    let mut data = [std::ptr::null_mut(); MAX_AV_PLANES];
    let mut linesize = [0; MAX_AV_PLANES];
    for plane in 0..MAX_AV_PLANES {
        linesize[plane] = frame.linesize(plane);
        if let Some(bytes) = frame.plane_mut(plane) {
            data[plane] = bytes.as_mut_ptr();
        }
    }
    FrameView {
        data,
        linesize,
        timestamp,
    }
}

fn needs_scaler(conversion: &RawScale, from: &RawScale) -> bool {
    conversion.width != from.width
        || conversion.height != from.height
        || conversion.format != from.format
        || !match_range(conversion.range, from.range)
        || !match_space(conversion.colorspace, from.colorspace)
}

fn match_range(a: i32, b: i32) -> bool {
    (a == VIDEO_RANGE_FULL) == (b == VIDEO_RANGE_FULL)
}

fn collapse_space(cs: i32) -> i32 {
    match cs {
        VIDEO_CS_SRGB => VIDEO_CS_709,
        VIDEO_CS_2100_HLG => VIDEO_CS_2100_PQ,
        other => other,
    }
}

fn match_space(a: i32, b: i32) -> bool {
    a == VIDEO_CS_DEFAULT || b == VIDEO_CS_DEFAULT || collapse_space(a) == collapse_space(b)
}

#[cfg(test)]
#[allow(unsafe_code)] // the scaler reenters through the test's output pointer
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::Duration;

    use super::{FrameView, OpenInfo, RawScale, Scaler, ScalerFail, VideoHost, VideoOutput};
    use crate::video_frame::VideoFrame;
    use crate::video_io::VideoFormat;

    struct State {
        output: AtomicPtr<VideoOutput>,
        reenter_creation: AtomicBool,
        self_remove: AtomicBool,
        replace_on_scale: AtomicBool,
        reconnects_left: AtomicUsize,
        hit: Mutex<Vec<usize>>,
        lock: Mutex<usize>,
        cv: Condvar,
    }

    struct TestHost(Arc<State>);

    struct Reenter {
        state: Arc<State>,
        once: AtomicBool,
    }

    impl Scaler for Reenter {
        fn scale(&mut self, _src: &FrameView, dst: &mut VideoFrame) -> bool {
            if self.once.swap(false, Ordering::SeqCst) {
                let ptr = self.state.output.load(Ordering::Acquire);
                assert!(!ptr.is_null());
                // SAFETY: the test stores this pointer before `connect` and
                // joins the video thread, via `stop`, before the output drops.
                let output = unsafe { &*ptr };
                if self.state.replace_on_scale.swap(false, Ordering::SeqCst) {
                    assert!(output.disconnect(1, 0));
                    assert!(output.connect(None, 1, 1, 0));
                }
                assert!(output.connect(None, 1, 2, 0));
            }
            let _ = dst.linesize(0);
            true
        }
    }

    impl VideoHost for TestHost {
        fn thread_start(&self) {}
        fn profile_begin(&self) {}
        fn profile_end(&self) {}
        fn reenable(&self) {}
        fn deliver(&self, callback: usize, _param: usize, _frame: &FrameView) {
            if callback == 1 && self.0.self_remove.swap(false, Ordering::SeqCst) {
                let ptr = self.0.output.load(Ordering::Acquire);
                // SAFETY: the output stays alive until its worker is joined.
                let output = unsafe { &*ptr };
                assert!(output.disconnect(callback, 0));
                if self
                    .0
                    .reconnects_left
                    .try_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                        left.checked_sub(1)
                    })
                    .is_ok()
                {
                    assert!(output.connect(None, 1, callback, 0));
                    self.0.self_remove.store(true, Ordering::SeqCst);
                }
            }
            self.0.hit.lock().unwrap().push(callback);
            let mut count = self.0.lock.lock().unwrap();
            *count += 1;
            self.0.cv.notify_all();
        }
        fn warn_scale_failed(&self) {}
        fn scaler_error(&self, _bad_conversion: bool) {}
        fn log_skipped(&self, _skipped: i64, _total: i64) {}
        fn create_scaler(
            &self,
            _dst: &RawScale,
            _src: &RawScale,
        ) -> Result<Box<dyn Scaler>, ScalerFail> {
            if self.0.reenter_creation.swap(false, Ordering::SeqCst) {
                let ptr = self.0.output.load(Ordering::Acquire);
                // SAFETY: the test keeps its output alive throughout connect.
                assert!(unsafe { &*ptr }.connect(None, 1, 1, 0));
            }
            Ok(Box::new(Reenter {
                state: Arc::clone(&self.0),
                once: AtomicBool::new(true),
            }))
        }
    }

    #[test]
    fn scale_reenter_connects() {
        let state = Arc::new(State {
            output: AtomicPtr::new(std::ptr::null_mut()),
            reenter_creation: AtomicBool::new(false),
            self_remove: AtomicBool::new(false),
            replace_on_scale: AtomicBool::new(false),
            reconnects_left: AtomicUsize::new(0),
            hit: Mutex::new(Vec::new()),
            lock: Mutex::new(0),
            cv: Condvar::new(),
        });
        let output = VideoOutput::open(
            OpenInfo {
                format: VideoFormat::Rgba as i32,
                width: 4,
                height: 4,
                cache_size: 1,
                range: 0,
                colorspace: 0,
            },
            33_333_333,
            Box::new(TestHost(Arc::clone(&state))),
        )
        .expect("open");
        state.output.store(
            std::ptr::from_ref(&output) as *mut VideoOutput,
            Ordering::Release,
        );
        let conversion = RawScale {
            format: VideoFormat::Rgba as i32,
            width: 2,
            height: 4,
            range: 0,
            colorspace: 0,
        };
        assert!(output.connect(Some(conversion), 1, 1, 0));
        assert!(output.lock_frame(1, 1_000).is_some());
        output.unlock_frame();

        let count = state.lock.lock().unwrap();
        let (count, timeout) = state
            .cv
            .wait_timeout_while(count, Duration::from_secs(2), |count| *count < 2)
            .unwrap();
        assert!(
            !timeout.timed_out(),
            "scale reentry did not deliver both inputs"
        );
        assert_eq!(*count, 2);
        drop(count);
        output.stop();
        assert_eq!(state.hit.lock().unwrap().as_slice(), &[1, 2]);
    }
    #[test]
    fn scaler_creation_reentry_does_not_duplicate_input() {
        let state = Arc::new(State {
            output: AtomicPtr::new(std::ptr::null_mut()),
            reenter_creation: AtomicBool::new(true),
            self_remove: AtomicBool::new(false),
            replace_on_scale: AtomicBool::new(false),
            reconnects_left: AtomicUsize::new(0),
            hit: Mutex::new(Vec::new()),
            lock: Mutex::new(0),
            cv: Condvar::new(),
        });
        let output = VideoOutput::open(
            OpenInfo {
                format: VideoFormat::Rgba as i32,
                width: 4,
                height: 4,
                cache_size: 1,
                range: 0,
                colorspace: 0,
            },
            33_333_333,
            Box::new(TestHost(Arc::clone(&state))),
        )
        .unwrap();
        state
            .output
            .store(std::ptr::from_ref(&output).cast_mut(), Ordering::Release);
        let conversion = RawScale {
            format: VideoFormat::Rgba as i32,
            width: 2,
            height: 4,
            range: 0,
            colorspace: 0,
        };
        assert!(!output.connect(Some(conversion), 1, 1, 0));
        assert!(output.disconnect(1, 0));
        assert!(!output.active(), "duplicate input survived disconnect");
        output.stop();
    }
    #[test]
    fn self_disconnect_still_delivers_following_input() {
        let state = Arc::new(State {
            output: AtomicPtr::new(std::ptr::null_mut()),
            reenter_creation: AtomicBool::new(false),
            self_remove: AtomicBool::new(true),
            replace_on_scale: AtomicBool::new(false),
            reconnects_left: AtomicUsize::new(0),
            hit: Mutex::new(Vec::new()),
            lock: Mutex::new(0),
            cv: Condvar::new(),
        });
        let output = VideoOutput::open(
            OpenInfo {
                format: VideoFormat::Rgba as i32,
                width: 4,
                height: 4,
                cache_size: 1,
                range: 0,
                colorspace: 0,
            },
            33_333_333,
            Box::new(TestHost(Arc::clone(&state))),
        )
        .unwrap();
        state
            .output
            .store(std::ptr::from_ref(&output).cast_mut(), Ordering::Release);
        assert!(output.connect(None, 1, 1, 0));
        assert!(output.connect(None, 1, 2, 0));
        assert!(output.lock_frame(1, 1_000).is_some());
        output.unlock_frame();
        let count = state.lock.lock().unwrap();
        let (count, _) = state
            .cv
            .wait_timeout_while(count, Duration::from_secs(2), |n| *n < 2)
            .unwrap();
        let delivered = *count;
        drop(count);
        output.stop();
        assert_eq!(delivered, 2, "self removal skipped the next input");
        assert_eq!(*state.hit.lock().unwrap(), vec![1, 2]);
    }
    #[test]
    fn self_reconnect_waits_for_the_next_frame() {
        let state = Arc::new(State {
            output: AtomicPtr::new(std::ptr::null_mut()),
            reenter_creation: AtomicBool::new(false),
            self_remove: AtomicBool::new(true),
            replace_on_scale: AtomicBool::new(false),
            reconnects_left: AtomicUsize::new(3),
            hit: Mutex::new(Vec::new()),
            lock: Mutex::new(0),
            cv: Condvar::new(),
        });
        let output = VideoOutput::open(
            OpenInfo {
                format: VideoFormat::Rgba as i32,
                width: 4,
                height: 4,
                cache_size: 1,
                range: 0,
                colorspace: 0,
            },
            33_333_333,
            Box::new(TestHost(Arc::clone(&state))),
        )
        .unwrap();
        state
            .output
            .store(std::ptr::from_ref(&output).cast_mut(), Ordering::Release);
        assert!(output.connect(None, 1, 1, 0));
        assert!(output.connect(None, 1, 2, 0));
        assert!(output.lock_frame(1, 1_000).is_some());
        output.unlock_frame();
        let count = state.lock.lock().unwrap();
        let (count, _) = state
            .cv
            .wait_timeout_while(count, Duration::from_secs(2), |n| *n < 2)
            .unwrap();
        let delivered = *count;
        drop(count);
        output.stop();
        assert_eq!(
            delivered, 2,
            "reconnection changed the frame delivery count"
        );
        assert_eq!(*state.hit.lock().unwrap(), vec![1, 2]);
    }

    #[test]
    fn replaced_input_does_not_receive_old_scaler_buffers() {
        let state = Arc::new(State {
            output: AtomicPtr::new(std::ptr::null_mut()),
            reenter_creation: AtomicBool::new(false),
            self_remove: AtomicBool::new(false),
            reconnects_left: AtomicUsize::new(0),
            replace_on_scale: AtomicBool::new(true),
            hit: Mutex::new(Vec::new()),
            lock: Mutex::new(0),
            cv: Condvar::new(),
        });
        let output = VideoOutput::open(
            OpenInfo {
                format: VideoFormat::Rgba as i32,
                width: 4,
                height: 4,
                cache_size: 2,
                range: 0,
                colorspace: 0,
            },
            33_333_333,
            Box::new(TestHost(Arc::clone(&state))),
        )
        .unwrap();
        state
            .output
            .store(std::ptr::from_ref(&output).cast_mut(), Ordering::Release);
        let conversion = RawScale {
            format: VideoFormat::Rgba as i32,
            width: 2,
            height: 4,
            range: 0,
            colorspace: 0,
        };
        assert!(output.connect(Some(conversion), 1, 1, 0));
        assert!(output.lock_frame(1, 1_000).is_some());
        output.unlock_frame();
        let count = state.lock.lock().unwrap();
        let (count, _) = state
            .cv
            .wait_timeout_while(count, Duration::from_secs(2), |n| *n < 1)
            .unwrap();
        let delivered = *count;
        drop(count);
        if delivered != 1 {
            output.stop();
        }
        assert_eq!(delivered, 1, "other subscriber lost the first frame");
        assert!(output.lock_frame(1, 2_000).is_some());
        output.unlock_frame();
        let count = state.lock.lock().unwrap();
        let (count, _) = state
            .cv
            .wait_timeout_while(count, Duration::from_secs(2), |n| *n < 3)
            .unwrap();
        let delivered = *count;
        drop(count);
        output.stop();
        assert_eq!(delivered, 3, "replacement missed the next frame");
        assert_eq!(*state.hit.lock().unwrap(), vec![2, 1, 2]);
        let mut guard = output.shared.inputs.lock();
        guard.with_mut(|state| {
            let replacement = state
                .inputs
                .iter()
                .find(|input| input.callback == 1)
                .unwrap();
            assert!(replacement.converter.is_none());
            assert!(replacement.buffers.iter().all(Option::is_none));
            assert!(state.converters.is_empty());
        });
    }

    struct ZeroAllocScaler;

    impl Scaler for ZeroAllocScaler {
        fn scale(&mut self, src: &FrameView, dst: &mut VideoFrame) -> bool {
            let _ = std::hint::black_box((src.timestamp, dst.linesize(0)));
            true
        }
    }

    struct AllocTrackState {
        frames_done: Mutex<usize>,
        cv: Condvar,
        deliveries: AtomicUsize,
        cur_frame_start_allocs: AtomicUsize,
        cur_frame_start_bytes: AtomicUsize,
        total_frame_allocs: AtomicUsize,
        total_frame_bytes: AtomicUsize,
        first_frame_allocs: AtomicUsize,
        first_frame_bytes: AtomicUsize,
        first_recorded: AtomicBool,
    }

    impl AllocTrackState {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                frames_done: Mutex::new(0),
                cv: Condvar::new(),
                deliveries: AtomicUsize::new(0),
                cur_frame_start_allocs: AtomicUsize::new(0),
                cur_frame_start_bytes: AtomicUsize::new(0),
                total_frame_allocs: AtomicUsize::new(0),
                total_frame_bytes: AtomicUsize::new(0),
                first_frame_allocs: AtomicUsize::new(0),
                first_frame_bytes: AtomicUsize::new(0),
                first_recorded: AtomicBool::new(false),
            })
        }

        fn wait_frames(&self, target: usize) {
            let guard = self.frames_done.lock().unwrap();
            let (guard, timeout) = self
                .cv
                .wait_timeout_while(guard, Duration::from_secs(5), |n| *n < target)
                .unwrap();
            assert!(
                !timeout.timed_out(),
                "timed out waiting for {target} frames (got {})",
                *guard
            );
        }
    }

    struct AllocTrackHost(Arc<AllocTrackState>);

    impl VideoHost for AllocTrackHost {
        fn thread_start(&self) {}
        fn profile_begin(&self) {
            let (allocs, bytes) = crate::tests::video::alloc_count::current_thread_stats();
            self.0
                .cur_frame_start_allocs
                .store(allocs, Ordering::Relaxed);
            self.0.cur_frame_start_bytes.store(bytes, Ordering::Relaxed);
        }
        fn profile_end(&self) {
            let (allocs, bytes) = crate::tests::video::alloc_count::current_thread_stats();
            let da = allocs - self.0.cur_frame_start_allocs.load(Ordering::Relaxed);
            let db = bytes - self.0.cur_frame_start_bytes.load(Ordering::Relaxed);
            if !self.0.first_recorded.swap(true, Ordering::Relaxed) {
                self.0.first_frame_allocs.store(da, Ordering::Relaxed);
                self.0.first_frame_bytes.store(db, Ordering::Relaxed);
            }
            self.0.total_frame_allocs.fetch_add(da, Ordering::Relaxed);
            self.0.total_frame_bytes.fetch_add(db, Ordering::Relaxed);
            let mut n = self.0.frames_done.lock().unwrap();
            *n += 1;
            self.0.cv.notify_all();
        }
        fn reenable(&self) {}
        fn deliver(&self, _callback: usize, _param: usize, frame: &FrameView) {
            let _ = std::hint::black_box(frame.timestamp);
            self.0.deliveries.fetch_add(1, Ordering::Relaxed);
        }
        fn warn_scale_failed(&self) {}
        fn scaler_error(&self, _bad_conversion: bool) {}
        fn log_skipped(&self, _skipped: i64, _total: i64) {}
        fn create_scaler(
            &self,
            _dst: &RawScale,
            _src: &RawScale,
        ) -> Result<Box<dyn Scaler>, ScalerFail> {
            Ok(Box::new(ZeroAllocScaler))
        }
    }

    fn run_zero_alloc_case(num_outputs: usize, scaled: bool, frames: usize) {
        let state = AllocTrackState::new();
        let output = VideoOutput::open(
            OpenInfo {
                format: VideoFormat::Rgba as i32,
                width: 4,
                height: 4,
                cache_size: 2,
                range: 0,
                colorspace: 0,
            },
            33_333_333,
            Box::new(AllocTrackHost(Arc::clone(&state))),
        )
        .expect("open");
        let conv = if scaled {
            Some(RawScale {
                format: VideoFormat::Rgba as i32,
                width: 2,
                height: 4,
                range: 0,
                colorspace: 0,
            })
        } else {
            None
        };
        for i in 1..=num_outputs {
            assert!(output.connect(conv, 1, i, 0));
        }
        for f in 1..=frames {
            assert!(output.lock_frame(1, f as u64 * 1_000).is_some());
            output.unlock_frame();
            state.wait_frames(f);
        }
        output.stop();
        assert_eq!(
            state.deliveries.load(Ordering::Relaxed),
            num_outputs * frames
        );
        let total_allocs = state.total_frame_allocs.load(Ordering::Relaxed);
        let total_bytes = state.total_frame_bytes.load(Ordering::Relaxed);
        assert_eq!(
            (total_allocs, total_bytes),
            (0, 0),
            "expected 0 heap allocs on video thread for scaled={scaled}, outputs={num_outputs}, frames={frames}; got {total_allocs} allocs ({total_bytes} bytes), first frame {} allocs ({} bytes)",
            state.first_frame_allocs.load(Ordering::Relaxed),
            state.first_frame_bytes.load(Ordering::Relaxed),
        );
    }

    #[test]
    fn zero_alloc_video_thread_direct_1_4_8_outputs() {
        for n in [1, 4, 8] {
            run_zero_alloc_case(n, false, 5);
        }
        // Also verify dynamic output growth (1 -> 4 -> 8) on one output never allocates on video thread.
        let state = AllocTrackState::new();
        let output = VideoOutput::open(
            OpenInfo {
                format: VideoFormat::Rgba as i32,
                width: 4,
                height: 4,
                cache_size: 2,
                range: 0,
                colorspace: 0,
            },
            33_333_333,
            Box::new(AllocTrackHost(Arc::clone(&state))),
        )
        .expect("open");
        let mut frame_no = 0usize;
        for target in [1usize, 4, 8] {
            let start = if target == 1 {
                1
            } else if target == 4 {
                2
            } else {
                5
            };
            for i in start..=target {
                assert!(output.connect(None, 1, i, 0));
            }
            for _ in 0..3 {
                frame_no += 1;
                assert!(output.lock_frame(1, frame_no as u64 * 1_000).is_some());
                output.unlock_frame();
                state.wait_frames(frame_no);
            }
        }
        output.stop();
        assert_eq!(
            (
                state.total_frame_allocs.load(Ordering::Relaxed),
                state.total_frame_bytes.load(Ordering::Relaxed),
            ),
            (0, 0),
            "dynamic growth 1->4->8 direct outputs allocated on video thread"
        );
    }

    #[test]
    fn zero_alloc_video_thread_scaled_1_4_8_outputs() {
        for n in [1, 4, 8] {
            run_zero_alloc_case(n, true, 5);
        }
    }

    #[test]
    fn reconnect_direct_input_with_capacity_does_not_allocate() {
        let state = AllocTrackState::new();
        let output = VideoOutput::open(
            OpenInfo {
                format: VideoFormat::Rgba as i32,
                width: 4,
                height: 4,
                cache_size: 1,
                range: 0,
                colorspace: 0,
            },
            33_333_333,
            Box::new(AllocTrackHost(Arc::clone(&state))),
        )
        .expect("open");
        assert!(output.connect(None, 1, 1, 0));
        let (allocs, bytes) = crate::tests::video::alloc_count::alloc_stats_during(|| {
            assert!(output.disconnect(1, 0));
            assert!(output.connect(None, 1, 1, 0));
        });
        output.stop();
        assert_eq!(
            (allocs, bytes),
            (0, 0),
            "reconnecting a direct input with existing Vec capacity should not allocate (e.g. Arc<()>)"
        );
    }

    type ReentryAction = Box<dyn FnMut(&VideoOutput, usize, bool) + Send>;

    struct ReentryScript {
        output: AtomicPtr<VideoOutput>,
        hit: Mutex<Vec<usize>>,
        frames_done: Mutex<usize>,
        cv: Condvar,
        action: Mutex<ReentryAction>,
    }

    struct ScriptHost(Arc<ReentryScript>);

    struct ScriptScaler {
        script: Arc<ReentryScript>,
        id: usize,
    }

    impl Scaler for ScriptScaler {
        fn scale(&mut self, _src: &FrameView, dst: &mut VideoFrame) -> bool {
            let ptr = self.script.output.load(Ordering::Acquire);
            assert!(!ptr.is_null());
            // SAFETY: output lives until stop() joins the video thread.
            let output = unsafe { &*ptr };
            (self.script.action.lock().unwrap())(output, self.id, true);
            let _ = dst.linesize(0);
            true
        }
    }

    impl VideoHost for ScriptHost {
        fn thread_start(&self) {}
        fn profile_begin(&self) {}
        fn profile_end(&self) {
            let mut n = self.0.frames_done.lock().unwrap();
            *n += 1;
            self.0.cv.notify_all();
        }
        fn reenable(&self) {}
        fn deliver(&self, callback: usize, _param: usize, _frame: &FrameView) {
            self.0.hit.lock().unwrap().push(callback);
            let ptr = self.0.output.load(Ordering::Acquire);
            assert!(!ptr.is_null());
            // SAFETY: output lives until stop() joins the video thread.
            let output = unsafe { &*ptr };
            (self.0.action.lock().unwrap())(output, callback, false);
        }
        fn warn_scale_failed(&self) {}
        fn scaler_error(&self, _bad_conversion: bool) {}
        fn log_skipped(&self, _skipped: i64, _total: i64) {}
        fn create_scaler(
            &self,
            dst: &RawScale,
            _src: &RawScale,
        ) -> Result<Box<dyn Scaler>, ScalerFail> {
            // Encode subscriber id in dst.width for scripted scaler actions.
            Ok(Box::new(ScriptScaler {
                script: Arc::clone(&self.0),
                id: dst.width as usize,
            }))
        }
    }

    fn wait_script_frames(script: &ReentryScript, target: usize) {
        let guard = script.frames_done.lock().unwrap();
        let (guard, timeout) = script
            .cv
            .wait_timeout_while(guard, Duration::from_secs(5), |n| *n < target)
            .unwrap();
        assert!(
            !timeout.timed_out(),
            "timed out waiting for {target} frames (got {})",
            *guard
        );
    }

    #[test]
    fn self_disconnect_during_direct_callback_delivers_remaining_multi_output() {
        let mut fired = false;
        let script = Arc::new(ReentryScript {
            output: AtomicPtr::new(std::ptr::null_mut()),
            hit: Mutex::new(Vec::new()),
            frames_done: Mutex::new(0),
            cv: Condvar::new(),
            action: Mutex::new(Box::new(move |output, cb, is_scale| {
                if !is_scale && cb == 2 && !fired {
                    fired = true;
                    assert!(output.disconnect(2, 0));
                }
            })),
        });
        let output = VideoOutput::open(
            OpenInfo {
                format: VideoFormat::Rgba as i32,
                width: 8,
                height: 4,
                cache_size: 2,
                range: 0,
                colorspace: 0,
            },
            33_333_333,
            Box::new(ScriptHost(Arc::clone(&script))),
        )
        .unwrap();
        script
            .output
            .store(std::ptr::from_ref(&output).cast_mut(), Ordering::Release);
        for id in 1..=4 {
            assert!(output.connect(None, 1, id, 0));
        }
        assert!(output.lock_frame(1, 1_000).is_some());
        output.unlock_frame();
        wait_script_frames(&script, 1);
        assert_eq!(*script.hit.lock().unwrap(), vec![1, 2, 3, 4]);

        script.hit.lock().unwrap().clear();
        assert!(output.lock_frame(1, 2_000).is_some());
        output.unlock_frame();
        wait_script_frames(&script, 2);
        output.stop();
        assert_eq!(*script.hit.lock().unwrap(), vec![1, 3, 4]);
    }

    #[test]
    fn reconnect_same_callback_param_deferred_to_next_frame_multi_output() {
        let mut fired = false;
        let script = Arc::new(ReentryScript {
            output: AtomicPtr::new(std::ptr::null_mut()),
            hit: Mutex::new(Vec::new()),
            frames_done: Mutex::new(0),
            cv: Condvar::new(),
            action: Mutex::new(Box::new(move |output, cb, is_scale| {
                if !is_scale && cb == 2 && !fired {
                    fired = true;
                    // Reconnect self (2) and already-visited (1).
                    assert!(output.disconnect(2, 0));
                    assert!(output.connect(None, 1, 2, 0));
                    assert!(output.disconnect(1, 0));
                    assert!(output.connect(None, 1, 1, 0));
                }
            })),
        });
        let output = VideoOutput::open(
            OpenInfo {
                format: VideoFormat::Rgba as i32,
                width: 8,
                height: 4,
                cache_size: 2,
                range: 0,
                colorspace: 0,
            },
            33_333_333,
            Box::new(ScriptHost(Arc::clone(&script))),
        )
        .unwrap();
        script
            .output
            .store(std::ptr::from_ref(&output).cast_mut(), Ordering::Release);
        for id in 1..=4 {
            assert!(output.connect(None, 1, id, 0));
        }
        assert!(output.lock_frame(1, 1_000).is_some());
        output.unlock_frame();
        wait_script_frames(&script, 1);
        assert_eq!(*script.hit.lock().unwrap(), vec![1, 2, 3, 4]);

        script.hit.lock().unwrap().clear();
        assert!(output.lock_frame(1, 2_000).is_some());
        output.unlock_frame();
        wait_script_frames(&script, 2);
        output.stop();
        assert_eq!(*script.hit.lock().unwrap(), vec![3, 4, 2, 1]);
    }

    #[test]
    fn connect_new_subscriber_during_callback_receives_current_frame() {
        let mut fired = false;
        let script = Arc::new(ReentryScript {
            output: AtomicPtr::new(std::ptr::null_mut()),
            hit: Mutex::new(Vec::new()),
            frames_done: Mutex::new(0),
            cv: Condvar::new(),
            action: Mutex::new(Box::new(move |output, cb, is_scale| {
                if !is_scale && cb == 1 && !fired {
                    fired = true;
                    assert!(output.connect(None, 1, 99, 0));
                }
            })),
        });
        let output = VideoOutput::open(
            OpenInfo {
                format: VideoFormat::Rgba as i32,
                width: 8,
                height: 4,
                cache_size: 2,
                range: 0,
                colorspace: 0,
            },
            33_333_333,
            Box::new(ScriptHost(Arc::clone(&script))),
        )
        .unwrap();
        script
            .output
            .store(std::ptr::from_ref(&output).cast_mut(), Ordering::Release);
        assert!(output.connect(None, 1, 1, 0));
        assert!(output.connect(None, 1, 2, 0));
        assert!(output.lock_frame(1, 1_000).is_some());
        output.unlock_frame();
        wait_script_frames(&script, 1);
        output.stop();
        assert_eq!(*script.hit.lock().unwrap(), vec![1, 2, 99]);
    }

    #[test]
    fn disconnect_self_during_scaled_checkout_drops_cleanly_and_delivers_rest() {
        let mut fired = false;
        let script = Arc::new(ReentryScript {
            output: AtomicPtr::new(std::ptr::null_mut()),
            hit: Mutex::new(Vec::new()),
            frames_done: Mutex::new(0),
            cv: Condvar::new(),
            action: Mutex::new(Box::new(move |output, id, is_scale| {
                if is_scale && id == 1 && !fired {
                    fired = true;
                    assert!(output.disconnect(1, 0));
                }
            })),
        });
        let output = VideoOutput::open(
            OpenInfo {
                format: VideoFormat::Rgba as i32,
                width: 8,
                height: 4,
                cache_size: 2,
                range: 0,
                colorspace: 0,
            },
            33_333_333,
            Box::new(ScriptHost(Arc::clone(&script))),
        )
        .unwrap();
        script
            .output
            .store(std::ptr::from_ref(&output).cast_mut(), Ordering::Release);
        for id in 1u32..=3 {
            let conv = RawScale {
                format: VideoFormat::Rgba as i32,
                width: id,
                height: 4,
                range: 0,
                colorspace: 0,
            };
            assert!(output.connect(Some(conv), 1, id as usize, 0));
        }
        assert!(output.lock_frame(1, 1_000).is_some());
        output.unlock_frame();
        wait_script_frames(&script, 1);
        output.stop();
        assert_eq!(*script.hit.lock().unwrap(), vec![2, 3]);
    }

    #[test]
    fn disconnect_earlier_during_scaled_checkout_restores_shifted_input() {
        // During output 2's scale(), disconnect earlier output 1 so output 2's
        // Vec index shifts from 1 -> 0 while its scaler and buffer are checked out.
        let mut fired = false;
        let script = Arc::new(ReentryScript {
            output: AtomicPtr::new(std::ptr::null_mut()),
            hit: Mutex::new(Vec::new()),
            frames_done: Mutex::new(0),
            cv: Condvar::new(),
            action: Mutex::new(Box::new(move |output, id, is_scale| {
                if is_scale && id == 2 && !fired {
                    fired = true;
                    assert!(output.disconnect(1, 0));
                }
            })),
        });
        let output = VideoOutput::open(
            OpenInfo {
                format: VideoFormat::Rgba as i32,
                width: 8,
                height: 4,
                cache_size: 2,
                range: 0,
                colorspace: 0,
            },
            33_333_333,
            Box::new(ScriptHost(Arc::clone(&script))),
        )
        .unwrap();
        script
            .output
            .store(std::ptr::from_ref(&output).cast_mut(), Ordering::Release);
        for id in 1u32..=3 {
            let conv = RawScale {
                format: VideoFormat::Rgba as i32,
                width: id,
                height: 4,
                range: 0,
                colorspace: 0,
            };
            assert!(output.connect(Some(conv), 1, id as usize, 0));
        }
        assert!(output.lock_frame(1, 1_000).is_some());
        output.unlock_frame();
        wait_script_frames(&script, 1);
        assert_eq!(*script.hit.lock().unwrap(), vec![1, 2, 3]);

        // Second frame confirms output 2 got its scaler & buffers back cleanly.
        script.hit.lock().unwrap().clear();
        assert!(output.lock_frame(1, 2_000).is_some());
        output.unlock_frame();
        wait_script_frames(&script, 2);
        output.stop();
        assert_eq!(*script.hit.lock().unwrap(), vec![2, 3]);
    }

    #[test]
    fn frame_gen_and_input_id_wraparound_deliver_all_outputs() {
        let script = Arc::new(ReentryScript {
            output: AtomicPtr::new(std::ptr::null_mut()),
            hit: Mutex::new(Vec::new()),
            frames_done: Mutex::new(0),
            cv: Condvar::new(),
            action: Mutex::new(Box::new(|_, _, _| {})),
        });
        let output = VideoOutput::open(
            OpenInfo {
                format: VideoFormat::Rgba as i32,
                width: 4,
                height: 4,
                cache_size: 2,
                range: 0,
                colorspace: 0,
            },
            33_333_333,
            Box::new(ScriptHost(Arc::clone(&script))),
        )
        .unwrap();
        output.stop();
        script
            .output
            .store(std::ptr::from_ref(&output).cast_mut(), Ordering::Release);

        // Force `next_id` wraparound across u64::MAX -> 1 (skipping 0).
        {
            let mut guard = output.shared.inputs.lock();
            guard.with_mut(|state| {
                state.next_id = u64::MAX;
            });
        }
        assert!(output.connect(None, 1, 10, 0));
        assert!(output.connect(None, 1, 20, 0));
        {
            let mut guard = output.shared.inputs.lock();
            guard.with_mut(|state| {
                assert_eq!(state.inputs[0].id, u64::MAX);
                assert_eq!(state.inputs[1].id, 1);
                // Seed frame_gen at u64::MAX and tag one input with 1 (the post-wrap
                // generation) and one with u64::MAX to prove wrap clears stale tags.
                state.frame_gen = u64::MAX;
                state.inputs[0].last_visited_gen = 1;
                state.inputs[1].last_visited_gen = u64::MAX;
            });
        }

        // Drive two frames directly through `cur_frame`.
        {
            let mut data = output.shared.data.lock().unwrap();
            data.available = 0;
            data.first_added = 0;
            data.last_added = 0;
            data.slots[0].timestamp = 1_000;
            data.slots[0].count = 2;
            data.slots[0].skipped = 0;
        }
        assert!(!super::cur_frame(&output.shared, 33_333_333));
        assert_eq!(*script.hit.lock().unwrap(), vec![10, 20]);
        {
            let mut guard = output.shared.inputs.lock();
            guard.with_mut(|state| {
                assert_eq!(state.frame_gen, 1);
                assert_eq!(state.inputs[0].last_visited_gen, 1);
                assert_eq!(state.inputs[1].last_visited_gen, 1);
            });
        }

        script.hit.lock().unwrap().clear();
        assert!(super::cur_frame(&output.shared, 33_333_333));
        assert_eq!(*script.hit.lock().unwrap(), vec![10, 20]);
        {
            let mut guard = output.shared.inputs.lock();
            guard.with_mut(|state| {
                assert_eq!(state.frame_gen, 2);
            });
        }
    }

    struct BenchHost;

    impl VideoHost for BenchHost {
        fn thread_start(&self) {}
        fn profile_begin(&self) {}
        fn profile_end(&self) {}
        fn reenable(&self) {}
        fn deliver(&self, callback: usize, param: usize, frame: &FrameView) {
            std::hint::black_box((callback, param, frame.timestamp, frame.data[0]));
        }
        fn warn_scale_failed(&self) {}
        fn scaler_error(&self, _bad_conversion: bool) {}
        fn log_skipped(&self, _skipped: i64, _total: i64) {}
        fn create_scaler(
            &self,
            _dst: &RawScale,
            _src: &RawScale,
        ) -> Result<Box<dyn Scaler>, ScalerFail> {
            Ok(Box::new(ZeroAllocScaler))
        }
    }

    fn bench_cur_frame_case(scaled: bool, num_outputs: usize) {
        use std::time::Instant;

        const WARMUP: usize = 5_000;
        const ITERS: usize = 50_000;
        const TRIALS: usize = 7;

        let output = VideoOutput::open(
            OpenInfo {
                format: VideoFormat::Rgba as i32,
                width: 16,
                height: 16,
                cache_size: 1,
                range: 0,
                colorspace: 0,
            },
            16_666_667,
            Box::new(BenchHost),
        )
        .unwrap();
        // Stop the background video thread so we drive `cur_frame` directly on this pinned CPU.
        output.stop();

        let conv = if scaled {
            Some(RawScale {
                format: VideoFormat::Rgba as i32,
                width: 8,
                height: 8,
                range: 0,
                colorspace: 0,
            })
        } else {
            None
        };
        for i in 1..=num_outputs {
            assert!(output.connect(conv, 1, i, 0));
        }

        // Populate slot 0 with a huge repeat count so every `cur_frame()` runs the full hot path.
        let total_calls = (1 + WARMUP + ITERS * TRIALS + 16) as i32;
        {
            let mut data = output.shared.data.lock().unwrap();
            data.available = 0;
            data.first_added = 0;
            data.last_added = 0;
            data.slots[0].timestamp = 1_000;
            data.slots[0].count = total_calls;
            data.slots[0].skipped = 0;
        }

        let (f1_allocs, f1_bytes) = crate::tests::video::alloc_count::alloc_stats_during(|| {
            let _ = super::cur_frame(&output.shared, 16_666_667);
        });
        for _ in 0..WARMUP {
            let _ = super::cur_frame(&output.shared, 16_666_667);
        }
        let (steady_allocs, steady_bytes) =
            crate::tests::video::alloc_count::alloc_stats_during(|| {
                for _ in 0..ITERS {
                    let _ = super::cur_frame(&output.shared, 16_666_667);
                }
            });

        let mut ns_per_frame = Vec::with_capacity(TRIALS);
        for _ in 0..TRIALS {
            let t0 = Instant::now();
            for _ in 0..ITERS {
                let _ = super::cur_frame(&output.shared, 16_666_667);
            }
            ns_per_frame.push(t0.elapsed().as_nanos() as f64 / ITERS as f64);
        }
        ns_per_frame.sort_by(f64::total_cmp);
        let median = ns_per_frame[TRIALS / 2];

        let mode = if scaled { "scaled" } else { "direct" };
        eprintln!(
            "{mode:<10} {num_outputs:>7} {f1_allocs:>12} {f1_bytes:>12} {steady_allocs:>14} {steady_bytes:>14} {median:>12.2}",
        );
    }

    #[test]
    #[ignore = "manual microbenchmark; run with --release -- --ignored --nocapture"]
    fn bench_cur_frame_throughput() {
        eprintln!(
            "{:<10} {:>7} {:>12} {:>12} {:>14} {:>14} {:>12}",
            "mode",
            "outputs",
            "f1_allocs",
            "f1_bytes",
            "steady_alloc",
            "steady_bytes",
            "median_ns/f"
        );
        for scaled in [false, true] {
            for num_outputs in [1usize, 4, 8, 16] {
                bench_cur_frame_case(scaled, num_outputs);
            }
        }
    }
}

/// Inputs that ask for the same conversion share its result (#6563).
#[cfg(test)]
#[allow(unsafe_code)] // reads the delivered frame, and reenters through the output pointer
mod shared_conversion_tests {
    use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::Duration;

    use super::{FrameView, OpenInfo, RawScale, Scaler, ScalerFail, VideoHost, VideoOutput};
    use crate::video_frame::VideoFrame;
    use crate::video_io::VideoFormat;

    #[derive(Default)]
    struct State {
        output: AtomicPtr<VideoOutput>,
        /// Live scalers, all scalers ever created, and `scale` calls.
        live: AtomicUsize,
        created: AtomicUsize,
        scales: AtomicUsize,
        warnings: AtomicUsize,
        fail: AtomicBool,
        /// The input that disconnects itself in its callback. 0 is none.
        leaver: AtomicUsize,
        /// Every input writes into its frame after reading it.
        writes: AtomicBool,
        /// The input that connects input 9 with the same conversion in its
        /// callback. 0 is none.
        inviter: AtomicUsize,
        /// `(param, first byte of the frame)` in delivery order.
        got: Mutex<Vec<(usize, u8)>>,
        frames: Mutex<usize>,
        cv: Condvar,
    }

    struct Host(Arc<State>);

    struct Stamp(Arc<State>);

    impl Scaler for Stamp {
        /// Writes the source timestamp, so a delivery shows its frame.
        fn scale(&mut self, src: &FrameView, dst: &mut VideoFrame) -> bool {
            self.0.scales.fetch_add(1, Ordering::SeqCst);
            dst.plane_mut(0).expect("plane")[0] = src.timestamp as u8;
            !self.0.fail.load(Ordering::SeqCst)
        }
    }

    impl Drop for Stamp {
        fn drop(&mut self) {
            self.0.live.fetch_sub(1, Ordering::SeqCst);
        }
    }

    impl VideoHost for Host {
        fn thread_start(&self) {}
        fn profile_begin(&self) {}
        fn profile_end(&self) {
            *self.0.frames.lock().unwrap() += 1;
            self.0.cv.notify_all();
        }
        fn reenable(&self) {}
        fn deliver(&self, callback: usize, param: usize, frame: &FrameView) {
            if self
                .0
                .leaver
                .compare_exchange(param, 0, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                let ptr = self.0.output.load(Ordering::Acquire);
                // SAFETY: the output outlives its video thread, which runs this.
                assert!(unsafe { &*ptr }.disconnect(callback, param));
                self.0.got.lock().unwrap().push((param, 0));
                return;
            }
            // SAFETY: a delivered frame has a readable first plane.
            let byte = unsafe { *frame.data[0] };
            self.0.got.lock().unwrap().push((param, byte));
            if self.0.writes.load(Ordering::SeqCst) {
                // SAFETY: the C callback gets a mutable frame.
                unsafe { *frame.data[0] = 0xee };
            }
            if self
                .0
                .inviter
                .compare_exchange(param, 0, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                let ptr = self.0.output.load(Ordering::Acquire);
                // SAFETY: the output outlives its video thread, which runs this.
                assert!(unsafe { &*ptr }.connect(size(4), 1, callback, 9));
            }
        }
        fn warn_scale_failed(&self) {
            self.0.warnings.fetch_add(1, Ordering::SeqCst);
        }
        fn scaler_error(&self, _bad_conversion: bool) {}
        fn log_skipped(&self, _skipped: i64, _total: i64) {}
        fn create_scaler(
            &self,
            _dst: &RawScale,
            _src: &RawScale,
        ) -> Result<Box<dyn Scaler>, ScalerFail> {
            self.0.live.fetch_add(1, Ordering::SeqCst);
            self.0.created.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(Stamp(Arc::clone(&self.0))))
        }
    }

    fn open() -> (Arc<State>, Box<VideoOutput>) {
        let state = Arc::new(State::default());
        let output = VideoOutput::open(
            OpenInfo {
                format: VideoFormat::Rgba as i32,
                width: 8,
                height: 8,
                cache_size: 2,
                range: 0,
                colorspace: 0,
            },
            33_333_333,
            Box::new(Host(Arc::clone(&state))),
        )
        .expect("open");
        let output = Box::new(output);
        state
            .output
            .store(std::ptr::from_ref(&*output).cast_mut(), Ordering::Release);
        (state, output)
    }

    fn size(width: u32) -> Option<RawScale> {
        Some(RawScale {
            format: VideoFormat::Rgba as i32,
            width,
            height: 4,
            range: 0,
            colorspace: 0,
        })
    }

    /// Sends one frame and returns who got it.
    fn frame(state: &State, output: &VideoOutput, timestamp: u64) -> Vec<(usize, u8)> {
        let before = *state.frames.lock().unwrap();
        assert!(output.lock_frame(1, timestamp).is_some());
        output.unlock_frame();
        let frames = state.frames.lock().unwrap();
        let (frames, wait) = state
            .cv
            .wait_timeout_while(frames, Duration::from_secs(5), |n| *n == before)
            .unwrap();
        drop(frames);
        assert!(!wait.timed_out(), "the video thread did not run the frame");
        std::mem::take(&mut *state.got.lock().unwrap())
    }

    #[test]
    fn equal_conversions_run_once_per_frame() {
        let (state, output) = open();
        for param in 1..=4 {
            assert!(output.connect(size(4), 1, 7, param));
        }
        for t in 1..=5u8 {
            let want: Vec<_> = (1..=4).map(|param| (param, t)).collect();
            assert_eq!(frame(&state, &output, u64::from(t)), want);
        }
        output.stop();
        assert_eq!(
            (
                state.created.load(Ordering::SeqCst),
                state.scales.load(Ordering::SeqCst)
            ),
            (1, 5),
            "(scalers, conversions) for 4 equal inputs and 5 frames"
        );
    }

    #[test]
    fn different_conversions_stay_separate() {
        let (state, output) = open();
        let base = size(4).unwrap();
        let others = [
            RawScale { width: 6, ..base },
            RawScale { height: 6, ..base },
            RawScale {
                format: VideoFormat::Bgra as i32,
                ..base
            },
            RawScale { range: 2, ..base },
            RawScale {
                colorspace: 1,
                ..base
            },
        ];
        assert!(output.connect(Some(base), 1, 7, 1));
        for (i, other) in others.into_iter().enumerate() {
            assert!(output.connect(Some(other), 1, 7, i + 2));
        }
        assert_eq!(frame(&state, &output, 9).len(), 6);
        output.stop();
        assert_eq!(state.created.load(Ordering::SeqCst), 6);
        assert_eq!(state.scales.load(Ordering::SeqCst), 6);
    }

    #[test]
    fn a_divided_input_shares_the_frames_it_takes() {
        let (state, output) = open();
        assert!(output.connect(size(4), 2, 7, 1));
        assert!(output.connect(size(4), 1, 7, 2));
        assert_eq!(frame(&state, &output, 1), [(1, 1), (2, 1)]);
        assert_eq!(frame(&state, &output, 2), [(2, 2)]);
        assert_eq!(frame(&state, &output, 3), [(1, 3), (2, 3)]);
        output.stop();
        assert_eq!(state.scales.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn a_callback_that_writes_does_not_change_the_other_frames() {
        let (state, output) = open();
        state.writes.store(true, Ordering::SeqCst);
        assert!(output.connect(size(4), 1, 7, 1));
        assert!(output.connect(size(4), 2, 7, 2));
        assert!(output.connect(size(4), 1, 7, 3));
        for t in 1..=8u8 {
            let mut want = vec![(1, t), (2, t), (3, t)];
            want.retain(|(param, _)| *param != 2 || t % 2 == 1);
            assert_eq!(frame(&state, &output, u64::from(t)), want);
        }
        assert_eq!(state.scales.load(Ordering::SeqCst), 8);
        // The last input to take a frame wrote into it. One that connects in
        // that callback still gets this frame.
        state.inviter.store(3, Ordering::SeqCst);
        assert_eq!(frame(&state, &output, 9), [(1, 9), (2, 9), (3, 9), (9, 9)]);
        assert_eq!(frame(&state, &output, 10), [(1, 10), (3, 10), (9, 10)]);
        output.stop();
    }

    #[test]
    fn the_last_input_frees_the_scaler() {
        let (state, output) = open();
        assert!(output.connect(size(4), 1, 7, 1));
        assert!(output.connect(size(4), 1, 7, 2));
        // Input 1 converts the frame and leaves in its callback. Input 2
        // still gets that frame and the next one.
        state.leaver.store(1, Ordering::SeqCst);
        assert_eq!(frame(&state, &output, 1), [(1, 0), (2, 1)]);
        assert_eq!(frame(&state, &output, 2), [(2, 2)]);
        assert_eq!(state.live.load(Ordering::SeqCst), 1);
        assert_eq!(state.scales.load(Ordering::SeqCst), 2);
        assert!(output.disconnect(7, 2));
        assert_eq!(state.live.load(Ordering::SeqCst), 0);
        // A later input starts with a scaler of its own.
        assert!(output.connect(size(4), 1, 7, 3));
        assert_eq!(frame(&state, &output, 3), [(3, 3)]);
        output.stop();
        assert_eq!(state.created.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_failed_conversion_warns_for_each_input() {
        let (state, output) = open();
        assert!(output.connect(size(4), 1, 7, 1));
        assert!(output.connect(size(4), 1, 7, 2));
        state.fail.store(true, Ordering::SeqCst);
        assert_eq!(frame(&state, &output, 1), []);
        assert_eq!(state.warnings.load(Ordering::SeqCst), 2);
        assert_eq!(state.scales.load(Ordering::SeqCst), 1);
        state.fail.store(false, Ordering::SeqCst);
        assert_eq!(frame(&state, &output, 2), [(1, 2), (2, 2)]);
        output.stop();
    }
}
