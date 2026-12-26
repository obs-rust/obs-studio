//! The playback stream of a PulseAudio monitor as an owned object (#7711).
//!
//! libpulse calls a stream's callbacks for as long as the stream lives, so a
//! [`Stream`] never goes away with one that could still reach its monitor:
//! dropping it does whatever `pulseaudio_stop_playback()` has not done yet,
//! which is to disconnect the stream, clear its write callback and release the
//! reference, each under the mainloop lock.
//!
//! The operations `pa_stream_cork()` and `pa_stream_set_buffer_attr()` return
//! are released at once: nothing waits for them, and libpulse gives the
//! caller a reference to each (#7888; the C reference does the same).

#![cfg(all(
    feature = "pulseaudio",
    any(target_os = "linux", target_os = "freebsd")
))]

use std::ffi::{CStr, c_int, c_void};
use std::ptr::{self, NonNull};

use super::libpulse::{
    PA_SEEK_RELATIVE, PA_STREAM_FAILED, PA_STREAM_READY, PA_STREAM_TERMINATED, pa_buffer_attr,
    pa_context_get_state, pa_operation, pa_operation_unref, pa_sample_spec, pa_stream,
    pa_stream_begin_write, pa_stream_cancel_write, pa_stream_cork, pa_stream_disconnect,
    pa_stream_get_buffer_attr, pa_stream_get_context, pa_stream_get_state,
    pa_stream_get_timing_info, pa_stream_is_corked, pa_stream_set_buffer_attr,
    pa_stream_set_state_callback, pa_stream_unref, pa_stream_write, pa_timeval_age,
};
use super::pulse_context::{
    pulseaudio_connect_playback, pulseaudio_lock, pulseaudio_stream_new, pulseaudio_unlock,
    pulseaudio_write_callback,
};
use super::pulse_format::pa_channel_map;
use crate::pulse_output::Timing;

/// One reference to a `pa_stream`, ours alone.
pub(super) struct Stream {
    stream: NonNull<pa_stream>,
    /// It was disconnected, or will be as soon as the server has made it.
    ended: bool,
    /// Its write callback was cleared.
    cleared: bool,
}

/// The server's buffer for one write.
#[derive(Clone, Copy)]
pub(super) struct Buffer {
    pub(super) data: *mut u8,
    pub(super) bytes: usize,
}

/// `disconnect_ready_stream()`: runs on the mainloop thread, possibly after
/// the last [`Stream`] is gone, so it takes nothing but the stream itself.
unsafe extern "C" fn disconnect_when_ready(stream: *mut pa_stream, _userdata: *mut c_void) {
    // SAFETY: libpulse keeps the stream alive for its own callback.
    unsafe {
        if pa_stream_get_state(stream) == PA_STREAM_READY {
            pa_stream_disconnect(stream);
        }
    }
}

impl Stream {
    /// `pulseaudio_stream_new()`.
    pub(super) fn new(name: &CStr, spec: &pa_sample_spec, map: &pa_channel_map) -> Option<Self> {
        // SAFETY: libpulse copies the name, the spec and the map.
        let stream = unsafe {
            pulseaudio_stream_new(
                name.as_ptr(),
                ptr::from_ref(spec).cast(),
                ptr::from_ref(map).cast(),
            )
        };
        NonNull::new(stream.cast()).map(|stream| Self {
            stream,
            ended: false,
            cleared: false,
        })
    }

    /// `pulseaudio_connect_playback()`.
    pub(super) fn connect(&self, device: Option<&CStr>, attr: &pa_buffer_attr, flags: u32) -> i32 {
        // SAFETY: a live stream; libpulse copies the device and the attributes.
        let ret = unsafe {
            pulseaudio_connect_playback(
                self.raw().cast(),
                device.map_or(ptr::null(), CStr::as_ptr),
                ptr::from_ref(attr).cast(),
                flags,
            )
        };
        // The C's cast of an `int_fast32_t`; only the sign is read.
        #[allow(clippy::unnecessary_cast, clippy::cast_possible_truncation)]
        let ret = ret as i32;
        ret
    }

    fn raw(&self) -> *mut pa_stream {
        self.stream.as_ptr()
    }

    /// `pa_stream_is_corked()`.
    pub(super) fn is_corked(&self) -> i32 {
        // SAFETY: a live stream, with the mainloop locked.
        unsafe { pa_stream_is_corked(self.raw()) }
    }

    pub(super) fn failed(&self) -> bool {
        // SAFETY: a live stream, with the mainloop locked.
        let state = unsafe { pa_stream_get_state(self.raw()) };
        state == PA_STREAM_FAILED || state == PA_STREAM_TERMINATED
    }

    pub(super) fn cork(&self, cork: bool) {
        // SAFETY: a live stream, with the mainloop locked; no callback.
        let operation =
            unsafe { pa_stream_cork(self.raw(), c_int::from(cork), None, ptr::null_mut()) };
        release(operation);
    }

    pub(super) fn set_buffer_attr(&self, attr: &pa_buffer_attr) {
        // SAFETY: a live stream, with the mainloop locked; libpulse copies the
        // attributes; no callback.
        let operation =
            unsafe { pa_stream_set_buffer_attr(self.raw(), attr, None, ptr::null_mut()) };
        release(operation);
    }

    /// `pulse_out_get_timing()`.
    pub(super) fn timing(&self) -> Option<Timing> {
        // SAFETY: a live stream, with the mainloop locked, so what libpulse
        // lends stays put for this call.
        let timing = unsafe { pa_stream_get_timing_info(self.raw()).as_ref() }?;
        let mut out = Timing {
            valid: true,
            write_index_corrupt: timing.write_index_corrupt != 0,
            read_index_corrupt: timing.read_index_corrupt != 0,
            ..Timing::default()
        };
        if out.write_index_corrupt || out.read_index_corrupt {
            return Some(out);
        }
        out.write_index = timing.write_index;
        out.read_index = timing.read_index;
        out.playing = timing.playing != 0;
        if out.playing {
            // SAFETY: the timestamp libpulse filled in.
            out.age_usec = unsafe { pa_timeval_age(&timing.timestamp) };
        }
        // SAFETY: as above.
        if let Some(attr) = unsafe { pa_stream_get_buffer_attr(self.raw()).as_ref() } {
            out.has_attr = true;
            out.attr_tlength = attr.tlength;
        }
        Some(out)
    }

    /// `pa_stream_begin_write()`, or `None` when it fails.
    pub(super) fn begin_write(&self, bytes: usize) -> Option<Buffer> {
        let mut data: *mut c_void = ptr::null_mut();
        let mut bytes = bytes;
        // SAFETY: a live stream, with the mainloop locked, and two locals.
        if unsafe { pa_stream_begin_write(self.raw(), &mut data, &mut bytes) } != 0 {
            return None;
        }
        Some(Buffer {
            data: data.cast(),
            bytes,
        })
    }

    pub(super) fn cancel_write(&self) {
        // SAFETY: a live stream with a write begun, the mainloop locked.
        unsafe { pa_stream_cancel_write(self.raw()) };
    }

    /// `pa_stream_write()` of a buffer [`Self::begin_write`] returned, `offset`
    /// bytes from the write position.
    pub(super) fn write(&self, data: *const u8, bytes: usize, offset: i64) {
        // SAFETY: libpulse's own buffer, filled up to `bytes`; no free callback.
        unsafe {
            pa_stream_write(
                self.raw(),
                data.cast(),
                bytes,
                None,
                offset,
                PA_SEEK_RELATIVE,
            )
        };
    }

    /// `pa_stream_get_context()` then `pa_context_get_state()`.
    pub(super) fn context_state(&self) -> Option<u32> {
        // SAFETY: a live stream, with the mainloop locked.
        let context = unsafe { pa_stream_get_context(self.raw()) };
        if context.is_null() {
            return None;
        }
        // SAFETY: the stream holds its context.
        u32::try_from(unsafe { pa_context_get_state(context) }).ok()
    }

    /// `pa_stream_disconnect()`: false while the server is still making it.
    pub(super) fn disconnect(&mut self) -> bool {
        // SAFETY: a live stream, with the mainloop locked.
        let done = unsafe { pa_stream_disconnect(self.raw()) } == 0;
        self.ended |= done;
        done
    }

    /// Ends the stream once the server has made it, whoever still owns it.
    pub(super) fn disconnect_when_ready(&mut self) {
        // SAFETY: a live stream, with the mainloop locked; the callback needs
        // no userdata.
        unsafe {
            pa_stream_set_state_callback(self.raw(), Some(disconnect_when_ready), ptr::null_mut())
        };
        self.ended = true;
    }

    /// `pulseaudio_write_callback(stream, NULL, NULL)`.
    pub(super) fn clear_write_callback(&mut self) {
        // SAFETY: a live stream.
        unsafe { pulseaudio_write_callback(self.raw().cast(), None, ptr::null_mut()) };
        self.cleared = true;
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // The mainloop lock is recursive, so a caller may hold it already.
        if !self.ended {
            pulseaudio_lock();
            if !self.disconnect() {
                self.disconnect_when_ready();
            }
            pulseaudio_unlock();
        }
        if !self.cleared {
            self.clear_write_callback();
        }
        // SAFETY: our one reference, released once. The monitor holds the
        // mainloop lock here, as `pulseaudio_stop_playback()` does.
        unsafe { pa_stream_unref(self.raw()) };
    }
}

/// Releases an operation nobody waits for; libpulse returns NULL on failure.
fn release(operation: *mut pa_operation) {
    if !operation.is_null() {
        // SAFETY: the caller's reference to a live operation, released once.
        unsafe { pa_operation_unref(operation) };
    }
}
