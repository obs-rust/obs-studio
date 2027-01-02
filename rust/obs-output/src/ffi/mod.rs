//! C ABI, one module per C file.

pub(crate) mod audio_encoder_worker;
pub mod encoder_add_connection;
pub mod encoder_align_frame_rate_divisor;
pub mod encoder_audio_buffers;
pub mod encoder_audio_getters;
pub mod encoder_audio_start;
pub mod encoder_audio_start_frames;
pub mod encoder_bind;
pub mod encoder_clear_roi;
pub mod encoder_configuration;
pub mod encoder_counters;
pub mod encoder_create;
pub mod encoder_defaults;
pub mod encoder_dimensions;
pub mod encoder_do_encode;
pub mod encoder_extra_data;
pub mod encoder_frame_rate_divisor;
pub mod encoder_gpu_gates;
pub mod encoder_gpu_rescale;
pub mod encoder_gpu_scaling_getters;
pub mod encoder_group_lifecycle;
pub mod encoder_group_num_started;
pub mod encoder_group_reconfig;
pub mod encoder_group_reconfigure_request;
pub mod encoder_init;
pub mod encoder_interleave_info;
pub mod encoder_last_error;
pub mod encoder_lifecycle;
pub mod encoder_metadata;
pub mod encoder_packet_ts;
pub mod encoder_pause;
pub mod encoder_pause_check;
pub mod encoder_preferred_color_setters;
pub mod encoder_preferred_color_space;
pub mod encoder_preferred_format;
pub mod encoder_preferred_range;
pub mod encoder_priming_samples;
pub mod encoder_properties;
pub mod encoder_receive_audio;
pub mod encoder_receive_video;
pub mod encoder_regions;
pub mod encoder_registry_queries;
pub mod encoder_remove_connection;
pub mod encoder_reroute;
pub mod encoder_roi;
pub mod encoder_roi_list;
pub mod encoder_roi_state;
pub mod encoder_scaling_enabled;
pub mod encoder_send_off_packet;
pub mod encoder_send_packet;
pub mod encoder_set_audio;
pub mod encoder_set_name;
pub mod encoder_set_preferred_format;
pub mod encoder_set_video;
pub mod encoder_settings;
pub mod encoder_shutdown_unstarted;
pub mod encoder_size;
pub mod encoder_start;
pub mod encoder_state_queries;
pub mod encoder_stop;
pub mod encoder_unbind_video;
pub mod encoder_update;
pub mod get_video_conversion;
pub mod gpu_encode_accept;
pub mod gpu_encode_job;
pub mod info_lookup;
pub mod output_active;
pub mod output_actual_start;
pub mod output_add_caption;
pub mod output_audio;
pub mod output_begin;
pub mod output_can_pause;
pub mod output_caption;
pub mod output_caption_queue;
pub mod output_caption_text;
pub mod output_caption_text1;
pub mod output_caption_text2;
pub mod output_congestion;
pub mod output_delay;
pub mod output_dup_last_error;
pub mod output_encoded_callback;
pub mod output_enum_types_with_protocol;
pub mod output_flags;
pub mod output_get_last_error;
pub mod output_get_name;
pub mod output_handler_getters;
pub mod output_identity;
pub mod output_initialize_encoders;
pub mod output_interleave;
pub mod output_last_error;
pub mod output_log_frame_info;
pub mod output_mixer_getters;
pub mod output_module;
pub mod output_pause;
pub mod output_pause_bodies;
pub mod output_pause_queries;
pub mod output_prepare_audio;
pub mod output_protocol_getter;
pub mod output_protocols;
pub mod output_raw_audio;
pub mod output_raw_audio_callback;
pub mod output_raw_audio_monitoring_callback;
pub mod output_raw_audio_trim;
pub mod output_raw_video_callback;
pub mod output_reconnect;
pub mod output_reconnect_callback;
pub mod output_reconnect_settings;
pub mod output_reconnecting;
pub mod output_reset_raw_output;
pub mod output_service_getter;
pub mod output_set_media;
pub mod output_slots;
pub mod output_start;
pub mod output_start_stop_encoders;
pub mod output_start_stop_raw_audio;
pub mod output_starting_queries;
pub mod output_stop;
pub mod output_stop_signal;
pub mod output_stop_stats;
pub mod output_supported_codecs;
pub mod output_threads;
pub mod output_type_info;
mod output_type_lookup;
pub mod output_video_checks;
pub mod packet_fanout;
pub mod packet_reset;
pub mod profiler_enum;
pub mod service;
pub mod service_context_getters;
pub mod service_find;
pub mod service_module_lookup;
pub mod service_state;

pub mod weak_encoder_identity;

pub mod output_total_bytes;
pub mod output_total_frames;

pub mod output_connect_time;

pub mod output_frames_dropped;

pub mod output_mixer_setters;

pub mod output_properties;

pub mod output_settings;
pub mod output_signal_reconnect;

pub mod output_video_encoder_getter;
pub mod output_video_getter;

pub mod output_size_getters;

pub mod output_preferred_size;

pub mod output_conversion_callbacks;
pub mod output_force_stop;
pub mod output_stop_entry;

pub mod output_pause_entry;
pub mod output_start_entry;

pub mod output_weak_lifetime;

pub mod output_can_begin_data_capture;

pub mod output_actual_stop;
pub mod output_begin_data_capture;
pub mod output_begin_helpers;
pub mod output_create;
pub mod output_destroy;
pub mod output_end_data_capture;
pub mod output_end_data_capture_threads;
pub mod output_hook_data_capture;
pub mod output_reconnect_attempt;
pub mod output_reconnect_thread;
pub mod output_remove_encoder;
pub mod output_signal_stop;

pub mod output_encoder_getters;
pub mod output_encoder_setters;

pub mod output_set_preferred_size2;
pub mod output_set_service;
pub mod output_strong_ref;
pub mod output_update;

pub mod service_handler_getters;
pub mod service_info_accessors;
