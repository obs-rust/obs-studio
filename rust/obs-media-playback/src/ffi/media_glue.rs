//! `mp_glue_next_packet()`, `mp_glue_check_scaling()`,
//! `mp_glue_measure_duration()` and `mp_glue_interrupt()` of
//! `media-playback/media-glue.h`, which `media.c.h` calls in the hybrid
//! build; see [`crate::media_glue`].
//!
//! # Safety
//!
//! `host` points to a `struct mp_packet_host`, `struct mp_scale_host`,
//! `struct mp_measure_host` or `struct mp_interrupt_host` whose function
//! pointers are all set, valid for the whole call, and each is safe to call
//! with its `opaque` on the calling thread for as long as the call runs:
//! `media.c.h` builds the table on the stack of the thread that calls.

use core::ffi::c_void;

use crate::frame_format::ScaleSrc;
use crate::media_glue::{
    InterruptHost, MeasureFacts, MeasureHost, MeasurePacket, PacketHost, PacketRead, PacketStreams,
    ScaleFacts, ScaleHost, check_scaling, interrupt, measure_duration, next_packet,
};

/// `struct mp_packet_host`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MpPacketHost {
    pub opaque: *mut c_void,
    pub pool_take: unsafe extern "C" fn(*mut c_void) -> bool,
    pub alloc: unsafe extern "C" fn(*mut c_void),
    pub read: unsafe extern "C" fn(*mut c_void) -> i32,
    pub log_read_failed: unsafe extern "C" fn(*mut c_void, i32),
    pub pool_put: unsafe extern "C" fn(*mut c_void),
    pub streams: unsafe extern "C" fn(*mut c_void) -> PacketStreams,
    pub packet: unsafe extern "C" fn(*mut c_void) -> PacketRead,
    pub push_audio: unsafe extern "C" fn(*mut c_void),
    pub push_video: unsafe extern "C" fn(*mut c_void),
}

/// `struct mp_scale_host`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MpScaleHost {
    pub opaque: *mut c_void,
    pub facts: unsafe extern "C" fn(*mut c_void) -> ScaleFacts,
    pub free_scaler: unsafe extern "C" fn(*mut c_void),
    pub set_details: unsafe extern "C" fn(*mut c_void, i32, i32),
    pub keep_color: unsafe extern "C" fn(*mut c_void, i32, i32),
    pub get_scaler: unsafe extern "C" fn(*mut c_void) -> bool,
    pub log_no_scaler: unsafe extern "C" fn(*mut c_void),
    pub alloc_picture: unsafe extern "C" fn(*mut c_void) -> bool,
    pub log_no_picture: unsafe extern "C" fn(*mut c_void),
    pub keep_source: unsafe extern "C" fn(*mut c_void, *const ScaleSrc),
}

/// `struct mp_measure_host`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MpMeasureHost {
    pub opaque: *mut c_void,
    pub facts: unsafe extern "C" fn(*mut c_void) -> MeasureFacts,
    pub open: unsafe extern "C" fn(*mut c_void) -> bool,
    pub alloc_packet: unsafe extern "C" fn(*mut c_void) -> bool,
    pub read: unsafe extern "C" fn(*mut c_void) -> bool,
    pub packet: unsafe extern "C" fn(*mut c_void) -> MeasurePacket,
    pub frame_ticks: unsafe extern "C" fn(*mut c_void, i32) -> i64,
    pub to_us: unsafe extern "C" fn(*mut c_void, i32, i64) -> i64,
    pub unref: unsafe extern "C" fn(*mut c_void),
    pub position: unsafe extern "C" fn(*mut c_void) -> i64,
    pub close: unsafe extern "C" fn(*mut c_void),
    pub lock_measured: unsafe extern "C" fn(*mut c_void) -> i64,
    pub store_unlock: unsafe extern "C" fn(*mut c_void, i64, i64),
}

/// `struct mp_interrupt_host`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MpInterruptHost {
    pub opaque: *mut c_void,
    pub now: unsafe extern "C" fn(*mut c_void) -> u64,
    pub last_poll: unsafe extern "C" fn(*mut c_void) -> u64,
    pub interrupted: unsafe extern "C" fn(*mut c_void) -> bool,
    pub set_last_poll: unsafe extern "C" fn(*mut c_void, u64),
}

/// The C table as a [`PacketHost`].
struct CPacketHost(MpPacketHost);

// SAFETY (every method): the module's contract; each call passes the
// table's own opaque on the thread that reads a packet.
impl PacketHost for CPacketHost {
    fn pool_take(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.pool_take)(self.0.opaque) }
    }
    fn alloc(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.alloc)(self.0.opaque) }
    }
    fn read(&mut self) -> i32 {
        // SAFETY: see the impl.
        unsafe { (self.0.read)(self.0.opaque) }
    }
    fn log_read_failed(&mut self, err: i32) {
        // SAFETY: see the impl.
        unsafe { (self.0.log_read_failed)(self.0.opaque, err) }
    }
    fn pool_put(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.pool_put)(self.0.opaque) }
    }
    fn streams(&mut self) -> PacketStreams {
        // SAFETY: see the impl.
        unsafe { (self.0.streams)(self.0.opaque) }
    }
    fn packet(&mut self) -> PacketRead {
        // SAFETY: see the impl.
        unsafe { (self.0.packet)(self.0.opaque) }
    }
    fn push_audio(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.push_audio)(self.0.opaque) }
    }
    fn push_video(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.push_video)(self.0.opaque) }
    }
}

/// The C table as a [`ScaleHost`].
struct CScaleHost(MpScaleHost);

// SAFETY (every method): the module's contract; each call passes the
// table's own opaque on the thread that checks the scaler.
impl ScaleHost for CScaleHost {
    fn facts(&mut self) -> ScaleFacts {
        // SAFETY: see the impl.
        unsafe { (self.0.facts)(self.0.opaque) }
    }
    fn free_scaler(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.free_scaler)(self.0.opaque) }
    }
    fn set_details(&mut self, space: i32, range: i32) {
        // SAFETY: see the impl.
        unsafe { (self.0.set_details)(self.0.opaque, space, range) }
    }
    fn keep_color(&mut self, space: i32, range: i32) {
        // SAFETY: see the impl.
        unsafe { (self.0.keep_color)(self.0.opaque, space, range) }
    }
    fn get_scaler(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.get_scaler)(self.0.opaque) }
    }
    fn log_no_scaler(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.log_no_scaler)(self.0.opaque) }
    }
    fn alloc_picture(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.alloc_picture)(self.0.opaque) }
    }
    fn log_no_picture(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.log_no_picture)(self.0.opaque) }
    }
    fn keep_source(&mut self, src: &ScaleSrc) {
        // SAFETY: see the impl.
        unsafe { (self.0.keep_source)(self.0.opaque, core::ptr::from_ref(src)) }
    }
}

/// The C table as a [`MeasureHost`].
struct CMeasureHost(MpMeasureHost);

// SAFETY (every method): the module's contract; each call passes the
// table's own opaque on the thread that measures the duration.
impl MeasureHost for CMeasureHost {
    fn facts(&mut self) -> MeasureFacts {
        // SAFETY: see the impl.
        unsafe { (self.0.facts)(self.0.opaque) }
    }
    fn open(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.open)(self.0.opaque) }
    }
    fn alloc_packet(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.alloc_packet)(self.0.opaque) }
    }
    fn read(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.read)(self.0.opaque) }
    }
    fn packet(&mut self) -> MeasurePacket {
        // SAFETY: see the impl.
        unsafe { (self.0.packet)(self.0.opaque) }
    }
    fn frame_ticks(&mut self, index: i32) -> i64 {
        // SAFETY: see the impl.
        unsafe { (self.0.frame_ticks)(self.0.opaque, index) }
    }
    fn to_us(&mut self, index: i32, ts: i64) -> i64 {
        // SAFETY: see the impl.
        unsafe { (self.0.to_us)(self.0.opaque, index, ts) }
    }
    fn unref(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.unref)(self.0.opaque) }
    }
    fn position(&mut self) -> i64 {
        // SAFETY: see the impl.
        unsafe { (self.0.position)(self.0.opaque) }
    }
    fn close(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.close)(self.0.opaque) }
    }
    fn lock_measured(&mut self) -> i64 {
        // SAFETY: see the impl.
        unsafe { (self.0.lock_measured)(self.0.opaque) }
    }
    fn store_unlock(&mut self, duration: i64, frames: i64) {
        // SAFETY: see the impl.
        unsafe { (self.0.store_unlock)(self.0.opaque, duration, frames) }
    }
}

/// The C table as a [`InterruptHost`].
struct CInterruptHost(MpInterruptHost);

// SAFETY (every method): the module's contract; each call passes the
// table's own opaque on the thread that FFmpeg asks whether to stop.
impl InterruptHost for CInterruptHost {
    fn now(&mut self) -> u64 {
        // SAFETY: see the impl.
        unsafe { (self.0.now)(self.0.opaque) }
    }
    fn last_poll(&mut self) -> u64 {
        // SAFETY: see the impl.
        unsafe { (self.0.last_poll)(self.0.opaque) }
    }
    fn interrupted(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.interrupted)(self.0.opaque) }
    }
    fn set_last_poll(&mut self, ts: u64) {
        // SAFETY: see the impl.
        unsafe { (self.0.set_last_poll)(self.0.opaque, ts) }
    }
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_glue_next_packet(host: *const MpPacketHost) -> i32 {
    // SAFETY: the module's contract.
    let mut host = CPacketHost(unsafe { *host });
    next_packet(&mut host)
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_glue_check_scaling(host: *const MpScaleHost) -> bool {
    // SAFETY: the module's contract.
    let mut host = CScaleHost(unsafe { *host });
    check_scaling(&mut host)
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_glue_measure_duration(host: *const MpMeasureHost) {
    // SAFETY: the module's contract.
    let mut host = CMeasureHost(unsafe { *host });
    measure_duration(&mut host);
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_glue_interrupt(host: *const MpInterruptHost) -> i32 {
    // SAFETY: the module's contract.
    let mut host = CInterruptHost(unsafe { *host });
    i32::from(interrupt(&mut host))
}
