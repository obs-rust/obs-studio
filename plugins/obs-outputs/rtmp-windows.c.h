#include "plugins/obs-outputs/build/obs-outputs-windows.pch.h"

#ifdef _WIN32

static void fatal_sock_shutdown(struct rtmp_stream *stream)
{
	closesocket(stream->rtmp.m_sb.sb_socket);
	stream->rtmp.m_sb.sb_socket = INVALID_SOCKET;
	pthread_mutex_lock(&stream->write_buf_mutex);
	rtmp_write_ring_reset(&stream->write_ring);
	pthread_mutex_unlock(&stream->write_buf_mutex);
	os_event_signal(stream->buffer_space_available_event);
}

/* Snapshot the ring backlog under the producer mutex: the enqueue path
 * mutates len and capacity concurrently, and both are size_t, so the
 * diagnostics read them locked and print %zu (#7514 review). */
static void write_ring_backlog_snapshot(struct rtmp_stream *stream, size_t *len, size_t *capacity)
{
	pthread_mutex_lock(&stream->write_buf_mutex);
	*len = stream->write_ring.len;
	*capacity = stream->write_ring.capacity;
	pthread_mutex_unlock(&stream->write_buf_mutex);
}

static bool socket_event(struct rtmp_stream *stream, bool *can_write, uint64_t last_send_time)
{
	WSANETWORKEVENTS net_events;
	bool success;

	success = !WSAEnumNetworkEvents(stream->rtmp.m_sb.sb_socket, NULL, &net_events);
	if (!success) {
		blog(LOG_ERROR,
		     "socket_thread_windows: Aborting due to "
		     "WSAEnumNetworkEvents failure, %d",
		     WSAGetLastError());
		fatal_sock_shutdown(stream);
		return false;
	}

	if (net_events.lNetworkEvents & FD_WRITE)
		*can_write = true;

	if (net_events.lNetworkEvents & FD_CLOSE) {
		size_t ring_len;
		size_t ring_capacity;

		write_ring_backlog_snapshot(stream, &ring_len, &ring_capacity);

		if (last_send_time) {
			/* Keep the existing modulo-2^32 diagnostic interval. */
			uint32_t diff = (uint32_t)(((os_gettime_ns() / 1000000) - last_send_time) & UINT32_MAX);

			blog(LOG_ERROR,
			     "socket_thread_windows: Received "
			     "FD_CLOSE, %u ms since last send "
			     "(buffer: %zu / %zu)",
			     diff, ring_len, ring_capacity);
		}

		if (os_event_try(stream->stop_event) != EAGAIN)
			blog(LOG_ERROR,
			     "socket_thread_windows: Aborting due "
			     "to FD_CLOSE during shutdown, "
			     "%zu bytes lost, error %d",
			     ring_len, net_events.iErrorCode[FD_CLOSE_BIT]);
		else
			blog(LOG_ERROR,
			     "socket_thread_windows: Aborting due "
			     "to FD_CLOSE, error %d",
			     net_events.iErrorCode[FD_CLOSE_BIT]);

		fatal_sock_shutdown(stream);
		return false;
	}

	if (net_events.lNetworkEvents & FD_READ) {
		char discard[16384];
		int err_code = 0;
		bool read_failed = false;
		/* The new socket loop ignores what the server sends, but over TLS a
		 * read is also how the handshake and renegotiation make progress, so
		 * it has to go through the session (mbedtls_ssl_read() on sb_ssl)
		 * rather than a raw recv() (#2220). */
		bool tls = stream->rtmp.m_sb.sb_ssl != NULL;

		for (;;) {
			int ret = tls ? TLS_read(stream->rtmp.m_sb.sb_ssl, discard, sizeof(discard))
				      : recv(stream->rtmp.m_sb.sb_socket, discard, sizeof(discard), 0);

			if (ret > 0)
				continue;

			if (tls) {
				/* The session is drained when it wants to read or
				 * write again; anything else ends the stream. */
				if (!rtmp_send_action_of(rtmp_send_result_of(ret, false)).fatal)
					break;

				err_code = ret;
				read_failed = true;
			} else if (ret == -1) {
				err_code = WSAGetLastError();
				if (err_code == WSAEWOULDBLOCK)
					break;

				read_failed = true;
			} else {
				err_code = 0;
				read_failed = true;
			}

			if (read_failed) {
				blog(LOG_ERROR,
				     "socket_thread_windows: "
				     "Socket error, recv() returned "
				     "%d, GetLastError() %d",
				     ret, err_code);
				stream->rtmp.last_error_code = err_code;
				fatal_sock_shutdown(stream);
				return false;
			}
		}
	}

	return true;
}

static void ideal_send_backlog_event(struct rtmp_stream *stream)
{
	ULONG ideal_send_backlog;
	int ret;

	ret = idealsendbacklogquery(stream->rtmp.m_sb.sb_socket, &ideal_send_backlog);
	if (ret == 0) {
		int cur_tcp_bufsize;
		int size = sizeof(cur_tcp_bufsize);

		ret = getsockopt(stream->rtmp.m_sb.sb_socket, SOL_SOCKET, SO_SNDBUF, (char *)&cur_tcp_bufsize, &size);
		if (ret == 0) {
			if (cur_tcp_bufsize < (int)ideal_send_backlog) {
				int bufsize = (int)ideal_send_backlog;
				setsockopt(stream->rtmp.m_sb.sb_socket, SOL_SOCKET, SO_SNDBUF, (const char *)&bufsize,
					   sizeof(bufsize));

				size_t ring_len;
				size_t ring_capacity;

				write_ring_backlog_snapshot(stream, &ring_len, &ring_capacity);

				blog(LOG_INFO,
				     "socket_thread_windows: "
				     "Increasing send buffer to "
				     "ISB %lu (buffer: %zu / %zu)",
				     ideal_send_backlog, ring_len, ring_capacity);
			}
		} else {
			blog(LOG_ERROR,
			     "socket_thread_windows: Got "
			     "send_backlog_event but "
			     "getsockopt() returned %d",
			     WSAGetLastError());
		}
	} else {
		blog(LOG_ERROR,
		     "socket_thread_windows: Got "
		     "send_backlog_event but WSAIoctl() "
		     "returned %d",
		     WSAGetLastError());
	}
}

enum data_ret { RET_BREAK, RET_FATAL, RET_CONTINUE };

static enum data_ret write_data(struct rtmp_stream *stream, bool *can_write, uint64_t *last_send_time,
				size_t latency_packet_size, uint32_t delay_time)
{
	bool exit_loop = false;

	pthread_mutex_lock(&stream->write_buf_mutex);

	if (!stream->write_ring.len) {
		/* this is now an expected occasional condition due to use of
		 * auto-reset events, we could end up emptying the buffer as
		 * it's filled in a previous loop cycle, especially if using
		 * low latency mode. */
		pthread_mutex_unlock(&stream->write_buf_mutex);
		/* blog(LOG_DEBUG, "socket_thread_windows: Trying to send, "
				"but no data available"); */
		return RET_BREAK;
	}

	size_t send_len = stream->low_latency_mode ? min(latency_packet_size, stream->write_ring.len)
						   : stream->write_ring.len;
	int ret;
	enum rtmp_send_result send_result;

	/* A retry after WANT_WRITE repeats the length of the call still in
	 * flight, even though the buffer has grown since (#2220). */
	send_len = rtmp_send_retry_length(&stream->send_retry, send_len);

	/* Contiguous slice at read_pos, clamped to the ring end (#7453). The
	 * send runs outside write_buf_mutex: read_pos does not advance until
	 * RTMP_SEND_WROTE, so a WANT_WRITE retry repeats the same pointer and
	 * length. */
	const uint8_t *send_buf;
	send_buf = rtmp_write_ring_slice(&stream->write_ring, send_len, &send_len);

	pthread_mutex_unlock(&stream->write_buf_mutex);

	ret = RTMPSockBuf_Send(&stream->rtmp.m_sb, (const char *)send_buf, (int)send_len);
	send_result = rtmp_send_result_of(ret, ret == -1 && WSAGetLastError() == WSAEWOULDBLOCK);

	if (send_result == RTMP_SEND_WROTE) {
		rtmp_send_retry_done(&stream->send_retry);
		/* RTMP_SEND_WROTE requires ret > 0, so it fits size_t unchanged. */
		size_t written = (size_t)ret;

		pthread_mutex_lock(&stream->write_buf_mutex);
		rtmp_write_ring_advance(&stream->write_ring, written);
		/* finish writing for now */
		exit_loop = stream->write_ring.len <= 1000;
		pthread_mutex_unlock(&stream->write_buf_mutex);

		*last_send_time = os_gettime_ns() / 1000000;

		os_event_signal(stream->buffer_space_available_event);
	} else if (!rtmp_send_action_of(send_result).fatal) {
		/* The transport is full, or TLS wants a read first: wait for
		 * the socket event instead of spinning (#2220). */
		*can_write = false;
		return RET_BREAK;
	} else {
		/* connection closed, or connection was aborted /
		 * socket closed / etc, that's a fatal error. */
		int err_code = ret;

		if (stream->rtmp.m_sb.sb_ssl) {
			char err_buf[128];

			blog(LOG_ERROR,
			     "socket_thread_windows: "
			     "TLS error, send() returned %d (%s)",
			     ret, rtmp_send_tls_error_text(ret, err_buf, sizeof(err_buf)));
		} else {
			if (ret == -1)
				err_code = WSAGetLastError();

			blog(LOG_ERROR,
			     "socket_thread_windows: "
			     "Socket error, send() returned %d, "
			     "GetLastError() %d",
			     ret, err_code);
		}

		stream->rtmp.last_error_code = err_code;
		fatal_sock_shutdown(stream);
		return RET_FATAL;
	}

	if (delay_time)
		os_sleep_ms(delay_time);

	return exit_loop ? RET_BREAK : RET_CONTINUE;
}

#define LATENCY_FACTOR 20

static inline void socket_thread_windows_internal(struct rtmp_stream *stream)
{
	bool can_write = false;

	uint32_t delay_time;
	size_t latency_packet_size;
	uint64_t last_send_time = 0;

	HANDLE send_backlog_event;
	OVERLAPPED send_backlog_overlapped;

	SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);

	WSAEventSelect(stream->rtmp.m_sb.sb_socket, stream->socket_available_event, FD_READ | FD_WRITE | FD_CLOSE);

	send_backlog_event = CreateEvent(NULL, true, false, NULL);

	if (stream->low_latency_mode) {
		delay_time = 1000 / LATENCY_FACTOR;
		latency_packet_size = stream->write_ring.capacity / (LATENCY_FACTOR - 2);
	} else {
		latency_packet_size = stream->write_ring.capacity;
		delay_time = 0;
	}

	if (!stream->disable_send_window_optimization) {
		memset(&send_backlog_overlapped, 0, sizeof(send_backlog_overlapped));
		send_backlog_overlapped.hEvent = send_backlog_event;
		idealsendbacklognotify(stream->rtmp.m_sb.sb_socket, &send_backlog_overlapped, NULL);
	} else {
		blog(LOG_INFO, "socket_thread_windows: Send window "
			       "optimization disabled by user.");
	}

	HANDLE objs[3];

	objs[0] = stream->socket_available_event;
	objs[1] = stream->buffer_has_data_event;
	objs[2] = send_backlog_event;

	for (;;) {
		if (os_event_try(stream->send_thread_signaled_exit) != EAGAIN) {
			pthread_mutex_lock(&stream->write_buf_mutex);
			if (stream->write_ring.len == 0) {
				//blog(LOG_DEBUG, "Exiting on empty buffer");
				pthread_mutex_unlock(&stream->write_buf_mutex);
				os_event_reset(stream->send_thread_signaled_exit);
				break;
			}

			pthread_mutex_unlock(&stream->write_buf_mutex);
		}

		DWORD status = WaitForMultipleObjects(3, objs, false, INFINITE);
		if (status == WAIT_ABANDONED || status == WAIT_FAILED) {
			blog(LOG_ERROR, "socket_thread_windows: Aborting due "
					"to WaitForMultipleObjects failure");
			fatal_sock_shutdown(stream);
			return;
		}

		if (status == WAIT_OBJECT_0) {
			/* Socket event */
			if (!socket_event(stream, &can_write, last_send_time))
				return;

		} else if (status == WAIT_OBJECT_0 + 2) {
			/* Ideal send backlog event */
			ideal_send_backlog_event(stream);

			ResetEvent(send_backlog_event);
			idealsendbacklognotify(stream->rtmp.m_sb.sb_socket, &send_backlog_overlapped, NULL);
			continue;
		}

		if (can_write) {
			for (;;) {
				enum data_ret ret = write_data(stream, &can_write, &last_send_time, latency_packet_size,
							       delay_time);

				switch (ret) {
				case RET_BREAK:
					goto exit_write_loop;
				case RET_FATAL:
					return;
				case RET_CONTINUE:;
				}
			}
		}
	exit_write_loop:;
	}

	if (stream->rtmp.m_sb.sb_socket != INVALID_SOCKET)
		WSAEventSelect(stream->rtmp.m_sb.sb_socket, stream->socket_available_event, 0);

	blog(LOG_INFO, "socket_thread_windows: Normal exit");
}

void *socket_thread_windows(void *data)
{
	struct rtmp_stream *stream = data;
	socket_thread_windows_internal(stream);
	return NULL;
}
#endif

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef LATENCY_FACTOR
