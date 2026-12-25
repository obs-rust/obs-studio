use std::ffi::{CStr, CString};

use obs_mux_helper::args::{Params, int, parse};

use super::stand_in::{AUDIO, VIDEO, arguments};

fn parse_text(args: &[CString]) -> (Option<Params>, String) {
    let mut text = Vec::new();
    let params = parse(args, &mut |line| text.extend_from_slice(line));
    (params, String::from_utf8(text).unwrap())
}

fn options(line: &str) -> Vec<CString> {
    arguments(line)[1..].to_vec()
}

#[test]
fn every_option_reaches_its_field() {
    let (params, text) = parse_text(&options(&format!("{VIDEO} key movflags=faststart")));
    let params = params.unwrap();
    assert_eq!(text, "");
    assert_eq!(params.file.as_c_str(), c"out.mkv");
    let video = params.video.unwrap();
    assert_eq!(video.codec.as_c_str(), c"h264");
    assert_eq!(
        [
            video.bit_rate,
            video.width,
            video.height,
            video.color_primaries,
            video.color_trc,
            video.colorspace,
            video.color_range,
            video.chroma_sample_location,
            video.max_luminance,
            video.fps_num,
            video.fps_den,
            video.codec_tag,
        ],
        [6000, 640, 480, 1, 2, 3, 4, 5, 0, 30000, 1001, 0]
    );
    assert_eq!(params.audio_codec.as_c_str(), c"aac");
    let audio: Vec<_> = params
        .audio
        .iter()
        .map(|audio| {
            (
                audio.name.to_str().unwrap(),
                [
                    audio.bit_rate,
                    audio.sample_rate,
                    audio.frame_size,
                    audio.initial_padding,
                    audio.channels,
                ],
            )
        })
        .collect();
    assert_eq!(
        audio,
        [
            ("a", [128, 48000, 1024, 7, 2]),
            ("b", [96, 44100, 1024, 0, 1])
        ]
    );
    assert_eq!(params.stream_key.as_c_str(), c"key");
    assert_eq!(
        params.muxer_settings.as_deref(),
        Some(c"movflags=faststart")
    );
}

/// Every shorter command line names the first option it lacks. The last three
/// may be missing.
#[test]
fn a_missing_option_is_named() {
    let all = options(VIDEO);
    for (count, name) in [
        (0, "file name"),
        (1, "video track count"),
        (2, "audio track count"),
        (3, "video codec"),
        (4, "video bitrate"),
        (5, "video width"),
        (6, "video height"),
        (7, "video color primaries"),
        (8, "video color trc"),
        (9, "video colorspace"),
        (10, "video color range"),
        (11, "video chroma sample location"),
        (12, "video max luminance"),
        (13, "video fps num"),
        (14, "video fps den"),
        (16, "audio codec"),
        (17, "audio track name"),
        (18, "audio bitrate"),
        (19, "audio sample rate"),
        (20, "audio frame size"),
        (21, "audio padding"),
        (22, "audio channels"),
        (23, "audio track name"),
    ] {
        let (params, text) = parse_text(&all[..count]);
        assert_eq!(params, None, "{name}");
        assert_eq!(text, format!("Missing expected option: '{name}'\n"));
    }
    let (params, text) = parse_text(&options(AUDIO));
    let params = params.unwrap();
    assert_eq!(params.stream_key.as_c_str(), c"");
    assert_eq!(params.muxer_settings, None);
    assert_eq!(
        text,
        "Missing expected option: 'stream key'\nMissing expected option: 'muxer settings'\n"
    );
}

#[test]
fn impossible_track_counts_are_refused() {
    for (counts, text) in [
        ("2 1", "Invalid number of video tracks\n\n"),
        ("-1 1", "Invalid number of video tracks\n\n"),
        ("0 -1", "Invalid number of audio tracks\n\n"),
        (
            "0 0",
            "Must have at least 1 audio track or 1 video track\n\n",
        ),
    ] {
        let (params, printed) = parse_text(&options(&format!("out.mkv {counts}")));
        assert_eq!(params, None);
        assert_eq!(printed, text);
    }
}

#[test]
fn numbers_are_read_as_atoi_does() {
    for (text, value) in [
        ("", 0),
        ("12", 12),
        (" \t\n\x0b\x0c\r-7x", -7),
        ("+5", 5),
        ("+-5", 0),
        ("x5", 0),
        ("2147483647", i32::MAX),
        ("-2147483648", i32::MIN),
        ("2147483648", i32::MIN),
        ("4294967297", 1),
        ("99999999999999999999", -1),
        ("-99999999999999999999", 0),
    ] {
        let text = CString::new(text).unwrap();
        assert_eq!(int(&text), value, "{text:?}");
    }
}

#[test]
fn messages_never_show_the_stream_key() {
    let printable = |file: &CStr, key: &CStr| {
        let args = [&options(AUDIO)[1..], &[key.to_owned(), c"".into()]].concat();
        let args = [&[file.to_owned()], &args[..]].concat();
        String::from_utf8(parse_text(&args).0.unwrap().printable_file()).unwrap()
    };
    assert_eq!(
        printable(c"srt://h?a=abab", c"ab"),
        "srt://h?a={stream_key}{stream_key}"
    );
    assert_eq!(printable(c"/a/b.mkv", c""), "/a/b.mkv");
    assert_eq!(printable(c"aab", c"ab"), "a{stream_key}");
}
