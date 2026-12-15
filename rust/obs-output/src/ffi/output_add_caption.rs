//! `add_caption()` (hidden, #6938) over the real private C steps: the
//! packet's codec, priority and payload, the caption track and its queue,
//! the two debug lines, libcaption's SEI and CEA-708 frames, the AV1
//! metadata OBU and the new refcounted packet, each behind a private adapter
//! of the live `libobs/obs-output-add-caption-fields.c.h`. libobs reaches it
//! as `obs_output_add_caption()`, through that file's forwarder, which
//! `obs_output_interleave_add_caption()` calls. The order and the caption
//! bytes are the safe core's ([`crate::output_add_caption`]).
use crate::output_add_caption::{AddCaptionFields, add_caption};
use core::ffi::{CStr, c_char, c_void};

/// `struct obs_output`, opaque here.
type Output = c_void;
/// `struct encoder_packet`, opaque here.
type Packet = c_void;

/// `sei_t *`, owned by the C adapter.
#[derive(Clone, Copy)]
pub struct Sei(*mut c_void);
/// `cea708_t *`, owned by the C adapter.
#[derive(Clone, Copy)]
pub struct Cea708(*mut c_void);

unsafe extern "C" {
    fn obs_output_add_caption_hevc_enabled() -> bool;
    fn obs_output_add_caption_codec(out: *const Packet) -> *const c_char;
    fn obs_output_add_caption_priority(out: *const Packet) -> i32;
    fn obs_output_add_caption_has_track(output: *mut Output, out: *const Packet) -> bool;
    fn obs_output_add_caption_log_no_track(out: *const Packet);
    fn obs_output_add_caption_packet_data(out: *const Packet, size: *mut usize) -> *const u8;
    fn obs_output_add_caption_log_no_start_code();
    fn obs_output_add_caption_sei_new() -> *mut c_void;
    fn obs_output_add_caption_sei_free(sei: *mut c_void);
    fn obs_output_add_caption_cc_pending(output: *mut Output, out: *const Packet) -> bool;
    fn obs_output_add_caption_pop_cc(output: *mut Output, out: *const Packet, triplet: *mut u8);
    fn obs_output_add_caption_cea708_new() -> *mut c_void;
    fn obs_output_add_caption_cea708_add(cea708: *mut c_void, cc_type: u8, cc_data: u16);
    fn obs_output_add_caption_sei_append_cea708(sei: *mut c_void, cea708: *mut c_void);
    fn obs_output_add_caption_text_pending(output: *mut Output, out: *const Packet) -> bool;
    fn obs_output_add_caption_sei_from_text(
        output: *mut Output,
        out: *const Packet,
        sei: *mut c_void,
    );
    fn obs_output_add_caption_pop_text(output: *mut Output, out: *const Packet);
    fn obs_output_add_caption_sei_render(sei: *mut c_void, size: *mut usize) -> *mut u8;
    fn obs_output_add_caption_av1_obu(sei: *mut c_void, obu_size: *mut usize) -> *mut u8;
    fn obs_output_add_caption_replace_packet(
        out: *mut Packet,
        caption: *const u8,
        caption_size: usize,
    );
    fn obs_output_add_caption_bfree(ptr: *mut c_void);
}

/// The caller's output and packet, live and non-NULL.
struct Live {
    output: *mut Output,
    out: *mut Packet,
}

/// A copy of `size` bytes at `data`, the buffer then freed with `bfree()`.
///
/// # Safety
/// `data` is NULL or a `bmalloc()` buffer holding at least `size` bytes.
unsafe fn take_buffer(data: *mut u8, size: usize) -> Vec<u8> {
    if data.is_null() {
        return Vec::new();
    }
    // SAFETY: the caller's contract.
    let bytes = unsafe { core::slice::from_raw_parts(data, size) }.to_vec();
    // SAFETY: the caller's contract; freed once.
    unsafe { obs_output_add_caption_bfree(data.cast()) };
    bytes
}

// SAFETY (every method): `obs_output_interleave_add_caption()`, the only
// caller, passes a live output and packet and holds the packet's track's
// caption mutex through the call; the core asks for the queue only after
// `has_track()`; the SEI and frame handles are the adapter's own, passed
// back unchanged and freed once.
impl AddCaptionFields for Live {
    type Sei = Sei;
    type Cea708 = Cea708;
    fn hevc_enabled(&mut self) -> bool {
        // SAFETY: no arguments.
        unsafe { obs_output_add_caption_hevc_enabled() }
    }
    fn codec(&mut self) -> &[u8] {
        // SAFETY: see the impl; the packet's encoder is live.
        let codec = unsafe { obs_output_add_caption_codec(self.out) };
        if codec.is_null() {
            return &[];
        }
        // SAFETY: a NUL-terminated codec name that lives as long as the
        // encoder, which outlives this call.
        unsafe { CStr::from_ptr(codec) }.to_bytes()
    }
    fn priority(&mut self) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_output_add_caption_priority(self.out) }
    }
    fn has_track(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_add_caption_has_track(self.output, self.out) }
    }
    fn log_no_track(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_add_caption_log_no_track(self.out) }
    }
    fn packet_data(&mut self) -> &[u8] {
        let mut size = 0usize;
        // SAFETY: see the impl.
        let data = unsafe { obs_output_add_caption_packet_data(self.out, &raw mut size) };
        if data.is_null() || size == 0 {
            return &[];
        }
        // SAFETY: the packet's payload holds `size` bytes, unchanged until
        // `replace_packet()`.
        unsafe { core::slice::from_raw_parts(data, size) }
    }
    fn log_no_start_code(&mut self) {
        // SAFETY: no arguments.
        unsafe { obs_output_add_caption_log_no_start_code() }
    }
    fn sei_new(&mut self) -> Sei {
        // SAFETY: no arguments.
        Sei(unsafe { obs_output_add_caption_sei_new() })
    }
    fn cc_pending(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_add_caption_cc_pending(self.output, self.out) }
    }
    fn cea708_new(&mut self) -> Cea708 {
        // SAFETY: no arguments.
        Cea708(unsafe { obs_output_add_caption_cea708_new() })
    }
    fn pop_cc(&mut self) -> [u8; 3] {
        let mut triplet = [0u8; 3];
        // SAFETY: see the impl; three bytes to write, called only while
        // `cc_pending()`.
        unsafe { obs_output_add_caption_pop_cc(self.output, self.out, triplet.as_mut_ptr()) };
        triplet
    }
    fn cea708_add(&mut self, cea708: Cea708, cc_type: u8, cc_data: u16) {
        // SAFETY: see the impl.
        unsafe { obs_output_add_caption_cea708_add(cea708.0, cc_type, cc_data) }
    }
    fn sei_append_cea708(&mut self, sei: Sei, cea708: Cea708) {
        // SAFETY: see the impl; the frame is freed here and not used again.
        unsafe { obs_output_add_caption_sei_append_cea708(sei.0, cea708.0) }
    }
    fn text_pending(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_add_caption_text_pending(self.output, self.out) }
    }
    fn sei_from_text(&mut self, sei: Sei) {
        // SAFETY: see the impl; called only while `text_pending()`.
        unsafe { obs_output_add_caption_sei_from_text(self.output, self.out, sei.0) }
    }
    fn pop_text(&mut self) {
        // SAFETY: see the impl; called only while `text_pending()`.
        unsafe { obs_output_add_caption_pop_text(self.output, self.out) }
    }
    fn sei_render(&mut self, sei: Sei) -> Vec<u8> {
        let mut size = 0usize;
        // SAFETY: see the impl.
        let data = unsafe { obs_output_add_caption_sei_render(sei.0, &raw mut size) };
        // SAFETY: a bmalloc'd buffer of `size` written bytes.
        unsafe { take_buffer(data, size) }
    }
    fn av1_obu(&mut self, sei: Sei) -> Vec<u8> {
        let mut size = 0usize;
        // SAFETY: see the impl.
        let data = unsafe { obs_output_add_caption_av1_obu(sei.0, &raw mut size) };
        // SAFETY: NULL or a bmalloc'd buffer of `size` bytes.
        unsafe { take_buffer(data, size) }
    }
    fn replace_packet(&mut self, caption: &[u8]) {
        // SAFETY: see the impl; `caption` is valid for its length.
        unsafe { obs_output_add_caption_replace_packet(self.out, caption.as_ptr(), caption.len()) }
    }
    fn sei_free(&mut self, sei: Sei) {
        // SAFETY: see the impl; freed once, not used again.
        unsafe { obs_output_add_caption_sei_free(sei.0) }
    }
}

/// `static bool add_caption(struct obs_output *output, struct encoder_packet
/// *out)`.
///
/// # Safety
/// As for the C function: `output` is a live output and `out` a live video
/// packet of one of its encoders, with that track's caption mutex held.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_add_caption(output: *mut Output, out: *mut Packet) -> bool {
    add_caption(&mut Live { output, out })
}
