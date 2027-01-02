//! Tier 1: what the media thread asks of FFmpeg when it opens and seeks
//! (`obs_media_playback::open_options`), as `init_avformat()`, `seek_to()`
//! and `mp_media_set_network_timeouts()` in `media.c.h` use it.

use obs_media_playback::open_options::{OpenOptions, SeekPlan, is_rtsp, open_options, seek_plan};

#[test]
fn a_buffered_local_file_sets_nothing() {
    assert_eq!(
        open_options(Some(b"/videos/clip.mp4"), true, 2),
        OpenOptions::default()
    );
}

#[test]
fn an_unbuffered_local_file_only_turns_off_buffering() {
    assert_eq!(
        open_options(Some(b"/videos/clip.mp4"), true, 0),
        OpenOptions {
            no_buffer: true,
            ..OpenOptions::default()
        }
    );
}

#[test]
fn a_buffered_stream_sets_its_buffer_size_and_the_network_options() {
    assert_eq!(
        open_options(Some(b"srt://127.0.0.1:9000"), false, 2),
        OpenOptions {
            buffer_size: true,
            network: true,
            ..OpenOptions::default()
        }
    );
}

#[test]
fn an_unbuffered_stream_caps_the_probe() {
    assert_eq!(
        open_options(Some(b"rtmp://127.0.0.1/live"), false, 0),
        OpenOptions {
            no_buffer: true,
            live_probe: true,
            network: true,
            ..OpenOptions::default()
        }
    );
}

#[test]
fn a_buffered_rist_stream_gets_no_buffer_size() {
    assert_eq!(
        open_options(Some(b"rist://127.0.0.1:5000"), false, 4),
        OpenOptions {
            network: true,
            ..OpenOptions::default()
        }
    );
    // The C compares the prefix case-sensitively.
    assert!(open_options(Some(b"RIST://127.0.0.1:5000"), false, 4).buffer_size);
}

#[test]
fn a_negative_buffering_counts_as_buffered() {
    assert!(open_options(Some(b"udp://127.0.0.1:5000"), false, -1).buffer_size);
    assert!(!open_options(Some(b"udp://127.0.0.1:5000"), false, -1).no_buffer);
}

#[test]
fn a_null_path_is_no_rist_stream() {
    assert!(open_options(None, false, 1).buffer_size);
}

#[test]
fn rtsp_is_recognized_in_any_case() {
    assert!(is_rtsp(Some(b"rtsp://127.0.0.1:554/cam")));
    assert!(is_rtsp(Some(b"RTSPS://127.0.0.1:322/cam")));
    assert!(is_rtsp(Some(b"rTsP://")));
}

#[test]
fn other_paths_are_not_rtsp() {
    assert!(!is_rtsp(None));
    assert!(!is_rtsp(Some(b"")));
    assert!(!is_rtsp(Some(b"rtsp:/")));
    assert!(!is_rtsp(Some(b"rtsps:/")));
    assert!(!is_rtsp(Some(b"rtmp://127.0.0.1/live")));
    assert!(!is_rtsp(Some(b" rtsp://127.0.0.1")));
}

#[test]
fn a_seek_with_a_duration_goes_back_to_the_keyframe() {
    assert_eq!(
        seek_plan(true, true),
        SeekPlan {
            backward: true,
            exact: true
        }
    );
    assert_eq!(
        seek_plan(true, false),
        SeekPlan {
            backward: true,
            exact: false
        }
    );
}

#[test]
fn a_seek_without_a_duration_goes_by_frame_and_drops_nothing() {
    assert_eq!(seek_plan(false, true), SeekPlan::default());
    assert_eq!(seek_plan(false, false), SeekPlan::default());
}
