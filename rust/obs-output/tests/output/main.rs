//! obs-output integration tests: a module of the core category binary
//! (`obs-tests-core`, rust/obs-data/tests/core.rs), not a binary of its own.

mod audio_encoder_worker;
mod caption_text;
mod caption_text_parity;
mod delay;
mod delay_parity;
mod encoder_add_connection;
mod encoder_add_connection_parity;
mod encoder_align_frame_rate_divisor;
mod encoder_align_frame_rate_divisor_parity;
mod encoder_audio_buffers;
mod encoder_audio_buffers_parity;
mod encoder_audio_getters;
mod encoder_audio_getters_parity;
mod encoder_audio_start;
mod encoder_audio_start_frames;
mod encoder_audio_start_frames_parity;
mod encoder_audio_start_parity;
mod encoder_bind;
mod encoder_bind_parity;
mod encoder_clear_roi;
mod encoder_clear_roi_parity;
mod encoder_configuration;
mod encoder_configuration_parity;
mod encoder_counters;
mod encoder_counters_parity;
mod encoder_create;
mod encoder_create_parity;
mod encoder_defaults;
mod encoder_defaults_parity;
mod encoder_dimensions;
mod encoder_dimensions_parity;
mod encoder_do_encode;
mod encoder_do_encode_parity;
mod encoder_extra_data;
mod encoder_extra_data_parity;
mod encoder_frame_rate_divisor;
mod encoder_frame_rate_divisor_parity;
mod encoder_gpu_gates;
mod encoder_gpu_gates_parity;
mod encoder_gpu_rescale;
mod encoder_gpu_rescale_parity;
mod encoder_gpu_scaling_getters;
mod encoder_gpu_scaling_getters_parity;
mod encoder_group_lifecycle;
mod encoder_group_lifecycle_parity;
mod encoder_group_num_started;
mod encoder_group_num_started_parity;
mod encoder_group_reconfig;
mod encoder_group_reconfig_parity;
mod encoder_group_reconfigure_request;
mod encoder_group_reconfigure_request_parity;
mod encoder_init;
mod encoder_init_parity;
mod encoder_interleave_info;
mod encoder_interleave_info_parity;
mod encoder_last_error;
mod encoder_last_error_parity;
mod encoder_lifecycle;
mod encoder_lifecycle_parity;
mod encoder_metadata;
mod encoder_metadata_parity;
mod encoder_packet_ts;
mod encoder_packet_ts_parity;
mod encoder_pause;
mod encoder_pause_check;
mod encoder_pause_check_parity;
mod encoder_pause_parity;
mod encoder_preferred_color_setters;
mod encoder_preferred_color_setters_parity;
mod encoder_preferred_color_space;
mod encoder_preferred_color_space_parity;
mod encoder_preferred_format;
mod encoder_preferred_format_parity;
mod encoder_preferred_range;
mod encoder_preferred_range_parity;
mod encoder_priming_samples;
mod encoder_priming_samples_parity;
mod encoder_properties;
mod encoder_properties_parity;
mod encoder_receive_audio;
mod encoder_receive_audio_parity;
mod encoder_receive_video;
mod encoder_receive_video_parity;
mod encoder_registry_queries;
mod encoder_remove_connection;
mod encoder_remove_connection_parity;
mod encoder_reroute;
mod encoder_reroute_parity;
mod encoder_roi;
mod encoder_roi_list;
mod encoder_roi_list_parity;
mod encoder_roi_parity;
mod encoder_roi_state;
mod encoder_roi_state_parity;
mod encoder_scaling_enabled;
mod encoder_scaling_enabled_parity;
mod encoder_send_off_packet;
mod encoder_send_off_packet_parity;
mod encoder_send_packet;
mod encoder_send_packet_parity;
mod encoder_set_audio;
mod encoder_set_audio_parity;
mod encoder_set_name;
mod encoder_set_name_parity;
mod encoder_set_preferred_format;
mod encoder_set_preferred_format_parity;
mod encoder_set_video;
mod encoder_set_video_parity;
mod encoder_settings;
mod encoder_settings_parity;
mod encoder_shutdown_unstarted;
mod encoder_shutdown_unstarted_parity;
mod encoder_size;
mod encoder_size_parity;
mod encoder_start;
mod encoder_start_parity;
mod encoder_state_queries;
mod encoder_state_queries_parity;
mod encoder_stop;
mod encoder_stop_parity;
mod encoder_unbind_video;
mod encoder_unbind_video_parity;
mod encoder_update;
mod encoder_update_parity;
mod info_lookup;
mod info_lookup_parity;
mod interleave;
mod interleave_parity;
mod output_active;
mod output_active_parity;
mod output_actual_start;
mod output_actual_start_parity;
mod output_add_caption;
mod output_add_caption_parity;
mod output_audio;
mod output_audio_parity;

mod output_begin;
mod output_begin_parity;
mod output_can_pause;
mod output_can_pause_parity;
mod output_caption;
mod output_caption_parity;
mod output_caption_queue;
mod output_caption_queue_parity;
mod output_caption_text1;
mod output_caption_text1_parity;
mod output_caption_text2;
mod output_caption_text2_parity;
mod output_congestion;
mod output_congestion_parity;
mod output_dup_last_error;
mod output_dup_last_error_parity;
mod output_encoded_callback;
mod output_encoded_callback_parity;
mod output_flags;
mod output_flags_parity;
mod output_get_last_error;
mod output_get_last_error_parity;
mod output_get_name;
mod output_get_name_parity;
mod output_handler_getters;
mod output_handler_getters_parity;
mod output_identity;
mod output_identity_parity;
mod output_initialize_encoders;
mod output_initialize_encoders_parity;
mod output_last_error;
mod output_last_error_parity;
mod output_log_frame_info;
mod output_log_frame_info_parity;
mod output_mixer_getters;
mod output_mixer_getters_parity;
mod output_module;
mod output_module_parity;
mod output_pause;
mod output_pause_bodies;
mod output_pause_bodies_parity;
mod output_pause_parity;
mod output_pause_queries;
mod output_pause_queries_parity;
mod output_prepare_audio;
mod output_prepare_audio_parity;
mod output_protocols;
mod output_protocols_parity;
mod output_raw_audio_callback;
mod output_raw_audio_callback_parity;
mod output_raw_audio_monitoring_callback;
mod output_raw_audio_monitoring_callback_parity;
mod output_raw_video_callback;
mod output_raw_video_callback_parity;
mod output_reconnect;
mod output_reconnect_attempt;
mod output_reconnect_attempt_parity;
mod output_reconnect_callback;
mod output_reconnect_callback_parity;
mod output_reconnect_parity;
mod output_reconnect_settings;
mod output_reconnect_settings_parity;
mod output_reconnect_thread;
mod output_reconnect_thread_parity;
mod output_reconnecting;
mod output_reconnecting_parity;
mod output_reset_raw_output;
mod output_reset_raw_output_parity;
mod output_service_getter;
mod output_service_getter_parity;
mod output_set_media;
mod output_set_media_parity;
mod output_slots;
mod output_slots_parity;
mod output_start;
mod output_start_parity;
mod output_start_stop_encoders;
mod output_start_stop_encoders_parity;
mod output_start_stop_raw_audio;
mod output_start_stop_raw_audio_parity;
mod output_starting_queries;
mod output_starting_queries_parity;
mod output_stop;
mod output_stop_parity;
mod output_stop_plan;
mod output_stop_plan_parity;
mod output_stop_signal;
mod output_stop_signal_parity;
mod output_supported_codecs;
mod output_supported_codecs_parity;
mod output_type_info;
mod output_type_info_parity;
mod packet_fanout;
mod packet_reset;
mod packet_reset_parity;
mod profiler_enum;
mod profiler_enum_parity;
mod protocols;
mod protocols_parity;
mod raw_audio;
mod raw_audio_parity;
mod raw_audio_trim;
mod raw_audio_trim_parity;
mod service;
mod service_context_getters;
mod service_context_getters_parity;
mod service_find;
mod service_find_parity;
mod service_lifecycle;
mod service_lifecycle_parity;
mod service_module_lookup;
mod service_module_lookup_parity;
mod service_parity;
mod service_settings;
mod service_settings_parity;
mod service_state;
mod service_state_parity;
mod service_weak_acquire;
mod service_weak_acquire_parity;
mod service_weak_release;
mod service_weak_release_parity;
mod stop_stats;
mod stop_stats_parity;
mod video_checks;
mod video_checks_parity;

use std::process::Command;
use std::sync::Mutex;

/// The oracle's process-wide service state: the `find_service()` table,
/// the module lists and the lifecycle trace hook, shared by the service
/// parity tests on both sides.
pub(crate) static SERVICE_GLOBALS: Mutex<()> = Mutex::new(());

const MARKER_ENV: &str = "OBS_OUTPUT_ISOLATED_TEST";

/// Runs `test` (its `module_path!()`-based name) alone in a child process
/// of this executable, for tests that swap the process-wide log handler.
/// Returns true in the child, where the test body runs; the parent checks
/// that the child ran exactly that test and passed.
pub(crate) fn isolated(test: &str) -> bool {
    let test = test
        .strip_prefix(concat!(env!("CARGO_CRATE_NAME"), "::"))
        .unwrap_or(test);
    if std::env::var(MARKER_ENV).as_deref() == Ok(test) {
        return true;
    }
    let exe = std::env::current_exe().expect("path of the test binary");
    let out = Command::new(exe)
        .args([test, "--exact", "--test-threads=1", "--nocapture"])
        .env(MARKER_ENV, test)
        .output()
        .expect("start the isolated test process");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "isolated {test} failed:\n{stdout}\n{stderr}"
    );
    assert!(
        stdout.contains("1 passed"),
        "isolated {test} did not run exactly one test:\n{stdout}"
    );
    false
}

mod weak_encoder_identity;

mod weak_encoder_identity_parity;

mod output_total_bytes;
mod output_total_bytes_parity;
mod output_total_frames;
mod output_total_frames_parity;

mod output_connect_time;

mod output_connect_time_parity;

mod output_frames_dropped;
mod output_frames_dropped_parity;

mod output_properties;

mod output_properties_parity;

mod output_settings;

mod output_settings_parity;

mod output_mixer_setters;
mod output_mixer_setters_parity;

mod output_video_encoder_getter;
mod output_video_encoder_getter_parity;
mod output_video_getter;
mod output_video_getter_parity;

mod output_size_getters;
mod output_size_getters_parity;

mod output_preferred_size;
mod output_preferred_size_parity;

mod output_callback_null;
mod output_conversion_callbacks;

mod output_conversion_callbacks_parity;

mod output_weak_lifetime;
mod output_weak_lifetime_parity;

mod output_actual_stop;
mod output_actual_stop_parity;
mod output_begin_data_capture;
mod output_begin_data_capture_parity;
mod output_begin_helpers;
mod output_begin_helpers_parity;
mod output_can_begin_data_capture;
mod output_can_begin_data_capture_parity;
mod output_create;
mod output_create_parity;
mod output_destroy;
mod output_destroy_parity;
mod output_end_data_capture;
mod output_end_data_capture_parity;
mod output_end_data_capture_threads;
mod output_end_data_capture_threads_parity;
mod output_force_stop;
mod output_force_stop_parity;
mod output_hook_data_capture;
mod output_hook_data_capture_parity;
mod output_pause_entry;
mod output_pause_entry_parity;
mod output_remove_encoder;
mod output_remove_encoder_parity;
mod output_signal_reconnect;
mod output_signal_reconnect_parity;
mod output_signal_stop;
mod output_signal_stop_parity;
mod output_start_entry;
mod output_start_entry_parity;
mod output_stop_entry;
mod output_stop_entry_parity;

mod output_encoder_getters;
mod output_encoder_getters_parity;
mod output_encoder_setters;
mod output_encoder_setters_parity;

mod output_enum_types_with_protocol;
mod output_enum_types_with_protocol_parity;

mod output_set_preferred_size2;
mod output_set_preferred_size2_parity;
mod output_set_service;
mod output_set_service_parity;
mod output_strong_ref;
mod output_strong_ref_parity;
mod output_update;
mod output_update_parity;

mod output_video_conversion;
mod output_video_conversion_parity;

mod service_handler_getters;

mod service_handler_getters_parity;

mod service_info_accessors;
mod service_info_accessors_parity;
