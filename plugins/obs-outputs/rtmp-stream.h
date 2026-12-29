#pragma once

#include <obs-module.h>
#include <util/platform.h>
#include <util/deque.h>
#include <util/dstr.h>
#include <util/threading.h>
#include <inttypes.h>
#include "librtmp/rtmp.h"
#include "librtmp/log.h"
#include "flv-mux.h"
#include "net-if.h"
#include "rtmp-send-result.h"
#include "rtmp-write-ring.h"
#include "shared/output-stop/output-stop.h"

#define do_log(level, format, ...) \
	blog(level, "[rtmp stream: '%s'] " format, obs_output_get_name(stream->output), ##__VA_ARGS__)

#define warn(format, ...) do_log(LOG_WARNING, format, ##__VA_ARGS__)
#define info(format, ...) do_log(LOG_INFO, format, ##__VA_ARGS__)
#define debug(format, ...) do_log(LOG_DEBUG, format, ##__VA_ARGS__)

#define OPT_DYN_BITRATE "dyn_bitrate"
#define OPT_DYN_BITRATE_INTERPOLATION_TABLE_DATA "interpolation_table_data"
#define OPT_DROP_THRESHOLD "drop_threshold_ms"
#define OPT_PFRAME_DROP_THRESHOLD "pframe_drop_threshold_ms"
#define OPT_MAX_SHUTDOWN_TIME_SEC "max_shutdown_time_sec"
#define OPT_BIND_IP "bind_ip"
#define OPT_IP_FAMILY "ip_family"
#define OPT_NEWSOCKETLOOP_ENABLED "new_socket_loop_enabled"
#define OPT_LOWLATENCY_ENABLED "low_latency_mode_enabled"
#define OPT_METADATA_MULTITRACK "metadata_multitrack"

//#define TEST_FRAMEDROPS
//#define TEST_FRAMEDROPS_WITH_BITRATE_SHORTCUTS

#ifdef TEST_FRAMEDROPS

#define DROPTEST_MAX_KBPS 3000
#define DROPTEST_MAX_BYTES (DROPTEST_MAX_KBPS * 1000 / 8)

struct droptest_info {
	uint64_t ts;
	size_t size;
};
#endif

struct dbr_frame {
	uint64_t send_beg;
	uint64_t send_end;
	size_t size;
};

struct dbr_interpolation_point {
	long bitrates[MAX_OUTPUT_VIDEO_ENCODERS];
};

/* Why an RTMPS connect failed, for the frontend's RTMP fallback
 * (obs-rust/obs-studio#2205). */
enum rtmp_tls_failure {
	RTMP_TLS_FAILURE_NONE,            /* none, or a connection failure */
	RTMP_TLS_FAILURE_CERT_UNVERIFIED, /* the server's certificate */
	RTMP_TLS_FAILURE_NO_ROOT_CERTS,   /* no trusted root certificates */
};

struct rtmp_stream {
	obs_output_t *output;

	pthread_mutex_t packets_mutex;
	struct deque packets;
	bool sent_headers;

	bool got_first_packet;
	int64_t start_dts_offset;

	volatile bool connecting;
	pthread_t connect_thread;
	/* Set when connect_thread is created; cleared once it is joined. The
	 * thread never detaches itself (join_connect_thread()). */
	bool connect_thread_joinable;

	volatile bool active;
	volatile bool disconnected;
	volatile bool encode_error;
	/* The encoder that has no usable header data, NULL if all have. Only
	 * the send thread uses it. */
	const obs_encoder_t *encoder_without_header;
	pthread_t send_thread;

	int max_shutdown_time_sec;

	os_sem_t *send_sem;
	os_event_t *stop_event;
	uint64_t stop_ts;
	struct output_stop stop_state; /* #14320: trailing B-frames at stop */
	uint64_t shutdown_timeout_ts;

	struct dstr path, key;
	struct dstr username, password;
	struct dstr encoder_name;
	struct dstr bind_ip;
	socklen_t addrlen_hint; /* hint IPv4 vs IPv6 */

	/* frame drop variables */
	int64_t drop_threshold_usec;
	int64_t pframe_drop_threshold_usec;
	int min_priority;
	float congestion;

	int64_t last_dts_usec;

	uint64_t total_bytes_sent;
	int dropped_frames;

#ifdef TEST_FRAMEDROPS
	struct deque droptest_info;
	uint64_t droptest_last_key_check;
	size_t droptest_max;
	size_t droptest_size;
#endif

	pthread_mutex_t dbr_mutex;
	struct deque dbr_frames;
	size_t dbr_data_size;
	uint64_t dbr_inc_timeout;
	long audio_bitrate;
	long dbr_est_bitrate;
	long dbr_orig_bitrate;
	long dbr_prev_bitrate;
	long dbr_cur_bitrate;
	long dbr_inc_bitrate;
	bool dbr_enabled;
	DARRAY(struct dbr_interpolation_point) dbr_interpolation_table;
	bool dbr_default_table;
	/* The video encoders' bitrates as dynamic bitrate last left them, to
	 * notice a bitrate the user changed while live. */
	long dbr_enc_bitrates[MAX_OUTPUT_VIDEO_ENCODERS];

	enum audio_id_t audio_codec[MAX_OUTPUT_AUDIO_ENCODERS];
	enum video_id_t video_codec[MAX_OUTPUT_VIDEO_ENCODERS];

	RTMP rtmp;

	bool new_socket_loop;

	/* Why the last connect's TLS handshake failed (rtmp_tls_failure). */
	enum rtmp_tls_failure tls_failure;
	bool low_latency_mode;
	bool disable_send_window_optimization;
	bool socket_thread_active;
	pthread_t socket_thread;
	/* Fixed-capacity ring of bytes waiting on the socket (#7453): dequeue
	 * advances read_pos in O(1) instead of shifting the whole backlog, and
	 * the send runs outside write_buf_mutex. */
	struct rtmp_write_ring write_ring;
	/* The length of the TLS record in flight, repeated on a WANT_WRITE retry
	 * (#2220). Zero between records. */
	struct rtmp_send_retry send_retry;
	pthread_mutex_t write_buf_mutex;
	os_event_t *buffer_space_available_event;
	os_event_t *buffer_has_data_event;
	os_event_t *socket_available_event;
	os_event_t *send_thread_signaled_exit;
};

#include "color-enums.h"
