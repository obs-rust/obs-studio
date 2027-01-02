#pragma once

#include <obs-module.h>
#include <obs-hotkey.h>
#include <util/deque.h>
#include <util/darray.h>
#include <util/dstr.h>
#include <util/pipe.h>
#include <util/platform.h>
#include <util/threading.h>
#include "shared/output-stop/output-stop.h"

typedef DARRAY(struct encoder_packet) mux_packets_t;

/* How the HLS output ends, the more urgent the later. */
enum hls_end {
	HLS_END_NONE,
	HLS_END_FINISH,  /* write what is queued, within a limit */
	HLS_END_DISCARD, /* a forced stop */
	HLS_END_CLOSE,   /* a discard that reports nothing: restart or destroy */
};

struct ffmpeg_muxer {
	struct mux_writer *writer;
	obs_output_t *output;
	os_process_pipe_t *pipe;
	int64_t stop_ts;
	struct output_stop stop_state; /* #14320: trailing B-frames at stop */
	uint64_t total_bytes;
	bool sent_headers;
	volatile bool active;
	volatile bool capturing;
	volatile bool stopping;
	struct dstr path;
	struct dstr printable_path;
	struct dstr muxer_settings;
	struct dstr stream_key;

	/* replay buffer and split file */
	int64_t cur_size;
	int64_t cur_time;
	int64_t max_size;
	int64_t max_time;

	/* replay buffer */
	/* Microsecond timestamp of the pending replay save request. Requests with
	 * the same timestamp coalesce; this is not a per-keypress sequence. */
	volatile int64_t save_ts;
	int keyframes;
	obs_hotkey_id hotkey;
	volatile bool muxing;
	mux_packets_t mux_packets;
	/* Header and data of one packet, sent in one pipe write (#3211). */
	DARRAY(uint8_t) packet_buf;

	/* split file */
	bool found_video;
	bool found_audio[MAX_AUDIO_MIXES];
	int64_t video_pts_offset;
	int64_t audio_dts_offsets[MAX_AUDIO_MIXES];
	volatile bool manual_split;

	/* these are accessed both by replay buffer and by HLS */
	pthread_t mux_thread;
	bool mux_thread_joinable;
	struct deque packets;

	/* HLS only */
	int keyint_sec;
	pthread_mutex_t write_mutex;
	os_sem_t *write_sem;
	/* Under write_mutex: how the output ends, its error, and how long the queue may
	 * take. The write thread does it and reports it (#8440). */
	enum hls_end hls_end;
	int hls_code;
	uint64_t hls_deadline;
	bool is_hls;
	int dropped_frames;
	int min_priority;
	int64_t last_dts_usec;

	bool is_network;
	bool split_file;
	bool allow_overwrite;
};

bool stopping(struct ffmpeg_muxer *stream);
bool active(struct ffmpeg_muxer *stream);
void start_pipe(struct ffmpeg_muxer *stream, const char *path);
bool write_packet(struct ffmpeg_muxer *stream, struct encoder_packet *packet);
bool send_headers(struct ffmpeg_muxer *stream);
void ffmpeg_mux_stop(void *data, uint64_t ts);
uint64_t ffmpeg_mux_total_bytes(void *data);
void replay_buffer_sort_packets(mux_packets_t *packets);
