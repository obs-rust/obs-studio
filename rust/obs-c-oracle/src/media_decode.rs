//! `oracle_*` build of `shared/media-playback/media-playback/decode.c.h`
//! (oracle/media_decode.c), the adapter the Rust decoder calls
//! (oracle/media_decode_adapter.c), and the FFmpeg and media-file stand-in both
//! run over (oracle/media_decode_ffmpeg.c). A test opens a media with
//! [`oracle_decode_media_new`], runs one side, and reads the log of its FFmpeg
//! calls and the objects still alive. That state is global: one media at a
//! time.

use core::ffi::{c_char, c_int, c_void};

/// Side data entries a script holds at most.
pub const MAX_SIDE_DATA: usize = 3;
/// `AVPacketSideDataType` values the decoder reads.
pub const SIDE_DATA_MASTERING: i32 = 20;
pub const SIDE_DATA_LIGHT_LEVEL: i32 = 22;

/// Stands for `AVERROR(EAGAIN)`, whose value is the host's.
pub const ERROR_AGAIN: i32 = 1;
/// `AVERROR_INVALIDDATA`.
pub const ERROR_INVALID_DATA: i32 = -0x4144_4e49;
/// `AVERROR_EOF`.
pub const ERROR_EOF: i32 = -0x2046_4f45;

/// `AVRational`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OracleDecodeRational {
    pub num: i32,
    pub den: i32,
}

/// `struct oracle_decode_side_data`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OracleDecodeSideData {
    pub kind: i32,
    pub has_luminance: bool,
    pub max_luminance: OracleDecodeRational,
    pub max_cll: u32,
}

/// `struct oracle_decode_script`: the stream, the codec, the hardware, and
/// which calls fail.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OracleDecodeScript {
    pub codec_id: i32,
    pub has_stream: bool,
    pub alpha: bool,
    pub has_codec: bool,
    pub has_libvpx: bool,
    pub has_context: bool,
    pub time_base: OracleDecodeRational,
    pub context_time_base: OracleDecodeRational,
    pub nb_side_data: u32,
    pub side_data: [OracleDecodeSideData; MAX_SIDE_DATA],
    /// Bit N is `AVHWDeviceType` N: the codec has a configuration for it.
    pub hw_configs: u32,
    /// That configuration uses a device context.
    pub hw_device_ctx: u32,
    /// The device opens.
    pub hw_opens: u32,
    pub parameters_ret: i32,
    pub open_ret: i32,
    /// The result of `avcodec_open2` when a device context is attached.
    pub open_hw_ret: i32,
    pub threads: i32,
    /// Frames the codec holds back until it is drained.
    pub delay: u32,
    /// The Nth allocation fails, counted from 1.
    pub frame_fails: u32,
    pub packet_fails: u32,
    pub buffering: i32,
    pub speed: i32,
    pub local_file: bool,
}

impl Default for OracleDecodeScript {
    /// A local H.264 file with a millisecond time base, played at 100 %.
    fn default() -> Self {
        Self {
            codec_id: 27,
            has_stream: true,
            alpha: false,
            has_codec: true,
            has_libvpx: true,
            has_context: true,
            time_base: OracleDecodeRational { num: 1, den: 1000 },
            context_time_base: OracleDecodeRational { num: 1, den: 30 },
            nb_side_data: 0,
            side_data: [OracleDecodeSideData {
                kind: 0,
                has_luminance: false,
                max_luminance: OracleDecodeRational { num: 0, den: 1 },
                max_cll: 0,
            }; MAX_SIDE_DATA],
            hw_configs: 0,
            hw_device_ctx: 0,
            hw_opens: 0,
            parameters_ret: 0,
            open_ret: 0,
            open_hw_ret: 0,
            threads: 1,
            delay: 0,
            frame_fails: 0,
            packet_fails: 0,
            buffering: 0,
            speed: 100,
            local_file: true,
        }
    }
}

/// `struct oracle_decode_packet`: a packet and what the codec makes of it.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OracleDecodePacket {
    pub size: i32,
    pub key: bool,
    /// What `avcodec_send_packet` returns for it.
    pub send_ret: i32,
    /// The frames in it, then `receive_ret` if that is not 0.
    pub frames: u32,
    pub receive_ret: i32,
    pub pts: i64,
    /// From one frame to the next.
    pub step: i64,
    pub duration: i64,
    pub nb_samples: i32,
    pub sample_rate: i32,
    /// The codec flags the frames as keyframes.
    pub frame_key: bool,
    /// The codec gives frames in memory although it has a device.
    pub software: bool,
    pub transfer_ret: i32,
    pub props_ret: i32,
}

impl Default for OracleDecodePacket {
    /// A packet with one 40 ms frame at 0.
    fn default() -> Self {
        Self {
            size: 100,
            key: false,
            send_ret: 0,
            frames: 1,
            receive_ret: 0,
            pts: 0,
            step: 40,
            duration: 40,
            nb_samples: 1024,
            sample_rate: 48000,
            frame_key: false,
            software: false,
            transfer_ret: 0,
            props_ret: 0,
        }
    }
}

/// `struct oracle_decode_state`: `struct mp_decode` without its addresses.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OracleDecodeState {
    pub has_stream: bool,
    pub has_context: bool,
    pub has_device: bool,
    pub frame_ready: bool,
    pub eof: bool,
    pub hw: bool,
    pub key_from_packet: bool,
    pub packet_pending: bool,
    pub max_luminance: u16,
    pub hw_format: i32,
    /// 0: NULL, 1: `sw_frame`, 2: `hw_frame`, -1: something else.
    pub in_frame: i32,
    pub frame: i32,
    pub frame_pts: i64,
    pub next_pts: i64,
    pub last_duration: i64,
    pub thread_count: i32,
    pub thread_type: i32,
    pub flags: i32,
    /// Of `frame`, while `frame_ready`.
    pub format: i32,
    pub timestamp: i64,
}

unsafe extern "C" {
    pub fn oracle_mp_decode_init(media: *mut c_void, kind: c_int, hw: bool) -> bool;
    pub fn oracle_mp_decode_free(decode: *mut c_void);
    pub fn oracle_mp_decode_clear_packets(decode: *mut c_void);
    pub fn oracle_mp_decode_push_packet(decode: *mut c_void, packet: *mut c_void);
    pub fn oracle_mp_decode_next(decode: *mut c_void) -> bool;
    pub fn oracle_mp_decode_is_keyframe(decode: *const c_void, frame: *const c_void) -> bool;
    pub fn oracle_mp_decode_flush(decode: *mut c_void);

    /// The media's video or audio decoder (the adapter's function).
    pub fn obs_media_decode_of(media: *mut c_void, audio: bool) -> *mut c_void;

    /// A new media over `script`. Clears the log and the live count.
    pub fn oracle_decode_media_new(script: *const OracleDecodeScript) -> *mut c_void;
    pub fn oracle_decode_media_free(media: *mut c_void);
    pub fn oracle_decode_media_set_eof(media: *mut c_void, eof: bool);
    /// A new `AVPacket`, for `mp_decode_push_packet`.
    pub fn oracle_decode_packet_new(spec: *const OracleDecodePacket) -> *mut c_void;
    pub fn oracle_decode_state(decode: *const c_void, out: *mut OracleDecodeState);
    /// `mp_decode::frame`.
    pub fn oracle_decode_frame(decode: *const c_void) -> *const c_void;
    /// Copies up to `size` bytes of the log to `out`; returns how many.
    pub fn oracle_decode_log(out: *mut c_char, size: usize) -> usize;
    pub fn oracle_decode_log_clear();
    /// Packets, frames, contexts and buffer references not released yet.
    pub fn oracle_decode_live() -> i64;

    /// Writes the layout of `struct mp_decode` and of the adapter's structs
    /// to `out` (at least 64 values); returns how many it wrote.
    pub fn oracle_media_decode_layout(out: *mut usize) -> usize;
}
