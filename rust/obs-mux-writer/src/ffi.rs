//! The C ABI of `plugins/obs-ffmpeg/mux-writer.h`, which `obs-ffmpeg-mux.c.h`
//! calls in the hybrid build. The header says which thread makes each call and
//! why no two of them overlap.

use core::ffi::{c_int, c_void};
use core::mem::MaybeUninit;

use crate::packet::{Kind, Packet, Times};
use crate::replay::{self, Limits, ReplayBuffer};

/// `struct encoder_packet` of `libobs/obs-encoder.h`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct EncoderPacket {
    pub data: *mut u8,
    pub size: usize,
    pub pts: i64,
    pub dts: i64,
    pub timebase_num: i32,
    pub timebase_den: i32,
    /// `enum obs_encoder_type`
    pub kind: c_int,
    pub keyframe: bool,
    pub dts_usec: i64,
    pub sys_dts_usec: i64,
    pub priority: c_int,
    pub drop_priority: c_int,
    pub track_idx: usize,
    /// `obs_encoder_t *`
    pub encoder: *mut c_void,
}

const OBS_ENCODER_VIDEO: c_int = 1;

unsafe extern "C" {
    fn obs_encoder_packet_ref(dst: *mut EncoderPacket, src: *mut EncoderPacket);
    fn obs_encoder_packet_release(packet: *mut EncoderPacket);
}

/// A packet that owns one of its references.
#[repr(transparent)]
pub struct Reference(EncoderPacket);

impl Reference {
    /// # Safety
    ///
    /// `packet` is a valid packet whose data libobs counts, or NULL data.
    unsafe fn new(packet: *mut EncoderPacket) -> Self {
        let mut reference = MaybeUninit::uninit();
        // SAFETY: the caller's contract. libobs writes the whole packet.
        unsafe {
            obs_encoder_packet_ref(reference.as_mut_ptr(), packet);
            Self(reference.assume_init())
        }
    }
}

impl Clone for Reference {
    fn clone(&self) -> Self {
        // SAFETY: a live reference. libobs only reads the source.
        unsafe { Self::new((&raw const self.0).cast_mut()) }
    }
}

impl Drop for Reference {
    fn drop(&mut self) {
        // SAFETY: this reference is ours, and it ends here.
        unsafe { obs_encoder_packet_release(&raw mut self.0) };
    }
}

impl Packet for Reference {
    fn kind(&self) -> Kind {
        if self.0.kind == OBS_ENCODER_VIDEO {
            Kind::Video {
                keyframe: self.0.keyframe,
            }
        } else {
            Kind::Audio {
                track: self.0.track_idx,
            }
        }
    }
    fn size(&self) -> usize {
        self.0.size
    }
    fn timebase_den(&self) -> i32 {
        self.0.timebase_den
    }
    fn times(&self) -> Times {
        Times {
            pts: self.0.pts,
            dts: self.0.dts,
            dts_usec: self.0.dts_usec,
        }
    }
    fn set_times(&mut self, times: Times) {
        self.0.pts = times.pts;
        self.0.dts = times.dts;
        self.0.dts_usec = times.dts_usec;
    }
}

/// `obs_mux_replay_t`
pub type Replay = ReplayBuffer<Reference>;

#[unsafe(no_mangle)]
pub extern "C" fn obs_mux_replay_create() -> *mut Replay {
    Box::into_raw(Box::new(Replay::new(Limits::default())))
}

/// # Safety
///
/// `replay` is NULL or from [`obs_mux_replay_create`], and this is its last
/// use.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_mux_replay_destroy(replay: *mut Replay) {
    if !replay.is_null() {
        // SAFETY: the caller's contract.
        drop(unsafe { Box::from_raw(replay) });
    }
}

/// # Safety
///
/// `replay` is from [`obs_mux_replay_create`], and no other call uses it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_mux_replay_start(replay: *mut Replay, max_size: i64, max_time: i64) {
    let limits = Limits {
        size: max_size,
        time: max_time,
    };
    // SAFETY: the caller's contract.
    unsafe { *replay = Replay::new(limits) };
}

/// # Safety
///
/// As [`obs_mux_replay_start`], and `packet` is a valid packet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_mux_replay_push(replay: *mut Replay, packet: *mut EncoderPacket) {
    // SAFETY: the caller's contract.
    unsafe { (*replay).push(Reference::new(packet)) };
}

/// # Safety
///
/// `replay` is from [`obs_mux_replay_create`], and no other call changes it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_mux_replay_count(replay: *const Replay) -> usize {
    // SAFETY: the caller's contract.
    unsafe { (*replay).packets().len() }
}

/// # Safety
///
/// As [`obs_mux_replay_count`], and `out` has room for `capacity` packets. The
/// caller gets the references.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_mux_replay_snapshot(
    replay: *const Replay,
    out: *mut Reference,
    capacity: usize,
) -> usize {
    // SAFETY: the caller's contract.
    let packets = unsafe { (*replay).snapshot() }.take(capacity);
    let count = packets.len();
    for (index, packet) in packets.enumerate() {
        // SAFETY: `index` is below `capacity`. What was there has no reference.
        unsafe { out.add(index).write(packet) };
    }
    count
}

/// # Safety
///
/// As [`obs_mux_replay_start`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_mux_replay_clear(replay: *mut Replay) {
    // SAFETY: the caller's contract.
    unsafe { *replay = Replay::new(Limits::default()) };
}

/// # Safety
///
/// `packets` is NULL or points to `num` valid packets that nothing else uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_mux_replay_sort(packets: *mut Reference, num: usize) {
    if !packets.is_null() {
        // SAFETY: the caller's contract. Sorting only moves the packets.
        replay::sort(unsafe { core::slice::from_raw_parts_mut(packets, num) });
    }
}
