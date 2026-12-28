//! FFmpeg behind owned types.
//!
//! Every call goes through the private C adapter
//! `shared/media-playback/media-playback/decode-ffmpeg.c.h`
//! (`obs_media_decode_*`), which `shared/media-playback` compiles and links
//! with FFmpeg. Cargo tests get the same adapter over an FFmpeg stand-in from
//! the oracle crate.
//!
//! [`Packet`], [`Frame`], [`Context`] and [`Device`] each own one FFmpeg
//! object and free it when dropped. They have the layout of the C pointer and
//! `Option` makes NULL `None`, so they are the fields of `struct mp_decode`
//! themselves.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::NonNull;

use super::decode::MpDecode;
use crate::decode::{CodecKind, FrameInfo, Host, HwConfig, Rational, SideData, Status, Warning};

/// `struct obs_media_decode_stream`.
#[repr(C)]
pub struct RawStream {
    pub codec: i32,
    pub time_base: Rational,
}

/// `struct obs_media_decode_side_data`.
#[repr(C)]
pub struct RawSideData {
    pub kind: i32,
    pub has_luminance: bool,
    pub max_luminance: Rational,
    pub max_cll: u32,
}

/// `struct obs_media_decode_hw_config`.
#[repr(C)]
pub struct RawHwConfig {
    pub device: i32,
    pub format: i32,
    pub device_ctx: bool,
}

/// An opaque FFmpeg object, or the C's `mp_media_t`.
type Raw = *mut c_void;

unsafe extern "C" {
    fn obs_media_decode_at_end(media: Raw) -> bool;
    fn obs_media_decode_speed(media: Raw) -> c_int;
    fn obs_media_decode_low_latency(media: Raw) -> bool;
    fn obs_media_decode_publish_next_pts(decode: Raw, next_pts: i64);
    fn obs_media_decode_recycle(media: Raw, packet: Raw);
    fn obs_media_decode_find_stream(media: Raw, audio: bool) -> Raw;
    fn obs_media_decode_stream_info(stream: Raw, out: *mut RawStream);
    fn obs_media_decode_stream_has_alpha(stream: Raw) -> bool;
    fn obs_media_decode_side_data(stream: Raw, index: c_int, out: *mut RawSideData) -> bool;
    fn obs_media_decode_find_codec(stream: Raw) -> Raw;
    fn obs_media_decode_find_codec_by_name(name: *const c_char) -> Raw;
    fn obs_media_decode_wrapper_name(codec: Raw) -> *const c_char;
    fn obs_media_decode_hw_config(codec: Raw, index: c_int, out: *mut RawHwConfig) -> bool;
    fn obs_media_decode_device_new(device: c_int) -> Raw;
    fn obs_media_decode_device_free(device: Raw);
    fn obs_media_decode_context_new(codec: Raw) -> Raw;
    fn obs_media_decode_context_free(context: Raw);
    fn obs_media_decode_context_parameters(context: Raw, stream: Raw) -> c_int;
    fn obs_media_decode_context_copy_opaque(context: Raw);
    fn obs_media_decode_context_device(context: Raw, device: Raw, decode: Raw);
    fn obs_media_decode_context_threads(context: Raw) -> c_int;
    fn obs_media_decode_context_auto_threads(context: Raw);
    fn obs_media_decode_context_low_delay(context: Raw);
    fn obs_media_decode_context_open(context: Raw, codec: Raw) -> c_int;
    fn obs_media_decode_context_flush(context: Raw);
    fn obs_media_decode_context_time_base(context: Raw, out: *mut Rational);
    fn obs_media_decode_send(context: Raw, packet: Raw) -> c_int;
    fn obs_media_decode_receive(context: Raw, frame: Raw) -> c_int;
    fn obs_media_decode_packet_new() -> Raw;
    fn obs_media_decode_packet_free(packet: Raw);
    fn obs_media_decode_packet_unref(packet: Raw);
    fn obs_media_decode_packet_ref(to: Raw, from: Raw) -> c_int;
    fn obs_media_decode_packet_size(packet: Raw) -> c_int;
    fn obs_media_decode_packet_advance(packet: Raw, size: c_int);
    fn obs_media_decode_packet_end(packet: Raw);
    fn obs_media_decode_packet_tag_key(packet: Raw);
    fn obs_media_decode_frame_new() -> Raw;
    fn obs_media_decode_frame_free(frame: Raw);
    fn obs_media_decode_frame_unref(frame: Raw);
    fn obs_media_decode_frame_info(frame: Raw, out: *mut FrameInfo);
    fn obs_media_decode_frame_is_key(frame: Raw) -> bool;
    fn obs_media_decode_frame_of_key_packet(frame: Raw) -> bool;
    fn obs_media_decode_frame_download(to: Raw, from: Raw) -> c_int;
    fn obs_media_decode_frame_copy_props(to: Raw, from: Raw) -> c_int;
    fn obs_media_decode_rescale(value: i64, from: Rational, to: Rational) -> i64;
    fn obs_media_decode_log(what: c_int, audio: bool, error: c_int);
}

/// A type that owns the FFmpeg object behind one C pointer.
macro_rules! owned {
    ($(#[$doc:meta])* $name:ident, $free:ident) => {
        $(#[$doc])*
        #[repr(transparent)]
        #[derive(Debug)]
        pub struct $name(NonNull<c_void>);

        impl $name {
            /// Take over `raw`; `None` if it is NULL.
            ///
            /// # Safety
            ///
            /// `raw` is NULL or a valid object of this kind that nothing else
            /// frees or uses from now on.
            pub unsafe fn from_raw(raw: *mut c_void) -> Option<Self> {
                NonNull::new(raw).map(Self)
            }

            fn raw(&self) -> Raw {
                self.0.as_ptr()
            }
        }

        impl Drop for $name {
            fn drop(&mut self) {
                // SAFETY: this value owns the object, and this is its end.
                unsafe { $free(self.raw()) }
            }
        }
    };
}

owned!(
    /// An `AVPacket` and its reference to the packet's data.
    Packet,
    obs_media_decode_packet_free
);
owned!(
    /// An `AVFrame` and its references to the frame's data.
    Frame,
    obs_media_decode_frame_free
);
owned!(
    /// An `AVCodecContext`.
    Context,
    obs_media_decode_context_free
);
owned!(
    /// A reference to a hardware device context (`AVBufferRef`).
    Device,
    obs_media_decode_device_free
);

impl Packet {
    /// Give up the packet without freeing it.
    fn into_raw(self) -> Raw {
        core::mem::ManuallyDrop::new(self).raw()
    }
}

/// An `AVStream` of the media's format context, which outlives the decoder.
#[repr(transparent)]
#[derive(Debug, Clone, Copy)]
pub struct Stream(NonNull<c_void>);

/// An `AVCodec`, static in FFmpeg.
#[repr(transparent)]
#[derive(Debug, Clone, Copy)]
pub struct Codec(NonNull<c_void>);

/// One of the decoder's two frames, for the C code that shows it.
#[repr(transparent)]
#[derive(Debug, Clone, Copy)]
pub struct FrameRef(NonNull<c_void>);

/// Whether the decoder flagged the frame as a keyframe, or, with
/// `from_packet`, decoded it from a keyframe packet.
///
/// # Safety
///
/// `frame` is a valid `AVFrame`.
pub(super) unsafe fn is_keyframe(frame: *const c_void, from_packet: bool) -> bool {
    let frame = frame.cast_mut();
    // SAFETY: a valid frame, which the adapter only reads.
    unsafe {
        obs_media_decode_frame_is_key(frame)
            || (from_packet && obs_media_decode_frame_of_key_packet(frame))
    }
}

/// [`Host`] over the C adapter, for one call from C.
pub struct Ffmpeg {
    decode: *mut MpDecode,
    media: Raw,
}

impl Ffmpeg {
    /// # Safety
    ///
    /// While the value is used, `decode` is valid, `media` is NULL or the
    /// `mp_media_t` that contains it, and only the calling thread changes
    /// what the decoder uses of either. A NULL `media` is only enough for
    /// closing a decoder without packets.
    pub(super) unsafe fn new(decode: *mut MpDecode, media: *mut c_void) -> Self {
        Self { decode, media }
    }
}

fn status(result: c_int) -> Status {
    match result {
        0 => Status::Done,
        1 => Status::Again,
        2 => Status::End,
        _ => Status::Failed,
    }
}

fn check(result: c_int) -> Result<(), i32> {
    if result < 0 { Err(result) } else { Ok(()) }
}

fn stream_info(stream: Stream) -> RawStream {
    let mut out = RawStream {
        codec: 0,
        time_base: Rational { num: 0, den: 1 },
    };
    // SAFETY: a valid stream and out-pointer.
    unsafe { obs_media_decode_stream_info(stream.0.as_ptr(), &mut out) };
    out
}

// For the blocks below: an owned type is a valid FFmpeg object, borrowed for
// the call (exclusively where the adapter changes it), and a `Stream` or
// `Codec` came from the adapter. The media is valid by the contract of
// `Ffmpeg::new`.
impl Host for Ffmpeg {
    type Stream = Stream;
    type Codec = Codec;
    type FrameRef = FrameRef;
    type Context = Context;
    type Device = Device;
    type Packet = Packet;
    type Frame = Frame;

    fn at_end(&mut self) -> bool {
        // SAFETY: a valid media.
        unsafe { obs_media_decode_at_end(self.media) }
    }

    fn speed(&mut self) -> i32 {
        // SAFETY: a valid media.
        unsafe { obs_media_decode_speed(self.media) }
    }

    fn low_latency(&mut self) -> bool {
        // SAFETY: a valid media.
        unsafe { obs_media_decode_low_latency(self.media) }
    }

    fn publish_next_pts(&mut self, next_pts: i64) {
        // SAFETY: a valid decoder, whose `next_pts` no Rust reference covers.
        unsafe { obs_media_decode_publish_next_pts(self.decode.cast(), next_pts) }
    }

    fn next_pts(&mut self) -> i64 {
        // SAFETY: a valid decoder. Only this thread writes the field, so it
        // needs no lock to read it.
        unsafe { (*self.decode).next_pts }
    }

    fn recycle(&mut self, packet: Packet) {
        // SAFETY: the media owns the packet from here on.
        unsafe { obs_media_decode_recycle(self.media, packet.into_raw()) }
    }

    fn find_stream(&mut self, audio: bool) -> Option<Stream> {
        // SAFETY: a valid media with an open format context.
        NonNull::new(unsafe { obs_media_decode_find_stream(self.media, audio) }).map(Stream)
    }

    fn codec_kind(&mut self, stream: Stream) -> CodecKind {
        match stream_info(stream).codec {
            1 => CodecKind::Vp8,
            2 => CodecKind::Vp9,
            3 => CodecKind::OneThread,
            _ => CodecKind::Other,
        }
    }

    fn time_base(&mut self, stream: Stream) -> Rational {
        stream_info(stream).time_base
    }

    fn has_alpha(&mut self, stream: Stream) -> bool {
        // SAFETY: a valid stream.
        unsafe { obs_media_decode_stream_has_alpha(stream.0.as_ptr()) }
    }

    fn side_data(&mut self, stream: Stream, index: i32) -> Option<SideData> {
        let mut raw = RawSideData {
            kind: 0,
            has_luminance: false,
            max_luminance: Rational { num: 0, den: 1 },
            max_cll: 0,
        };
        // SAFETY: a valid stream and out-pointer.
        if !unsafe { obs_media_decode_side_data(stream.0.as_ptr(), index, &mut raw) } {
            return None;
        }
        Some(match raw.kind {
            1 => SideData::Mastering(raw.has_luminance.then_some(raw.max_luminance)),
            2 => SideData::LightLevel(raw.max_cll),
            _ => SideData::Other,
        })
    }

    fn find_codec(&mut self, stream: Stream) -> Option<Codec> {
        // SAFETY: a valid stream.
        NonNull::new(unsafe { obs_media_decode_find_codec(stream.0.as_ptr()) }).map(Codec)
    }

    fn find_codec_by_name(&mut self, name: &CStr) -> Option<Codec> {
        // SAFETY: a valid string.
        NonNull::new(unsafe { obs_media_decode_find_codec_by_name(name.as_ptr()) }).map(Codec)
    }

    fn is_libvpx(&mut self, codec: Codec) -> bool {
        // SAFETY: a valid codec.
        let name = unsafe { obs_media_decode_wrapper_name(codec.0.as_ptr()) };
        // SAFETY: a static string of FFmpeg, not NULL.
        !name.is_null() && unsafe { CStr::from_ptr(name) } == c"libvpx"
    }

    fn hw_config(&mut self, codec: Codec, index: i32) -> Option<HwConfig> {
        let mut raw = RawHwConfig {
            device: -1,
            format: 0,
            device_ctx: false,
        };
        // SAFETY: a valid codec and out-pointer.
        unsafe { obs_media_decode_hw_config(codec.0.as_ptr(), index, &mut raw) }.then(|| HwConfig {
            device: usize::try_from(raw.device).ok(),
            format: raw.format,
            device_ctx: raw.device_ctx,
        })
    }

    fn open_device(&mut self, priority: usize) -> Option<Device> {
        // SAFETY: the core passes an index of HW_PRIORITY, which the
        // adapter's table matches; the reference returned is new.
        unsafe { Device::from_raw(obs_media_decode_device_new(priority as c_int)) }
    }

    fn new_context(&mut self, codec: Codec) -> Option<Context> {
        // SAFETY: a valid codec; the context returned is new.
        unsafe { Context::from_raw(obs_media_decode_context_new(codec.0.as_ptr())) }
    }

    fn set_parameters(&mut self, context: &mut Context, stream: Stream) -> Result<(), i32> {
        // SAFETY: a valid context and stream.
        check(unsafe { obs_media_decode_context_parameters(context.raw(), stream.0.as_ptr()) })
    }

    fn copy_opaque(&mut self, context: &mut Context) {
        // SAFETY: a valid context.
        unsafe { obs_media_decode_context_copy_opaque(context.raw()) }
    }

    fn use_device(&mut self, context: &mut Context, device: &Device) {
        // SAFETY: a valid context and device, of which the context takes its
        // own reference. It also keeps the decoder's address and never uses
        // it, as in the C.
        unsafe { obs_media_decode_context_device(context.raw(), device.raw(), self.decode.cast()) }
    }

    fn threads(&mut self, context: &Context) -> i32 {
        // SAFETY: a valid context.
        unsafe { obs_media_decode_context_threads(context.raw()) }
    }

    fn auto_threads(&mut self, context: &mut Context) {
        // SAFETY: a valid context.
        unsafe { obs_media_decode_context_auto_threads(context.raw()) }
    }

    fn low_delay(&mut self, context: &mut Context) {
        // SAFETY: a valid context.
        unsafe { obs_media_decode_context_low_delay(context.raw()) }
    }

    fn open(&mut self, context: &mut Context, codec: Codec) -> Result<(), i32> {
        // SAFETY: a valid context, made for this codec.
        check(unsafe { obs_media_decode_context_open(context.raw(), codec.0.as_ptr()) })
    }

    fn flush(&mut self, context: &mut Context) {
        // SAFETY: an open context.
        unsafe { obs_media_decode_context_flush(context.raw()) }
    }

    fn context_time_base(&mut self, context: &Context) -> Rational {
        let mut out = Rational { num: 0, den: 1 };
        // SAFETY: a valid context and out-pointer.
        unsafe { obs_media_decode_context_time_base(context.raw(), &mut out) };
        out
    }

    fn send(&mut self, context: &mut Context, packet: &Packet) -> Status {
        // SAFETY: an open context and a valid packet.
        status(unsafe { obs_media_decode_send(context.raw(), packet.raw()) })
    }

    fn receive(&mut self, context: &mut Context, frame: &mut Frame) -> Status {
        // SAFETY: an open context and a valid frame.
        status(unsafe { obs_media_decode_receive(context.raw(), frame.raw()) })
    }

    fn new_packet(&mut self) -> Option<Packet> {
        // SAFETY: the packet returned is new.
        unsafe { Packet::from_raw(obs_media_decode_packet_new()) }
    }

    fn unref_packet(&mut self, packet: &mut Packet) {
        // SAFETY: a valid packet.
        unsafe { obs_media_decode_packet_unref(packet.raw()) }
    }

    fn share_packet(&mut self, to: &mut Packet, from: &Packet) {
        // Characterized, not endorsed: like the C, this ignores a failure
        // (out of memory), which leaves `to` empty, so the stream ends.
        // SAFETY: two valid packets; the core passes an empty `to`, whose
        // data the call would otherwise leak.
        unsafe { obs_media_decode_packet_ref(to.raw(), from.raw()) };
    }

    fn packet_size(&mut self, packet: &Packet) -> i32 {
        // SAFETY: a valid packet.
        unsafe { obs_media_decode_packet_size(packet.raw()) }
    }

    fn advance_packet(&mut self, packet: &mut Packet, size: i32) {
        // SAFETY: a valid packet; the core passes 0 or the packet's size.
        unsafe { obs_media_decode_packet_advance(packet.raw(), size) }
    }

    fn end_packet(&mut self, packet: &mut Packet) {
        // SAFETY: a valid packet without data.
        unsafe { obs_media_decode_packet_end(packet.raw()) }
    }

    fn tag_key(&mut self, packet: &mut Packet) {
        // SAFETY: a valid packet.
        unsafe { obs_media_decode_packet_tag_key(packet.raw()) }
    }

    fn new_frame(&mut self) -> Option<Frame> {
        // SAFETY: the frame returned is new.
        unsafe { Frame::from_raw(obs_media_decode_frame_new()) }
    }

    fn unref_frame(&mut self, frame: &mut Frame) {
        // SAFETY: a valid frame.
        unsafe { obs_media_decode_frame_unref(frame.raw()) }
    }

    fn frame_info(&mut self, frame: &Frame) -> FrameInfo {
        let mut out = FrameInfo {
            best_effort_timestamp: 0,
            duration: 0,
            nb_samples: 0,
            sample_rate: 0,
            format: 0,
        };
        // SAFETY: a valid frame and out-pointer.
        unsafe { obs_media_decode_frame_info(frame.raw(), &mut out) };
        out
    }

    fn frame_ref(&mut self, frame: &Frame) -> FrameRef {
        FrameRef(frame.0)
    }

    fn download(&mut self, to: &mut Frame, from: &Frame) -> Result<(), i32> {
        // SAFETY: two valid frames, `to` without data.
        let mut result = unsafe { obs_media_decode_frame_download(to.raw(), from.raw()) };
        if result == 0 {
            // SAFETY: as above, now with data.
            result = unsafe { obs_media_decode_frame_copy_props(to.raw(), from.raw()) };
        }
        if result == 0 { Ok(()) } else { Err(result) }
    }

    fn rescale(&mut self, value: i64, from: Rational, to: Rational) -> i64 {
        // SAFETY: plain values.
        unsafe { obs_media_decode_rescale(value, from, to) }
    }

    fn warn(&mut self, audio: bool, warning: Warning) {
        let (what, error) = match warning {
            Warning::NoContext => (0, 0),
            Warning::NoCodec => (1, 0),
            Warning::OpenFailed(error) => (2, error),
            Warning::NoFrame => (3, 0),
            Warning::NoHwFrame => (4, 0),
            Warning::NoPacket => (5, 0),
        };
        // SAFETY: plain values.
        unsafe { obs_media_decode_log(what, audio, error) }
    }
}
