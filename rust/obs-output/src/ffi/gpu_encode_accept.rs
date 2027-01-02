//! `obs_gpu_encode_accept()` (hidden, #7706) of `libobs/obs-gpu-encode-accept.c.h`
//! over the private adapters of `libobs/obs-gpu-encode-accept-fields.c.h`, which keep
//! the failed flag, the paired references, the pause check, the divisor counter, the
//! group reconfigure and the settings update in C. The group, the pairing and start
//! times, and the timebase and divisor go through their owners ([`EncoderGroup`],
//! [`EncoderTiming`] and [`EncoderTimebase`]). The decisions are the safe core's
//! ([`crate::gpu_encode_accept::accept`]).
use crate::gpu_encode_accept::{GpuEncodeAccept, Paired, accept};
use core::ffi::c_void;
use core::ptr::NonNull;
use obs_core::ffi::encoder_group::{EncoderGroup, group_of};
use obs_core::ffi::encoder_timebase::EncoderTimebase;
use obs_core::ffi::encoder_timing::{EncoderTiming, PairedTiming};

/// `struct obs_encoder_packet_timebase` of `obs-encoder-packet-ts.h`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PacketTimebase {
    /// `num`.
    pub num: i32,
    /// `den`.
    pub den: i32,
}

unsafe extern "C" {
    fn obs_gpu_encode_accept_failed(encoder: *const c_void) -> bool;
    fn obs_gpu_encode_accept_paired_get(paired: *mut c_void) -> *mut c_void;
    fn obs_gpu_encode_accept_paired_release(paired: *mut c_void);
    fn obs_gpu_encode_accept_pause_check(encoder: *mut c_void, timestamp: u64) -> bool;
    fn obs_gpu_encode_accept_counter(encoder: *const c_void) -> u32;
    fn obs_gpu_encode_accept_set_counter(encoder: *mut c_void, counter: u32);
    fn obs_gpu_encode_accept_group_reconfigure(encoder: *mut c_void);
    fn obs_gpu_encode_accept_reconfigure_requested(encoder: *const c_void) -> bool;
    fn obs_gpu_encode_accept_clear_reconfigure(encoder: *mut c_void);
    fn obs_gpu_encode_accept_update(encoder: *mut c_void);
}

struct Live {
    encoder: NonNull<c_void>,
    /// The paired encoder `paired_get` took a strong reference to.
    paired: Option<NonNull<c_void>>,
}

impl Live {
    /// The encoder's pairing and start times.
    #[inline]
    fn timing(&self) -> EncoderTiming {
        // SAFETY: the live encoder of the impl below, on its encode thread.
        unsafe { EncoderTiming::of(self.encoder) }
    }

    /// The encoder's timebase and frame rate divisor.
    #[inline]
    fn timebase(&self) -> EncoderTimebase {
        // SAFETY: as in `timing`.
        unsafe { EncoderTimebase::of(self.encoder) }
    }

    fn group(&self) -> Option<NonNull<c_void>> {
        // SAFETY: as in `timing`.
        unsafe { group_of(self.encoder) }
    }
}

// SAFETY (every method below): the export's contract: a live, started texture encoder
// on its GPU encode thread, which holds a strong reference to it, for the whole call.
impl GpuEncodeAccept for Live {
    fn failed(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_gpu_encode_accept_failed(self.encoder.as_ptr()) }
    }
    fn has_group(&mut self) -> bool {
        self.group().is_some()
    }
    fn start_ts(&mut self) -> u64 {
        self.timing().start_ts()
    }
    fn group_start_timestamp(&mut self) -> u64 {
        // SAFETY: see the impl; the group outlives the guard, which ends here.
        self.group().map_or(0, |group| {
            unsafe { EncoderGroup::lock(group) }.start_timestamp()
        })
    }
    fn first_received(&mut self) -> bool {
        self.timing().first_received()
    }
    fn paired_count(&mut self) -> usize {
        self.timing().paired_count()
    }
    fn paired_get(&mut self, index: usize) -> Paired {
        // SAFETY: see the impl; the list does not change while the encoder is
        // connected, so its weak references are live.
        self.paired = self.timing().paired(index).and_then(|weak| {
            NonNull::new(unsafe { obs_gpu_encode_accept_paired_get(weak.as_ptr()) })
        });
        self.paired.map_or(Paired::Gone, |_| Paired::Alive)
    }
    fn paired_first_raw_ts(&mut self) -> Option<u64> {
        // SAFETY: the strong reference `paired_get` took.
        self.paired
            .and_then(|paired| unsafe { PairedTiming::of(paired) }.first_raw_ts())
    }
    fn paired_release(&mut self) {
        if let Some(paired) = self.paired.take() {
            // SAFETY: the strong reference `paired_get` took, released once.
            unsafe { obs_gpu_encode_accept_paired_release(paired.as_ptr()) };
        }
    }
    fn pause_check(&mut self, timestamp: u64) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_gpu_encode_accept_pause_check(self.encoder.as_ptr(), timestamp) }
    }
    fn counter(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_gpu_encode_accept_counter(self.encoder.as_ptr()) }
    }
    fn set_counter(&mut self, counter: u32) {
        // SAFETY: see the impl.
        unsafe { obs_gpu_encode_accept_set_counter(self.encoder.as_ptr(), counter) }
    }
    fn frame_rate_divisor(&mut self) -> u32 {
        self.timebase().divisor()
    }
    fn group_reconfigure(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_gpu_encode_accept_group_reconfigure(self.encoder.as_ptr()) }
    }
    fn reconfigure_requested(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_gpu_encode_accept_reconfigure_requested(self.encoder.as_ptr()) }
    }
    fn clear_reconfigure_requested(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_gpu_encode_accept_clear_reconfigure(self.encoder.as_ptr()) }
    }
    fn update(&mut self) {
        // SAFETY: see the impl; the plugin's update on its encode thread.
        unsafe { obs_gpu_encode_accept_update(self.encoder.as_ptr()) }
    }
    fn set_start_ts(&mut self, start_ts: u64) {
        self.timing().set_start_ts(start_ts);
    }
    fn mark_start_ts_set(&mut self) {
        self.timing().mark_start_ts_set();
    }
    fn timebase_num(&mut self) -> u32 {
        self.timebase().num()
    }
    fn timebase_den(&mut self) -> u32 {
        self.timebase().den()
    }
}

/// Whether `encoder` takes the frame stamped `timestamp`; then `packet_timebase` gets
/// the timebase of its packet, else nothing is written.
///
/// # Safety
/// `encoder` is a live, started texture encoder, called on its mix's GPU encode thread,
/// which holds a strong reference to it. `packet_timebase` is writable. The plugin's
/// update does not unwind.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_accept(
    encoder: *mut c_void,
    timestamp: u64,
    packet_timebase: *mut PacketTimebase,
) -> bool {
    let Some(encoder) = NonNull::new(encoder) else {
        return false;
    };
    let mut live = Live {
        encoder,
        paired: None,
    };
    let Some(timebase) = accept(&mut live, timestamp) else {
        return false;
    };
    let timebase = PacketTimebase {
        num: timebase.num,
        den: timebase.den,
    };
    // SAFETY: writable, by the contract.
    unsafe { packet_timebase.write(timebase) };
    true
}
