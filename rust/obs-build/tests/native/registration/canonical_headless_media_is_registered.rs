use super::*;
use obs_build::validation::graph::Graph;
const CASES: [&str; 6] = [
    "test_distribution_info",
    "test_egl_init_error",
    "test_media_source_options_lifetime",
    "test_media_status_threading",
    "test_media_cached_paused_seek",
    "test_ffmpeg_restart_close",
];
#[cfg(all(feature = "libobs-integration", target_os = "linux"))]
#[path = "support/headless_media_runtime.rs"]
mod runtime;
fn expected() -> serde_json::Value {
    serde_json::json!({"schema": 1, "targets": {"test_distribution_info": {"sources": ["test/cmocka/test_distribution_info.c", "libobs/obs-nix-log-rules.c.h"], "libraries": ["OBS::libobs", "OBS::native-test-cmocka"], "requires": "OS_LINUX", "watch_inputs": ["libobs/obs-nix-os-release.h", "libobs/build/libobs-ported-nix-system-info.pch.h"]}, "test_egl_init_error": {"sources": ["test/cmocka/test_egl_init_error.c"], "libraries": ["OBS::libobs", "OBS::glad", "OBS::native-test-cmocka"], "requires": {"all": ["OS_LINUX", "HAVE_STARTUP_GLAD"]}, "includes": ["libobs-opengl"], "watch_inputs": ["libobs-opengl/gl-egl-errors.h"]}, "test_media_source_options_lifetime": {"sources": ["test/cmocka/test_media_source_options_lifetime.c"], "libraries": ["OBS::libobs", "OBS::media-playback", "FFmpeg::swscale", "FFmpeg::swresample", "OBS::native-test-cmocka", {"name": "m", "requires": {"not": "MSVC"}}], "requires": {"all": ["OS_LINUX", "HAVE_MEDIA_PLAYBACK_TEST_OWNER"]}, "watch_inputs": ["shared/media-playback/build/media-playback-cache.pch.h", "shared/media-playback/build/media-playback.cache+.h.c", "shared/media-playback/build/media-playback.core+.h.c", "shared/media-playback/build/media-playback.pch.h", "shared/media-playback/media-playback/cache.c.h", "shared/media-playback/media-playback/cache.h", "shared/media-playback/media-playback/closest-format.h", "shared/media-playback/media-playback/decode.c.h", "shared/media-playback/media-playback/decode.h", "shared/media-playback/media-playback/media-playback.c.h", "shared/media-playback/media-playback/media-playback.h", "shared/media-playback/media-playback/media.c.h", "shared/media-playback/media-playback/media.h", "shared/media-playback/media-playback/network-timeout.c.h", "shared/media-playback/media-playback/network-timeout.h", "shared/media-playback/media-playback/platform-decode-ffmpeg.h", "shared/media-playback/media-playback/platform-media-ffmpeg.h"], "link_options": ["-Wl,--wrap=av_dict_parse_string", "-Wl,--wrap=bfree", "-Wl,--wrap=pthread_join"], "compile_options": ["-fvisibility=default"]}, "test_media_status_threading": {"sources": ["test/cmocka/test_media_status_threading.c"], "libraries": ["OBS::libobs", "OBS::media-playback", "FFmpeg::swscale", "FFmpeg::swresample", "OBS::native-test-cmocka", {"name": "m", "requires": {"not": "MSVC"}}], "requires": {"all": ["HAVE_MEDIA_PLAYBACK_TEST_OWNER"]}, "watch_inputs": ["shared/media-playback/build/media-playback-cache.pch.h", "shared/media-playback/build/media-playback.cache+.h.c", "shared/media-playback/build/media-playback.core+.h.c", "shared/media-playback/build/media-playback.pch.h", "shared/media-playback/media-playback/cache.c.h", "shared/media-playback/media-playback/cache.h", "shared/media-playback/media-playback/closest-format.h", "shared/media-playback/media-playback/decode.c.h", "shared/media-playback/media-playback/decode.h", "shared/media-playback/media-playback/media-playback.c.h", "shared/media-playback/media-playback/media-playback.h", "shared/media-playback/media-playback/media.c.h", "shared/media-playback/media-playback/media.h", "shared/media-playback/media-playback/network-timeout.c.h", "shared/media-playback/media-playback/network-timeout.h", "shared/media-playback/media-playback/platform-decode-ffmpeg.h", "shared/media-playback/media-playback/platform-media-ffmpeg.h", "plugins/obs-ffmpeg/obs-ffmpeg-source.c", "plugins/obs-ffmpeg/obs-ffmpeg-source.c.h", "plugins/obs-ffmpeg/build/obs-ffmpeg-source.pch.h"], "includes": ["."]}, "test_media_cached_paused_seek": {"sources": ["test/cmocka/test_media_cached_paused_seek.c"], "libraries": ["OBS::libobs", "OBS::media-playback", "FFmpeg::swscale", "FFmpeg::swresample", "OBS::native-test-cmocka", {"name": "m", "requires": {"any": ["OS_LINUX", "OS_FREEBSD", "OS_OPENBSD"]}}], "requires": {"all": ["HAVE_MEDIA_PLAYBACK_TEST_OWNER"]}, "watch_inputs": ["shared/media-playback/build/media-playback-cache.pch.h", "shared/media-playback/build/media-playback.cache+.h.c", "shared/media-playback/build/media-playback.core+.h.c", "shared/media-playback/build/media-playback.pch.h", "shared/media-playback/media-playback/cache.c.h", "shared/media-playback/media-playback/cache.h", "shared/media-playback/media-playback/closest-format.h", "shared/media-playback/media-playback/decode.c.h", "shared/media-playback/media-playback/decode.h", "shared/media-playback/media-playback/media-playback.c.h", "shared/media-playback/media-playback/media-playback.h", "shared/media-playback/media-playback/media.c.h", "shared/media-playback/media-playback/media.h", "shared/media-playback/media-playback/network-timeout.c.h", "shared/media-playback/media-playback/network-timeout.h", "shared/media-playback/media-playback/platform-decode-ffmpeg.h", "shared/media-playback/media-playback/platform-media-ffmpeg.h", "test/cmocka/data/media_cached_paused_seek.mkv"]}, "test_ffmpeg_restart_close": {"sources": ["test/cmocka/test_ffmpeg_restart_close.c"], "libraries": ["OBS::libobs", "OBS::media-playback", "FFmpeg::avcodec", "FFmpeg::avformat", "FFmpeg::avutil", "FFmpeg::swscale", "FFmpeg::swresample", "OBS::native-test-cmocka", "m"], "requires": {"all": ["OS_LINUX", "HAVE_MEDIA_PLAYBACK_TEST_OWNER"]}, "watch_inputs": ["shared/media-playback/build/media-playback-cache.pch.h", "shared/media-playback/build/media-playback.cache+.h.c", "shared/media-playback/build/media-playback.core+.h.c", "shared/media-playback/build/media-playback.pch.h", "shared/media-playback/media-playback/cache.c.h", "shared/media-playback/media-playback/cache.h", "shared/media-playback/media-playback/closest-format.h", "shared/media-playback/media-playback/decode.c.h", "shared/media-playback/media-playback/decode.h", "shared/media-playback/media-playback/media-playback.c.h", "shared/media-playback/media-playback/media-playback.h", "shared/media-playback/media-playback/media.c.h", "shared/media-playback/media-playback/media.h", "shared/media-playback/media-playback/network-timeout.c.h", "shared/media-playback/media-playback/network-timeout.h", "shared/media-playback/media-playback/platform-decode-ffmpeg.h", "shared/media-playback/media-playback/platform-media-ffmpeg.h", "plugins/obs-ffmpeg/obs-ffmpeg-source.c", "plugins/obs-ffmpeg/obs-ffmpeg-source.c.h", "plugins/obs-ffmpeg/build/obs-ffmpeg-source.pch.h"], "includes": ["plugins/obs-ffmpeg"], "link_options": ["-Wl,--wrap=obs_module_text", "-Wl,--wrap=obs_source_get_name", "-Wl,--wrap=obs_source_showing", "-Wl,--wrap=obs_source_active", "-Wl,--wrap=obs_source_media_ended", "-Wl,--wrap=obs_source_media_started", "-Wl,--wrap=obs_source_output_video", "-Wl,--wrap=media_playback_create", "-Wl,--wrap=media_playback_play", "-Wl,--wrap=media_playback_has_video", "-Wl,--wrap=media_playback_destroy"]}}, "tests": {"test_distribution_info": {"target": "test_distribution_info"}, "test_egl_init_error": {"target": "test_egl_init_error"}, "test_media_source_options_lifetime": {"target": "test_media_source_options_lifetime", "timeout_seconds": 30}, "test_media_status_threading": {"target": "test_media_status_threading", "timeout_seconds": 30}, "test_media_cached_paused_seek": {"target": "test_media_cached_paused_seek", "timeout_seconds": 20, "command": ["${target}", "${source}/test/cmocka/data/media_cached_paused_seek.mkv"], "working_directory": "${build}"}, "test_ffmpeg_restart_close": {"target": "test_ffmpeg_restart_close", "timeout_seconds": 30}}})
}
#[test]
fn canonical_headless_media_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let raw: serde_json::Value = obs_build::validation::graph::Graph::read_fragments_value(
        &root.join("test/cmocka/build/test-graph.d"),
        &[
            "test_distribution_info",
            "test_egl_init_error",
            "test_ffmpeg_restart_close",
            "test_media_cached_paused_seek",
            "test_media_source_options_lifetime",
            "test_media_status_threading",
        ],
    )
    .unwrap();
    let expected = expected();
    for name in CASES {
        for section in ["targets", "tests"] {
            assert_eq!(
                raw[section][name], expected[section][name],
                "{section}/{name}"
            );
        }
    }
    for fragment in [
        "test_startup_diagnostics",
        "test_media_source_options_lifetime",
        "test_media_status_threading",
        "test_media_cached_paused_seek",
        "test_ffmpeg_restart_close",
    ] {
        let text = fs::read_to_string(root.join(format!("test/cmocka/tests.d/{fragment}.cmake")))
            .unwrap_or_default();
        if !text.is_empty() {
            assert!(text.contains("test-graph.d"));
        }
        assert!(!text.contains("add_executable("));
        assert!(!text.contains("add_test("));
    }
}
#[test]
fn canonical_headless_media_guards() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragments(
        &root.join("test/cmocka/build/test-graph.d"),
        &[
            "test_distribution_info",
            "test_egl_init_error",
            "test_ffmpeg_restart_close",
            "test_media_cached_paused_seek",
            "test_media_source_options_lifetime",
            "test_media_status_threading",
        ],
    )
    .unwrap();
    graph.targets.retain(|n, _| CASES.contains(&n.as_str()));
    graph.tests.retain(|n, _| CASES.contains(&n.as_str()));
    assert_eq!(graph.targets.len(), 6);
    for os in [
        "OS_LINUX",
        "OS_FREEBSD",
        "OS_OPENBSD",
        "OS_WINDOWS",
        "OS_MACOS",
    ] {
        for owner in [false, true] {
            for glad in [false, true] {
                let facts = [
                    ("OS_LINUX".into(), os == "OS_LINUX"),
                    ("OS_FREEBSD".into(), os == "OS_FREEBSD"),
                    ("OS_OPENBSD".into(), os == "OS_OPENBSD"),
                    ("MSVC".into(), os == "OS_WINDOWS"),
                    ("HAVE_MEDIA_PLAYBACK_TEST_OWNER".into(), owner),
                    ("HAVE_STARTUP_GLAD".into(), glad),
                ]
                .into();
                let selected = graph.select(&facts).unwrap();
                let count = usize::from(os == "OS_LINUX")
                    * (1 + usize::from(glad) + 2 * usize::from(owner))
                    + 2 * usize::from(owner);
                assert_eq!(selected.targets.len(), count, "{os}/{owner}/{glad}");
                assert_eq!(selected.tests.len(), count);
            }
        }
    }
}
