//! The functions of `media-playback/decode.h` and `struct mp_decode`.
//!
//! The struct stays the C's: `media.c.h` reads its fields and the existing C
//! tests fill some of them in. Its owned pointers are the owned types of
//! [`ffmpeg`](super::ffmpeg), so the decoder has no second copy of its state.
//!
//! Only the media thread uses a decoder, with one exception: status queries
//! read `next_pts` from any thread, under the media's mutex. No Rust
//! reference ever covers that field.

use core::ffi::{c_int, c_void};
use core::ptr;

use super::ffmpeg::{Ffmpeg, Packet, Stream, is_keyframe};
use crate::decode::{Codec, Decoder, Output};

/// `struct mp_decode`.
#[repr(C)]
pub struct MpDecode {
    pub m: *mut c_void,
    pub stream: Option<Stream>,
    pub audio: bool,
    /// `decoder` to `frame_pts`.
    pub codec: Codec<Ffmpeg>,
    pub next_pts: i64,
    /// `in_frame` to the end.
    pub output: Output<Ffmpeg>,
}

/// `AVMEDIA_TYPE_AUDIO`.
const AUDIO: c_int = 1;

unsafe extern "C" {
    fn obs_media_decode_of(media: *mut c_void, audio: bool) -> *mut c_void;
}

/// Run `call` on the decoder behind `decode`.
///
/// # Safety
///
/// `decode` points to a `struct mp_decode` that is cleared or that only this
/// module and the C's documented uses have changed. `m` is the media that
/// contains it (NULL is enough for a cleared one), and no other thread uses
/// the decoder during the call, except to read `next_pts` under the media's
/// mutex.
unsafe fn with<T>(decode: *mut MpDecode, call: impl FnOnce(&mut Decoder<'_, Ffmpeg>) -> T) -> T {
    // SAFETY: the caller's contract. The references cover every field but `m`
    // and `next_pts`, which the host reads and the adapter writes through the
    // raw pointers.
    unsafe {
        let mut host = Ffmpeg::new(decode, (*decode).m);
        call(&mut Decoder {
            host: &mut host,
            audio: (*decode).audio,
            stream: &mut (*decode).stream,
            codec: &mut (*decode).codec,
            output: &mut (*decode).output,
        })
    }
}

/// Open the decoder of the media's best stream of `kind`. False if there is
/// none or it cannot be decoded; [`mp_decode_free`] releases it either way.
///
/// # Safety
///
/// `media` is a valid `mp_media_t` with an open format context, which
/// outlives the decoder, and its decoder for `kind` is not in use: whatever
/// it holds is overwritten, not freed. Only the calling thread uses the
/// decoder.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_decode_init(media: *mut c_void, kind: c_int, hw: bool) -> bool {
    let audio = kind == AUDIO;
    // SAFETY: a valid media, of which this is a field. It may hold anything,
    // so nothing is dropped; all zeros are a valid `MpDecode`.
    let decode = unsafe {
        let decode = obs_media_decode_of(media, audio).cast::<MpDecode>();
        ptr::write_bytes(decode, 0, 1);
        (*decode).m = media;
        (*decode).audio = audio;
        decode
    };
    // SAFETY: cleared above, and the caller's contract.
    unsafe { with(decode, |decoder| decoder.open(hw)) }
}

/// Close the decoder and clear it. Closing a cleared decoder does nothing.
///
/// # Safety
///
/// `decode` is cleared or from [`mp_decode_init`], whose contract still
/// holds, and nothing uses its frames any more.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_decode_free(decode: *mut MpDecode) {
    // SAFETY: the caller's contract. `close` leaves nothing owned, so
    // clearing the struct loses nothing.
    unsafe {
        with(decode, |decoder| decoder.close());
        ptr::write_bytes(decode, 0, 1);
    }
}

/// Give every packet that is not decoded yet back to the media.
///
/// # Safety
///
/// As for [`mp_decode_next`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_decode_clear_packets(decode: *mut MpDecode) {
    // SAFETY: the caller's contract.
    unsafe { with(decode, |decoder| decoder.clear_packets()) }
}

/// Queue a packet.
///
/// # Safety
///
/// As for [`mp_decode_next`], and `packet` is a valid `AVPacket` with data
/// that belongs to the decoder from now on. It goes back to the media through
/// `mp_media_free_packet`, or is freed with the decoder. NULL is ignored.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_decode_push_packet(decode: *mut MpDecode, packet: *mut c_void) {
    // SAFETY: the caller's contract hands the packet over.
    unsafe {
        if let Some(packet) = Packet::from_raw(packet) {
            with(decode, |decoder| decoder.push(packet));
        }
    }
}

/// Decode the next frame, if the queued packets hold one. Always true, as in
/// the C: `frame_ready` and `eof` tell the result.
///
/// # Safety
///
/// `decode` is from an [`mp_decode_init`] that returned true and is not freed,
/// only the calling thread uses it, and nothing uses the frame of the call
/// before.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_decode_next(decode: *mut MpDecode) -> bool {
    // SAFETY: the caller's contract.
    unsafe { with(decode, |decoder| decoder.decode_next()) };
    true
}

/// Whether a decoded frame is a keyframe: flagged by the decoder, or, for a
/// decoder that does not flag them, decoded from a keyframe packet.
///
/// # Safety
///
/// `decode` is a valid decoder that no other thread changes, and `frame` a
/// valid `AVFrame`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_decode_is_keyframe(
    decode: *const MpDecode,
    frame: *const c_void,
) -> bool {
    // SAFETY: the caller's contract.
    unsafe { is_keyframe(frame, (*decode).output.key_from_packet) }
}

/// Start again at another position: drop the packets and the codec's frames.
///
/// # Safety
///
/// As for [`mp_decode_next`]; an open codec context is all it needs of the
/// decoder.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_decode_flush(decode: *mut MpDecode) {
    // SAFETY: the caller's contract.
    unsafe { with(decode, |decoder| decoder.flush()) }
}
