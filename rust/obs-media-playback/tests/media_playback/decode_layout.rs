//! Layout parity: `struct mp_decode`, whose fields `media.c.h` and the C tests
//! use, and the structs the adapter fills in, against the C compiler's.

use core::mem::{align_of, offset_of, size_of};

use obs_c_oracle::media_decode::oracle_media_decode_layout;
use obs_media_playback::decode::{Codec, FrameInfo, Output};
use obs_media_playback::ffi::decode::MpDecode;
use obs_media_playback::ffi::ffmpeg::{Ffmpeg, RawHwConfig, RawSideData, RawStream};

#[test]
fn structs_match_the_c() {
    type C = Codec<Ffmpeg>;
    type O = Output<Ffmpeg>;
    let codec = offset_of!(MpDecode, codec);
    let output = offset_of!(MpDecode, output);
    let rust = [
        size_of::<MpDecode>(),
        align_of::<MpDecode>(),
        offset_of!(MpDecode, m),
        offset_of!(MpDecode, stream),
        offset_of!(MpDecode, audio),
        codec + offset_of!(C, context),
        codec + offset_of!(C, device),
        codec + offset_of!(C, codec),
        codec + offset_of!(C, last_duration),
        codec + offset_of!(C, frame_pts),
        offset_of!(MpDecode, next_pts),
        output + offset_of!(O, in_frame),
        output + offset_of!(O, sw_frame),
        output + offset_of!(O, hw_frame),
        output + offset_of!(O, frame),
        output + offset_of!(O, hw_format),
        output + offset_of!(O, got_first_keyframe),
        output + offset_of!(O, key_from_packet),
        output + offset_of!(O, frame_ready),
        output + offset_of!(O, eof),
        output + offset_of!(O, hw),
        output + offset_of!(O, max_luminance),
        output + offset_of!(O, packet),
        output + offset_of!(O, rest),
        output + offset_of!(O, packet_pending),
        output + offset_of!(O, packets),
        size_of::<RawStream>(),
        offset_of!(RawStream, codec),
        offset_of!(RawStream, time_base),
        size_of::<RawSideData>(),
        offset_of!(RawSideData, kind),
        offset_of!(RawSideData, has_luminance),
        offset_of!(RawSideData, max_luminance),
        offset_of!(RawSideData, max_cll),
        size_of::<RawHwConfig>(),
        offset_of!(RawHwConfig, device),
        offset_of!(RawHwConfig, format),
        offset_of!(RawHwConfig, device_ctx),
        size_of::<FrameInfo>(),
        offset_of!(FrameInfo, best_effort_timestamp),
        offset_of!(FrameInfo, duration),
        offset_of!(FrameInfo, nb_samples),
        offset_of!(FrameInfo, sample_rate),
        offset_of!(FrameInfo, format),
    ];
    let mut c = [0usize; 64];
    // SAFETY: room for the 64 values the function may write.
    let count = unsafe { oracle_media_decode_layout(c.as_mut_ptr()) };
    assert_eq!(rust.as_slice(), &c[..count]);
}
