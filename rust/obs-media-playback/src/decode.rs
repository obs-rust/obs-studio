//! The decoder of one stream (`shared/media-playback/media-playback/decode.c.h`).
//!
//! [`Decoder`] makes every decision of the original in its order: which codec
//! and hardware device to open, which packet to feed, when the stream ended,
//! and the time stamps of each frame. FFmpeg is behind [`Host`], whose
//! associated types own what they stand for: a packet, frame, codec context or
//! device is freed exactly once, when its owner is dropped or handed on.

use core::ffi::CStr;

use crate::queue::Queue;

/// `AVRational`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rational {
    pub num: i32,
    pub den: i32,
}

/// `AV_NOPTS_VALUE`.
pub const NO_PTS: i64 = i64::MIN;

/// The hardware devices to try, best first. [`Host::open_device`] and
/// [`HwConfig::device`] take an index into it (`obs_media_decode_hw_types`).
pub const HW_PRIORITY: [&str; 7] = [
    "cuda",
    "d3d11va",
    "dxva2",
    "vaapi",
    "vdpau",
    "qsv",
    "videotoolbox",
];

/// What the decoder needs to know of a codec id (`OBS_MEDIA_DECODE_CODEC_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecKind {
    Other,
    Vp8,
    Vp9,
    /// A codec that keeps FFmpeg's default of one thread: PNG, TIFF,
    /// JPEG 2000, MPEG-4 part 2 and WebP.
    OneThread,
}

/// One entry of a stream's side data, as far as it gives a peak luminance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideData {
    Other,
    /// The mastering display's peak, if it has one.
    Mastering(Option<Rational>),
    /// `MaxCLL` of the content light level.
    LightLevel(u32),
}

/// `AVCodecHWConfig`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HwConfig {
    /// Index into [`HW_PRIORITY`]; `None` for a type that is not tried.
    pub device: Option<usize>,
    /// `AVPixelFormat` of the frames.
    pub format: i32,
    /// `AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX`.
    pub device_ctx: bool,
}

/// The fields of a decoded `AVFrame` the decoder reads.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameInfo {
    /// [`NO_PTS`] if FFmpeg does not know it.
    pub best_effort_timestamp: i64,
    pub duration: i64,
    pub nb_samples: i32,
    pub sample_rate: i32,
    /// `AVPixelFormat` or `AVSampleFormat`.
    pub format: i32,
}

/// The result of sending a packet or receiving a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Done,
    /// `AVERROR(EAGAIN)`: the other direction has to go first.
    Again,
    /// `AVERROR_EOF`.
    End,
    /// Any other error, for example a damaged packet.
    Failed,
}

/// The warnings of `decode.c.h` (`OBS_MEDIA_DECODE_LOG_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Warning {
    NoContext,
    NoCodec,
    /// With FFmpeg's error code.
    OpenFailed(i32),
    NoFrame,
    NoHwFrame,
    NoPacket,
}

/// FFmpeg and the media file the decoder belongs to.
///
/// The associated types that own something release it when dropped. The `Copy`
/// ones are borrowed from an object that outlives the decoder: a stream from
/// the format context, a codec from FFmpeg's static tables, and a
/// [`FrameRef`](Host::FrameRef) from one of the decoder's own frames.
pub trait Host {
    type Stream: Copy;
    type Codec: Copy;
    type FrameRef: Copy;
    /// An `AVCodecContext`.
    type Context;
    /// A reference to a hardware device (`AVBufferRef`).
    type Device;
    /// An `AVPacket`.
    type Packet;
    /// An `AVFrame`.
    type Frame;

    /// The file has no packets left to read (`mp_media::eof`).
    fn at_end(&mut self) -> bool;
    /// Playback speed in percent (`mp_media::speed`).
    fn speed(&mut self) -> i32;
    /// A network stream that is played without a buffer.
    fn low_latency(&mut self) -> bool;
    /// Store `mp_decode::next_pts` where status queries read it, under their
    /// mutex.
    fn publish_next_pts(&mut self, next_pts: i64);
    /// The value [`publish_next_pts`](Host::publish_next_pts) stored last.
    fn next_pts(&mut self) -> i64;
    /// Give a packet back to the media's packet pool.
    fn recycle(&mut self, packet: Self::Packet);

    fn find_stream(&mut self, audio: bool) -> Option<Self::Stream>;
    fn codec_kind(&mut self, stream: Self::Stream) -> CodecKind;
    fn time_base(&mut self, stream: Self::Stream) -> Rational;
    /// The stream is tagged `alpha_mode=1` (VP8 and VP9 in WebM).
    fn has_alpha(&mut self, stream: Self::Stream) -> bool;
    /// Entry `index` of the stream's side data; `None` past the last one.
    fn side_data(&mut self, stream: Self::Stream, index: i32) -> Option<SideData>;
    fn find_codec(&mut self, stream: Self::Stream) -> Option<Self::Codec>;
    fn find_codec_by_name(&mut self, name: &CStr) -> Option<Self::Codec>;
    /// The codec is one of FFmpeg's libvpx wrappers.
    fn is_libvpx(&mut self, codec: Self::Codec) -> bool;
    /// Hardware configuration `index`; `None` past the last one.
    fn hw_config(&mut self, codec: Self::Codec, index: i32) -> Option<HwConfig>;
    /// Open device `priority` of [`HW_PRIORITY`].
    fn open_device(&mut self, priority: usize) -> Option<Self::Device>;

    fn new_context(&mut self, codec: Self::Codec) -> Option<Self::Context>;
    /// Copy the stream's parameters and time base.
    fn set_parameters(
        &mut self,
        context: &mut Self::Context,
        stream: Self::Stream,
    ) -> Result<(), i32>;
    /// Copy each packet's opaque value to the frames decoded from it.
    fn copy_opaque(&mut self, context: &mut Self::Context);
    /// Decode on `device`; the context takes its own reference.
    fn use_device(&mut self, context: &mut Self::Context, device: &Self::Device);
    fn threads(&mut self, context: &Self::Context) -> i32;
    /// One thread per core.
    fn auto_threads(&mut self, context: &mut Self::Context);
    fn low_delay(&mut self, context: &mut Self::Context);
    fn open(&mut self, context: &mut Self::Context, codec: Self::Codec) -> Result<(), i32>;
    fn flush(&mut self, context: &mut Self::Context);
    fn context_time_base(&mut self, context: &Self::Context) -> Rational;
    fn send(&mut self, context: &mut Self::Context, packet: &Self::Packet) -> Status;
    fn receive(&mut self, context: &mut Self::Context, frame: &mut Self::Frame) -> Status;

    fn new_packet(&mut self) -> Option<Self::Packet>;
    /// Make `packet` empty again.
    fn unref_packet(&mut self, packet: &mut Self::Packet);
    /// Make the empty packet `to` share the data of `from`.
    fn share_packet(&mut self, to: &mut Self::Packet, from: &Self::Packet);
    fn packet_size(&mut self, packet: &Self::Packet) -> i32;
    /// Drop the first `size` bytes.
    fn advance_packet(&mut self, packet: &mut Self::Packet, size: i32);
    /// Make the empty packet the one that asks for the last frames.
    fn end_packet(&mut self, packet: &mut Self::Packet);
    /// Note in the packet's opaque value whether it is a keyframe.
    fn tag_key(&mut self, packet: &mut Self::Packet);

    fn new_frame(&mut self) -> Option<Self::Frame>;
    fn unref_frame(&mut self, frame: &mut Self::Frame);
    fn frame_info(&mut self, frame: &Self::Frame) -> FrameInfo;
    fn frame_ref(&mut self, frame: &Self::Frame) -> Self::FrameRef;
    /// Copy a hardware frame and its properties to memory.
    fn download(&mut self, to: &mut Self::Frame, from: &Self::Frame) -> Result<(), i32>;

    /// `av_rescale_q`.
    fn rescale(&mut self, value: i64, from: Rational, to: Rational) -> i64;
    fn warn(&mut self, audio: bool, warning: Warning);
}

/// `struct mp_decode` from `decoder` to `frame_pts`.
#[repr(C)]
pub struct Codec<H: Host> {
    pub context: Option<H::Context>,
    pub device: Option<H::Device>,
    pub codec: Option<H::Codec>,
    /// Nanoseconds.
    pub last_duration: i64,
    /// Nanoseconds.
    pub frame_pts: i64,
}

impl<H: Host> Default for Codec<H> {
    fn default() -> Self {
        Self {
            context: None,
            device: None,
            codec: None,
            last_duration: 0,
            frame_pts: 0,
        }
    }
}

/// `struct mp_decode` from `in_frame` on (`next_pts`, which other threads
/// read, is between the two and belongs to the [`Host`]).
#[repr(C)]
pub struct Output<H: Host> {
    /// The frame FFmpeg decodes into: `hw_frame` or `sw_frame`.
    pub in_frame: Option<H::FrameRef>,
    pub sw_frame: Option<H::Frame>,
    pub hw_frame: Option<H::Frame>,
    /// The frame to show, valid while `frame_ready`.
    pub frame: Option<H::FrameRef>,
    /// `AVPixelFormat` of the device's frames.
    pub hw_format: i32,
    /// The media code's own flag.
    pub got_first_keyframe: bool,
    pub key_from_packet: bool,
    pub frame_ready: bool,
    pub eof: bool,
    pub hw: bool,
    pub max_luminance: u16,
    /// The packet being decoded, as it came from the queue.
    pub packet: Option<H::Packet>,
    /// What the codec has still to take of `packet`.
    pub rest: Option<H::Packet>,
    pub packet_pending: bool,
    pub packets: Queue<H::Packet>,
}

impl<H: Host> Default for Output<H> {
    fn default() -> Self {
        Self {
            in_frame: None,
            sw_frame: None,
            hw_frame: None,
            frame: None,
            hw_format: 0,
            got_first_keyframe: false,
            key_from_packet: false,
            frame_ready: false,
            eof: false,
            hw: false,
            max_luminance: 0,
            packet: None,
            rest: None,
            packet_pending: false,
            packets: Queue::default(),
        }
    }
}

/// The decoder of one stream, borrowed from the C's `struct mp_decode`.
pub struct Decoder<'a, H: Host> {
    pub host: &'a mut H,
    pub audio: bool,
    pub stream: &'a mut Option<H::Stream>,
    pub codec: &'a mut Codec<H>,
    pub output: &'a mut Output<H>,
}

impl<H: Host> Decoder<'_, H> {
    /// `mp_decode_init` on a cleared decoder.
    pub fn open(&mut self, _hw: bool) -> bool {
        todo!("#7691")
    }

    /// `mp_decode_push_packet`: queue a packet the decoder now owns.
    pub fn push(&mut self, _packet: H::Packet) {
        todo!("#7691")
    }

    /// `mp_decode_clear_packets`: drop every packet that is not decoded yet.
    pub fn clear_packets(&mut self) {
        todo!("#7691")
    }

    /// `mp_decode_flush`, before and after a seek and when a file loops.
    pub fn flush(&mut self) {
        todo!("#7691")
    }

    /// `mp_decode_free`, in the C's order.
    pub fn close(&mut self) {
        todo!("#7691")
    }

    /// `mp_decode_next`: decode until there is a frame.
    pub fn decode_next(&mut self) {
        todo!("#7691")
    }
}
