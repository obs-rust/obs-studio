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

const NANOSECONDS: Rational = Rational {
    num: 1,
    den: 1_000_000_000,
};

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

/// What one round of the codec gave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// A frame, after taking this much of the packet.
    Frame(i32),
    /// A frame whose download failed, after taking this much of the packet.
    Skipped(i32),
    /// No frame yet, but it took this much of the packet.
    Taken(i32),
    /// Nothing more will come.
    End,
    Failed,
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
    /// `mp_decode_init` on a cleared decoder. What was opened before a
    /// failure stays until [`close`](Self::close), as in the C.
    pub fn open(&mut self, hw: bool) -> bool {
        let Some(stream) = self.host.find_stream(self.audio) else {
            return false;
        };
        *self.stream = Some(stream);
        if !self.audio {
            self.output.max_luminance = max_luminance(self.host, stream);
        }

        let kind = self.host.codec_kind(stream);
        let Some(codec) = find_codec(self.host, stream, kind) else {
            self.host.warn(self.audio, Warning::NoCodec);
            return false;
        };
        self.codec.codec = Some(codec);
        // FFmpeg's libvpx decoders (picked for VP8/VP9 with alpha) never flag
        // their keyframes, so those are told by the packet they came from.
        self.output.key_from_packet = self.host.is_libvpx(codec);

        if let Err(error) = self.open_context(stream, codec, kind, hw) {
            if !self.output.hw {
                self.host.warn(self.audio, Warning::OpenFailed(error));
                return false;
            }
            // A device the codec will not open with is dropped, and the
            // context is tried once more without one.
            self.codec.device = None;
            self.output.hw = false;
            self.output.hw_format = 0;
            if let Err(error) = self.open_context(stream, codec, kind, false) {
                self.host.warn(self.audio, Warning::OpenFailed(error));
                return false;
            }
        }

        self.output.sw_frame = self.host.new_frame();
        let Some(frame) = &self.output.sw_frame else {
            self.host.warn(self.audio, Warning::NoFrame);
            return false;
        };
        self.output.in_frame = Some(self.host.frame_ref(frame));
        if self.output.hw {
            self.output.hw_frame = self.host.new_frame();
            let Some(frame) = &self.output.hw_frame else {
                self.output.in_frame = None;
                self.host.warn(self.audio, Warning::NoHwFrame);
                return false;
            };
            self.output.in_frame = Some(self.host.frame_ref(frame));
        }

        self.output.packet = self.host.new_packet();
        self.output.rest = self.host.new_packet();
        if self.output.packet.is_none() || self.output.rest.is_none() {
            self.host.warn(self.audio, Warning::NoPacket);
            return false;
        }
        true
    }

    /// `mp_open_codec`.
    fn open_context(
        &mut self,
        stream: H::Stream,
        codec: H::Codec,
        kind: CodecKind,
        hw: bool,
    ) -> Result<(), i32> {
        let Some(mut context) = self.host.new_context(codec) else {
            self.host.warn(self.audio, Warning::NoContext);
            return Err(-1);
        };
        self.host.set_parameters(&mut context, stream)?;
        if self.output.key_from_packet {
            self.host.copy_opaque(&mut context);
        }
        if hw {
            self.open_device(codec);
            if let Some(device) = &self.codec.device {
                self.host.use_device(&mut context, device);
                self.output.hw = true;
            }
        }
        if self.host.threads(&context) == 1 && kind != CodecKind::OneThread {
            self.host.auto_threads(&mut context);
        }
        if !self.audio && self.host.low_latency() {
            self.host.low_delay(&mut context);
        }
        self.host.open(&mut context, codec)?;
        self.codec.context = Some(context);
        Ok(())
    }

    /// Open the first device of [`HW_PRIORITY`] that the codec can use and
    /// that exists. Without one the codec decodes in software.
    fn open_device(&mut self, codec: H::Codec) {
        for priority in 0..HW_PRIORITY.len() {
            let Some(format) = hw_format(self.host, codec, priority) else {
                continue;
            };
            self.output.hw_format = format;
            self.codec.device = self.host.open_device(priority);
            if self.codec.device.is_some() {
                return;
            }
        }
    }

    /// `mp_decode_push_packet`: queue a packet the decoder now owns.
    pub fn push(&mut self, packet: H::Packet) {
        self.output.packets.push(packet);
    }

    /// `mp_decode_clear_packets`: drop every packet that is not decoded yet.
    pub fn clear_packets(&mut self) {
        if self.output.packet_pending {
            self.drop_packet();
        }
        while let Some(packet) = self.output.packets.pop() {
            self.host.recycle(packet);
        }
    }

    /// `mp_decode_flush`, before and after a seek and when a file loops.
    pub fn flush(&mut self) {
        if let Some(context) = &mut self.codec.context {
            self.host.flush(context);
        }
        self.clear_packets();
        self.output.eof = false;
        self.codec.frame_pts = 0;
        self.output.frame_ready = false;
        self.host.publish_next_pts(0);
    }

    /// `mp_decode_free`, in the C's order.
    pub fn close(&mut self) {
        self.clear_packets();
        self.output.packets = Queue::default();
        self.output.rest = None;
        self.output.packet = None;
        self.output.frame = None;
        self.output.in_frame = None;
        self.output.hw_frame = None;
        self.codec.context = None;
        self.output.sw_frame = None;
        self.codec.device = None;
    }

    /// Done with the packet being decoded, whether or not all of it was
    /// used.
    fn drop_packet(&mut self) {
        for packet in [&mut self.output.packet, &mut self.output.rest]
            .into_iter()
            .flatten()
        {
            self.host.unref_packet(packet);
        }
        self.output.packet_pending = false;
    }

    /// `mp_decode_next`: decode until there is a frame (`frame_ready`), the
    /// queue is empty, the stream ended (`eof`) or a packet was damaged.
    pub fn decode_next(&mut self) {
        let at_end = self.host.at_end();
        self.output.frame_ready = false;
        if !at_end && self.output.packets.is_empty() {
            return;
        }
        while !self.output.frame_ready {
            if !self.output.packet_pending && !self.next_packet(at_end) {
                return;
            }
            let taken = match self.step() {
                Step::End | Step::Taken(0) => {
                    self.output.eof = true;
                    return;
                }
                Step::Skipped(taken) => {
                    self.take(taken);
                    continue;
                }
                Step::Failed => {
                    if self.output.packet_pending {
                        self.drop_packet();
                    }
                    return;
                }
                Step::Frame(taken) => {
                    self.output.frame_ready = true;
                    taken
                }
                Step::Taken(taken) => taken,
            };
            self.take(taken);
        }
        self.set_times();
    }

    /// Put the next packet, or at the end of the file the one that asks for
    /// the last frames, in `rest`. False if there is neither.
    fn next_packet(&mut self, at_end: bool) -> bool {
        let Some(rest) = &mut self.output.rest else {
            return false;
        };
        let Some(packet) = self.output.packets.pop() else {
            if at_end {
                self.host.end_packet(rest);
            }
            return at_end;
        };
        if let Some(done) = self.output.packet.take() {
            self.host.recycle(done);
        }
        let packet = self.output.packet.insert(packet);
        self.host.share_packet(rest, packet);
        if self.output.key_from_packet {
            self.host.tag_key(rest);
        }
        self.output.packet_pending = true;
        true
    }

    /// The codec took `size` bytes of the packet.
    fn take(&mut self, size: i32) {
        let Some(rest) = &mut self.output.rest else {
            return;
        };
        if !self.output.packet_pending {
            return;
        }
        if self.host.packet_size(rest) != 0 {
            self.host.advance_packet(rest, size);
        }
        if self.host.packet_size(rest) <= 0 {
            self.drop_packet();
        }
    }

    /// `decode_packet`: a frame the codec still has, or else what it makes of
    /// the packet.
    fn step(&mut self) -> Step {
        let hw = self.output.hw;
        let output = &mut *self.output;
        let frame = if hw {
            &mut output.hw_frame
        } else {
            &mut output.sw_frame
        };
        let (Some(context), Some(frame), Some(packet)) =
            (&mut self.codec.context, frame, &output.rest)
        else {
            return Step::Failed;
        };

        let taken = match self.host.receive(context, frame) {
            Status::Done => Some(0),
            Status::End => return Step::End,
            Status::Failed => return Step::Failed,
            Status::Again => {
                match self.host.send(context, packet) {
                    Status::End => return Step::End,
                    Status::Failed => return Step::Failed,
                    Status::Done | Status::Again => {}
                }
                match self.host.receive(context, frame) {
                    Status::Done => Some(self.host.packet_size(packet)),
                    Status::End => return Step::End,
                    Status::Failed => return Step::Failed,
                    Status::Again => None,
                }
            }
        };
        let Some(taken) = taken else {
            let size = self.host.packet_size(packet);
            output.frame = output.sw_frame.as_ref().map(|f| self.host.frame_ref(f));
            return Step::Taken(size);
        };
        if hw {
            return self.download(taken);
        }
        output.frame = Some(self.host.frame_ref(frame));
        Step::Frame(taken)
    }

    /// Bring a hardware frame to memory. A codec that fell back to software
    /// gives a frame that is there already.
    fn download(&mut self, taken: i32) -> Step {
        let (Some(from), Some(to)) = (&self.output.hw_frame, &mut self.output.sw_frame) else {
            return Step::Failed;
        };
        if self.host.frame_info(from).format != self.output.hw_format {
            self.output.frame = Some(self.host.frame_ref(from));
            return Step::Frame(taken);
        }
        self.host.unref_frame(to);
        match self.host.download(to, from) {
            Ok(()) => {
                self.output.frame = Some(self.host.frame_ref(to));
                Step::Frame(taken)
            }
            Err(_) => {
                self.output.frame = None;
                Step::Skipped(taken)
            }
        }
    }

    /// The time stamps of the frame just decoded, in nanoseconds at the
    /// playback speed.
    fn set_times(&mut self) {
        let frame = if self.output.hw {
            &self.output.hw_frame
        } else {
            &self.output.sw_frame
        };
        let (Some(frame), Some(stream)) = (frame, *self.stream) else {
            return;
        };
        let info = self.host.frame_info(frame);
        let time_base = self.host.time_base(stream);
        let last_pts = self.codec.frame_pts;

        let mut pts = if info.best_effort_timestamp == NO_PTS {
            self.host.next_pts()
        } else {
            self.host
                .rescale(info.best_effort_timestamp, time_base, NANOSECONDS)
        };
        let mut duration = if info.duration == 0 {
            self.estimated_duration(&info, pts, last_pts)
        } else {
            self.host.rescale(info.duration, time_base, NANOSECONDS)
        };
        let speed = self.host.speed();
        if speed != 100 {
            let from = Rational { num: 1, den: speed };
            let to = Rational { num: 1, den: 100 };
            pts = self.host.rescale(pts, from, to);
            duration = self.host.rescale(duration, from, to);
        }
        self.codec.frame_pts = pts;
        self.codec.last_duration = duration;
        self.host.publish_next_pts(pts.wrapping_add(duration));
    }

    /// `get_estimated_duration`, for a frame without one.
    fn estimated_duration(&mut self, info: &FrameInfo, pts: i64, last_pts: i64) -> i64 {
        if self.audio {
            let from = Rational {
                num: 1,
                den: info.sample_rate,
            };
            return self
                .host
                .rescale(i64::from(info.nb_samples), from, NANOSECONDS);
        }
        if last_pts != 0 {
            return pts.wrapping_sub(last_pts);
        }
        if self.codec.last_duration != 0 {
            return self.codec.last_duration;
        }
        let Some(context) = &self.codec.context else {
            return 0;
        };
        let time_base = self.host.context_time_base(context);
        self.host
            .rescale(i64::from(time_base.num), time_base, NANOSECONDS)
    }
}

/// The codec for the stream: libvpx for VP8 and VP9 with alpha, which FFmpeg's
/// own decoders drop, or else FFmpeg's default.
fn find_codec<H: Host>(host: &mut H, stream: H::Stream, kind: CodecKind) -> Option<H::Codec> {
    let with_alpha = match kind {
        CodecKind::Vp8 => Some(c"libvpx"),
        CodecKind::Vp9 => Some(c"libvpx-vp9"),
        CodecKind::Other | CodecKind::OneThread => None,
    };
    with_alpha
        .filter(|_| host.has_alpha(stream))
        .and_then(|name| host.find_codec_by_name(name))
        .or_else(|| host.find_codec(stream))
}

/// `has_hw_type`: the pixel format of the codec's frames on device `priority`.
fn hw_format<H: Host>(host: &mut H, codec: H::Codec, priority: usize) -> Option<i32> {
    (0..)
        .map_while(|index| host.hw_config(codec, index))
        .find(|config| config.device_ctx && config.device == Some(priority))
        .map(|config| config.format)
}

/// `get_max_luminance`: the last peak luminance in the stream's side data, in
/// nits, cut to 16 bits as in the C.
fn max_luminance<H: Host>(host: &mut H, stream: H::Stream) -> u16 {
    let mut nits = 0u32;
    for data in (0..).map_while(|index| host.side_data(stream, index)) {
        match data {
            SideData::Mastering(Some(peak)) => {
                // Saturates where the C conversion is undefined.
                nits = (f64::from(peak.num) / f64::from(peak.den) + 0.5) as u32;
            }
            SideData::LightLevel(max_cll) => nits = max_cll,
            SideData::Mastering(None) | SideData::Other => {}
        }
    }
    nits as u16
}
