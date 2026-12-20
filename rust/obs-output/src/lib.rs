//! Rust ports of `libobs/obs-output-delay.c.h`, the output stream delay,
//! `libobs/obs-output-interleave.c.h`, the encoded packet interleaver,
//! `libobs/obs-output-caption-text.c.h`, the caption text wrap,
//! `libobs/obs-output-protocols.c.h`, the output protocol-list match,
//! `libobs/obs-encoder-roi.c.h`, the encoder region of interest checks and
//! scaling, `libobs/obs-output-video-checks.c.h`, the output video size,
//! conversion and capture checks, `libobs/obs-encoder-size.c.h`, the
//! encoder size and info choices, `libobs/obs-encoder-audio-start.c.h`, the
//! encoder audio start alignment and setter gates,
//! `libobs/obs-output-stop-stats.c.h`, the output stop statistics,
//! `libobs/obs-output-raw-audio.c.h`, the raw output audio admission and
//! capture hookup, `libobs/obs-output-slots.c.h`, the output encoder
//! slot rules and setter gates, `libobs/obs-encoder-gpu-gates.c.h`, the
//! GPU encode thread gates, `libobs/obs-encoder-bind.c.h`, the encoder
//! media binding and shutdown checks, `libobs/obs-encoder-lifecycle.c.h`,
//! the encoder callback and connection lifecycle decisions,
//! `libobs/obs-encoder-packet-ts.c.h`, the encoder packet timestamps,
//! `libobs/obs-encoder-group-reconfig.c.h`, the encoder group reconfigure
//! rules, `libobs/obs-encoder-gpu-rescale.c.h`, the encoder GPU rescale mix
//! decisions,
//! `libobs/obs-output-start.c.h`, the output start and begin-capture
//! decisions, `libobs/obs-output-begin.c.h`, the output begin-capture plan,
//! `libobs/obs-output-stop.c.h`, the output stop and
//! end-capture decisions, `libobs/obs-output-reconnect.c.h`, the output
//! reconnect policy, `libobs/obs-output-pause.c.h`, the output pause plan,
//! `libobs/obs-encoder-pause.c.h`, the encoder pause checks,
//! `libobs/obs-output-caption.c.h`, the output caption plan,
//! `libobs/obs-output-raw-audio-trim.c.h`, the raw output audio trim's
//! sample-rate conversions,
//! `libobs/obs-encoder-audio-start-frames.c.h`, the encoder audio start's
//! sample-rate conversions, `libobs/obs-output-conversion-setters.c.h`
//! with `libobs/obs-output-packet-callbacks.c.h`, the output conversion
//! setters and packet callback registration,
//! `libobs/obs-output-encoder-getters.c.h`, the output's first video and
//! indexed audio encoder getters, and `libobs/obs-output-update.c.h`, the
//! output settings update, and `libobs/obs-output-get-video-conversion.c.h`,
//! the output video conversion getter.
//!
//! [`delay`], [`interleave`], [`caption_text`], [`protocols`],
//! [`encoder_roi`], [`video_checks`], [`encoder_size`],
//! [`encoder_audio_start`], [`stop_stats`], [`raw_audio`], [`output_slots`], [`encoder_gpu_gates`], [`encoder_bind`], [`encoder_lifecycle`], [`encoder_packet_ts`], [`encoder_group_reconfig`], [`encoder_group_lifecycle`], [`encoder_init`], [`encoder_gpu_rescale`], [`output_start`], [`output_begin`], [`output_stop`], [`output_reconnect`], [`output_pause`], [`encoder_pause`], [`output_caption`], [`raw_audio_trim`], [`encoder_audio_start_frames`], [`output_conversion_callbacks`], [`output_reconnect_callback`], [`output_encoder_getters`], [`output_update`], [`video_conversion`] and [`encoder_audio_buffers`] are the safe cores: [`delay`] decides when a held
//! packet, start or stop leaves the delay queue, and what start, stop and
//! cleanup do to the output;
//! [`interleave`] queues an output's encoded packets until every track has
//! started, starts the tracks together at timestamp 0 and sends the packets
//! in `dts` order; [`caption_text`] wraps caption text into rows of 32
//! characters and pages of 15 rows; [`protocols`] counts the segments of a
//! service output's `;`-separated protocol list that equal a protocol and
//! walks the registered outputs to deliver each match's id;
//! [`encoder_roi`] decides which regions of interest an encoder stores and
//! scales them to its scaled size; [`video_checks`] picks an output's first
//! mixer, where its size comes from and its video conversion, checks that
//! it has what it needs to begin capturing, and clamps its congestion;
//! [`encoder_size`] fills an encoder's audio info from the mix, applies the
//! scaling cap to its video info, decides whether a scaled size is refused,
//! disabled or set, and where its width, height and sample rate come from;
//! [`encoder_audio_start`] decides when an encoder's audio starts against
//! its paired video (wait, truncate, clear or start from the buffer), the
//! pts steps, and the first refusal and divisor rule of the setters;
//! [`stop_stats`] decides the numbers and lines an output logs when it
//! stops (frames output, drawn, lagged and dropped, and their percentages);
//! [`raw_audio`] decides when a raw output takes, cuts, drops or holds an
//! audio packet against its video start, when its block loop sends a block
//! and with which timestamp, which mixes it connects, and which encoded
//! callback and delay an output starts with; [`output_slots`] finds an
//! output's first video and audio encoder, decides which encoder types,
//! indexes and mixers its setters take, which slots its getters and
//! preferred size reach, and when the encoder at index 0 takes the scaled
//! size; [`encoder_gpu_gates`] decides, for the GPU encode thread, the
//! frames skipped at its start, which frames each texture encoder takes
//! through its frame rate divisor, the keyed mutex key each encoder hands
//! on, the frame timing entry, when a frame goes back to the queue and at
//! which timestamp, and P010 or NV12 encode textures; [`encoder_bind`]
//! decides an encoder's audio type refusal, the timebase it takes from its
//! video or audio, whether it gets a frame rate divisor video, and when an
//! encoder initialized for an output that never started is shut down;
//! [`encoder_lifecycle`] decides when an encoder's first callback connects
//! it and its last disconnects it, whether a callback is new, the GPU
//! encode texture cap, the encoder group's counts (the divisor LCM start,
//! ready, the reset and the destroy when none is started), and whether the
//! SEI goes in front of the first keyframe; [`encoder_packet_ts`]
//! decides each packet's timebase, its DTS in microseconds, its time on
//! the system clock from the encoder's start and first packet, its time
//! after the pause offset, and its newest timing entry;
//! [`encoder_group_reconfig`] decides when new settings for an active
//! grouped encoder start a request or wait for the current one, on which
//! shared frame every encoder of the group applies them, the LCM of the
//! group's frame rate divisors and the reset of an idle group;
//! [`encoder_group_lifecycle`] creates an encoder group and decides
//! whether its destroy waits for the last started encoder to stop, and
//! the teardown order (each encoder's group cleared before its release,
//! then the list, the unlock, the mutex and the group); [`encoder_init`]
//! orders an encoder's setup: every mutex marked, the context, the six
//! mutexes (the first two recursive) up to the first failure, then the
//! defaults callbacks;
//! [`encoder_gpu_rescale`] decides whether an encoder encodes from an
//! encoder-only mix, the output that mix must have, whether a mix serves
//! it, and which mix a shutdown releases and when its last reference goes;
//! [`output_start`] decides
//! whether a start or a begin asks the service, when a delayed restart's
//! reference is dropped, which encoders an output initializes, and whether
//! a begin resets a raw output's audio and pairs the encoders;
//! [`output_begin`] decides each encoder's packet interval, the
//! interleaver's maximum batch size from those intervals, and which
//! encoders a begin pairs;
//! [`output_stop`] decides when a stop goes through the delay, which
//! encoders or raw connections an end of capture stops and with which
//! callback, whether it deactivates the service and cleans up the delay,
//! when restart references keep the delay, when an output that never
//! began shuts its encoders down, and when the end runs inline because
//! its thread could not be created;
//! [`output_reconnect`] decides each reconnect attempt's wait, when the
//! output gives up, whether reconnecting is on and whether a stop
//! reconnects;
//! [`output_pause`] decides whether an output can pause or already is in
//! the wanted state, whose pause records a pause locks and updates, the
//! pause time on the video frame grid, whether a record can start or end a
//! pause, and its end and offset; [`encoder_pause`] decides, for each video
//! frame and audio buffer of a paused encoder, whether it passes, is
//! dropped or cut, and where the encoder's pause ends; [`output_caption`]
//! decides which carrier a packet's codec gives its caption, whether a
//! packet of that priority takes one, the HEVC suffix SEI's header and
//! which CEA-608 pairs from the queue go into the caption;
//! [`raw_audio_trim`] gives the length at the sample rate of a raw output's
//! audio packet that starts before its video (0 at a zero rate, so the
//! packet is dropped) and turns the cut from its front into frames;
//! [`encoder_audio_start_frames`] gives an encoder's audio packet length and
//! its offset from the video's start in frames, at the sample rate.
//! [`output_conversion_callbacks`] decides which check rejects an output
//! conversion (no output, no conversion, an encoded output, an output
//! without that media) before the conversion is read or stored, where a
//! packet callback is registered (at the front) and which one a removal
//! takes (the first exact callback and parameter pair), and refuses a NULL
//! output to either packet callback setter.
//! [`output_reconnect_callback`] picks the reconnect callback and data an
//! output stores (no data without a callback) and refuses a NULL output.
//! [`output_encoder_getters`] builds the occupancy mask of an output's video
//! slots and picks the first occupied one, and bounds the audio index;
//! [`output_update`] merges the incoming settings before the type's update
//! callback, which runs only when the type has one;
//! [`video_conversion`] refuses an encoded or non-video output with that
//! flag's warning, then answers the set conversion with its missing axes
//! filled, the scaled conversion with the video's format, the default colour
//! space and range, or none (also for a scaled size without a video, #2127),
//! always as the output's own `video_conversion` address;
//! [`encoder_audio_buffers`] frees every one of an encoder's audio input
//! and output planes, allocates the active output planes, and sizes them
//! from the negotiated format and the plugin's frame size.
//! The C ABI shims live in [`ffi`]. Later units of `obs-output.c` join this
//! crate.

#![deny(unsafe_code)]

pub mod audio_encoder_worker;
pub mod caption_text;
pub mod delay;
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
pub mod info_lookup;
pub mod interleave;
pub mod output_active;
pub mod output_actual_start;
pub mod output_add_caption;
pub mod output_audio;
pub mod output_begin;
pub mod output_can_pause;
pub mod output_caption;
pub mod output_caption_queue;
pub mod output_caption_text1;
pub mod output_caption_text2;
pub mod output_congestion;
pub mod output_dup_last_error;
pub mod output_encoded_callback;
pub mod output_flags;
pub mod output_get_last_error;
pub mod output_get_name;
pub mod output_handler_getters;
pub mod output_identity;
pub mod output_initialize_encoders;
pub mod output_last_error;
pub mod output_log_frame_info;
pub mod output_mixer_getters;
pub mod output_module;
pub mod output_pause;
pub mod output_pause_bodies;
pub mod output_pause_queries;
pub mod output_prepare_audio;
pub mod output_protocols;
pub mod output_raw_audio_callback;
pub mod output_raw_audio_monitoring_callback;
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
pub mod output_supported_codecs;
pub mod output_type_info;
pub mod packet_fanout;
pub mod packet_reset;
pub mod profiler_enum;
pub mod protocols;
pub mod raw_audio;
pub mod raw_audio_trim;
pub mod service;
pub mod service_context_getters;
pub mod service_find;
pub mod service_module_lookup;
pub mod service_state;
pub mod service_weak_acquire;
pub mod service_weak_release;
pub mod stop_stats;
pub mod video_checks;
pub mod video_conversion;

#[allow(unsafe_code)]
pub mod ffi;

pub use delay::{
    Decision, DelayOutput, Entry, NS_PER_SEC, NullLog, OBS_OUTPUT_DELAY_PRESERVE,
    OBS_OUTPUT_ENCODED, SET_DELAY, Signal, active_delay_secs, pop_decision,
};

pub mod weak_encoder_identity;

pub mod output_total_bytes;
pub mod output_total_frames;

pub mod output_connect_time;

pub mod output_frames_dropped;

pub mod output_properties;

pub mod output_settings;
pub mod output_signal_reconnect;

pub mod output_mixer_setters;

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
