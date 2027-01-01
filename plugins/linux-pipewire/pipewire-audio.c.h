/* pipewire-audio.c.h
 *
 * Native zero-copy PipeWire audio capture and multi-channel monitoring output
 * using SPA_DATA_MemFd shared buffers, PW_KEY_NODE_LATENCY quanta, and
 * planar f32 (SPA_AUDIO_FORMAT_F32P) pass-through (#6353).
 *
 * Copyright (C) 2026 by the obs-rust contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 2 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <http://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: GPL-2.0-or-later
 */

#include "plugins/linux-pipewire/build/linux-pipewire-nix.pch.h"

enum {
	PW_AUDIO_RING_CAPACITY_FRAMES = 32768,
	PW_AUDIO_CHUNK_FRAMES = 512,
	PW_AUDIO_DEFAULT_QUANTUM = 128,
	PW_AUDIO_DEFAULT_RATE = 48000,
	/* PipeWire's default.clock.quantum-limit */
	PW_AUDIO_MAX_SERVER_QUANTUM = 8192,
};

static enum speaker_layout pw_audio_channels_to_speakers(uint32_t channels)
{
	switch (channels) {
	case 1:
		return SPEAKERS_MONO;
	case 2:
		return SPEAKERS_STEREO;
	case 3:
		return SPEAKERS_2POINT1;
	case 4:
		return SPEAKERS_4POINT0;
	case 5:
		return SPEAKERS_4POINT1;
	case 6:
		return SPEAKERS_5POINT1;
	case 8:
		return SPEAKERS_7POINT1;
	default:
		return SPEAKERS_UNKNOWN;
	}
}

static uint32_t pw_audio_clamp_quantum(int64_t raw)
{
	switch (raw) {
	case 32:
	case 64:
	case 128:
	case 256:
	case 512:
	case 1024:
		return (uint32_t)raw;
	default:
		return PW_AUDIO_DEFAULT_QUANTUM;
	}
}

/* ------------------------------------------------------------------------- */
/* PipeWire zero-copy audio capture source                                   */
/* ------------------------------------------------------------------------- */

struct pw_audio_capture {
	obs_source_t *source;

	char *device_id;
	uint32_t channels;
	uint32_t sample_rate;
	uint32_t quantum;

	struct pw_thread_loop *loop;
	struct pw_stream *stream;
	struct spa_audio_info_raw negotiated;
	volatile bool negotiated_planar;
	volatile long negotiated_rate;
	volatile long negotiated_channels;
	volatile long negotiated_src_channels;

	struct spsc_fifo rt_rings[MAX_AUDIO_CHANNELS];
	uint64_t rt_last_timestamp;
	volatile long rt_overruns;
	volatile bool rt_running;
	os_sem_t *rt_sem;
	pthread_t consumer_thread;
	bool consumer_started;
};

static uint64_t pw_audio_chunk_timestamp_ns(uint64_t end_ts, uint64_t remaining_frames, uint32_t sample_rate)
{
	if (sample_rate == 0)
		return end_ts;
	const uint64_t remaining_ns = util_mul_div64(remaining_frames, 1000000000ULL, (uint64_t)sample_rate);
	return end_ts >= remaining_ns ? end_ts - remaining_ns : 0ULL;
}

_Static_assert(OBS_PIPEWIRE_MAX_AUDIO_CHANNELS == MAX_AUDIO_CHANNELS, "pipewire-helpers.h");

/* What the server says about the first blocks of a buffer. It can write to a
 * chunk at any time, so each value is read once, and what was checked is what
 * is used. */
static uint32_t pw_audio_blocks(const struct spa_buffer *buf, struct obs_pipewire_block blocks[MAX_AUDIO_CHANNELS])
{
	const uint32_t n_blocks = SPA_MIN(buf->n_datas, (uint32_t)MAX_AUDIO_CHANNELS);

	for (uint32_t i = 0; i < n_blocks; i++) {
		const struct spa_data *d = &buf->datas[i];
		const struct spa_chunk *chunk = d->chunk;

		blocks[i] = (struct obs_pipewire_block){
			.maxsize = d->maxsize,
			.has_data = d->data != NULL,
			.has_chunk = chunk != NULL,
		};
		if (chunk) {
			blocks[i].offset = chunk->offset;
			blocks[i].size = chunk->size;
			blocks[i].stride = chunk->stride;
		}
	}
	return n_blocks;
}

/* Where the samples a capture reads are (pipewire-helpers.h): every block it
 * reads is mapped and holds them. */
static bool pw_audio_layout(const struct spa_buffer *buf, uint32_t ch, uint32_t src_ch, bool planar,
			    struct obs_pipewire_audio_layout *layout)
{
	if (!buf)
		return false;
	struct obs_pipewire_block blocks[MAX_AUDIO_CHANNELS];
	const uint32_t n_blocks = pw_audio_blocks(buf, blocks);
	const struct obs_pipewire_audio_capture capture = {ch, src_ch, planar};
	return obs_pipewire_audio_capture_layout(&capture, blocks, n_blocks, layout);
}

static void pw_capture_on_param_changed(void *userdata, uint32_t id, const struct spa_pod *param)
{
	struct pw_audio_capture *cap = userdata;
	if (!cap || !param || id != SPA_PARAM_Format)
		return;

	struct spa_audio_info_raw info;
	memset(&info, 0, sizeof(info));
	if (spa_format_audio_raw_parse(param, &info) < 0)
		return;

	cap->negotiated = info;
	const uint32_t max_ch = (cap->channels > 0 && cap->channels <= MAX_AUDIO_CHANNELS) ? cap->channels
											   : MAX_AUDIO_CHANNELS;
	const uint32_t ch = info.channels > max_ch ? max_ch : info.channels;
	const uint32_t src_ch = info.channels;
	os_atomic_set_bool(&cap->negotiated_planar, info.format == SPA_AUDIO_FORMAT_F32P);
	os_atomic_set_long(&cap->negotiated_channels, (long)ch);
	os_atomic_set_long(&cap->negotiated_src_channels, (long)src_ch);
	os_atomic_set_long(&cap->negotiated_rate, (long)info.rate);

	uint8_t pod_buf[512];
	struct spa_pod_builder b = SPA_POD_BUILDER_INIT(pod_buf, (uint32_t)sizeof(pod_buf));
	const uint32_t wire_ch = src_ch > 0 ? src_ch : 1u;
	const int32_t blocks = (info.format == SPA_AUDIO_FORMAT_F32P && src_ch > 0) ? (int32_t)src_ch : 1;
	const int32_t stride = (info.format == SPA_AUDIO_FORMAT_F32P) ? (int32_t)sizeof(float)
								      : (int32_t)(sizeof(float) * wire_ch);
	/* The server decides how many frames it hands over at once, not
	 * cap->quantum. PipeWire 1.6 crashes in its data thread when a capture's
	 * buffers are smaller than that (#7669). The latency depends on
	 * PW_KEY_NODE_LATENCY, not on this size. */
	const int32_t min_size = 32 * stride;
	const int32_t max_size = PW_AUDIO_MAX_SERVER_QUANTUM * stride;
	const int32_t data_types = (int32_t)((1u << SPA_DATA_MemFd) | (1u << SPA_DATA_MemPtr));

	const struct spa_pod *params[1];
	params[0] = spa_pod_builder_add_object(&b, SPA_TYPE_OBJECT_ParamBuffers, SPA_PARAM_Buffers,
					       SPA_PARAM_BUFFERS_buffers, SPA_POD_CHOICE_RANGE_Int(4, 2, 16),
					       SPA_PARAM_BUFFERS_blocks, SPA_POD_Int(blocks), SPA_PARAM_BUFFERS_size,
					       SPA_POD_CHOICE_RANGE_Int(max_size, min_size, max_size),
					       SPA_PARAM_BUFFERS_stride, SPA_POD_Int(stride),
					       SPA_PARAM_BUFFERS_dataType, SPA_POD_CHOICE_FLAGS_Int(data_types));
	pw_stream_update_params(cap->stream, params, 1);
}

/* Runs directly on PipeWire's RT data thread (PW_STREAM_FLAG_RT_PROCESS):
 * zero locks, zero heap allocations, zero blog(), zero obs_source_output_audio(). */
static void pw_capture_on_process(void *userdata)
{
	struct pw_audio_capture *cap = userdata;
	if (!cap || !cap->stream)
		return;

	struct pw_buffer *b = pw_stream_dequeue_buffer(cap->stream);
	if (!b)
		return;

	if (!os_atomic_load_bool(&cap->rt_running)) {
		pw_stream_queue_buffer(cap->stream, b);
		return;
	}

	struct spa_buffer *buf = b->buffer;
	const uint32_t max_ch = (cap->channels > 0 && cap->channels <= MAX_AUDIO_CHANNELS) ? cap->channels
											   : MAX_AUDIO_CHANNELS;
	uint32_t ch = (uint32_t)os_atomic_load_long(&cap->negotiated_channels);
	if (ch > max_ch)
		ch = max_ch;
	const uint32_t raw_src_ch = (uint32_t)os_atomic_load_long(&cap->negotiated_src_channels);
	const uint32_t src_ch = raw_src_ch >= ch ? raw_src_ch : ch;
	const uint32_t rate = (uint32_t)os_atomic_load_long(&cap->negotiated_rate);
	const bool planar = os_atomic_load_bool(&cap->negotiated_planar);

	struct obs_pipewire_audio_layout layout;
	if (ch == 0 || rate == 0 || !pw_audio_layout(buf, ch, src_ch, planar, &layout)) {
		pw_stream_queue_buffer(cap->stream, b);
		return;
	}

	const uint64_t now = os_gettime_ns();
	const uint32_t frames = layout.frames;
	long min_writable = PW_AUDIO_RING_CAPACITY_FRAMES;
	for (uint32_t i = 0; i < ch; ++i) {
		const long w = spsc_fifo_writable_frames(&cap->rt_rings[i]);
		if (w < min_writable)
			min_writable = w;
	}

	if ((long)frames > min_writable) {
		os_atomic_inc_long(&cap->rt_overruns);
	} else if (layout.planar) {
		for (uint32_t i = 0; i < ch; ++i) {
			const uint8_t *base = (const uint8_t *)buf->datas[i].data;
			spsc_fifo_write(&cap->rt_rings[i], (const float *)(base + layout.offset[i]), (long)frames);
		}
		__atomic_store_n(&cap->rt_last_timestamp, now, __ATOMIC_RELEASE);
		if (cap->rt_sem)
			os_sem_post(cap->rt_sem);
	} else {
		const uint8_t *base = (const uint8_t *)buf->datas[0].data;
		const float *interleaved = (const float *)(base + layout.offset[0]);
		float scratch[PW_AUDIO_CHUNK_FRAMES];
		uint32_t offset_frames = 0;
		while (offset_frames < frames) {
			const uint32_t step = (frames - offset_frames) > PW_AUDIO_CHUNK_FRAMES
						      ? PW_AUDIO_CHUNK_FRAMES
						      : (frames - offset_frames);
			for (uint32_t i = 0; i < ch; ++i) {
				for (uint32_t f = 0; f < step; ++f) {
					scratch[f] = interleaved[(size_t)(offset_frames + f) * src_ch + i];
				}
				spsc_fifo_write(&cap->rt_rings[i], scratch, (long)step);
			}
			offset_frames += step;
		}
		__atomic_store_n(&cap->rt_last_timestamp, now, __ATOMIC_RELEASE);
		if (cap->rt_sem)
			os_sem_post(cap->rt_sem);
	}

	pw_stream_queue_buffer(cap->stream, b);
}

static const struct pw_stream_events pw_capture_stream_events = {
	PW_VERSION_STREAM_EVENTS,
	.param_changed = pw_capture_on_param_changed,
	.process = pw_capture_on_process,
};

static void *pw_capture_consumer_thread(void *arg)
{
	struct pw_audio_capture *cap = arg;
	float planes[MAX_AUDIO_CHANNELS][PW_AUDIO_CHUNK_FRAMES];
	uint64_t prev_anchor_end_ts = 0;
	uint64_t last_chunk_ts = 0;
	uint64_t next_expected_ts = 0;
	bool has_emitted = false;

	os_set_thread_name("linux-pipewire: audio consumer");

	while (os_atomic_load_bool(&cap->rt_running)) {
		if (cap->rt_sem)
			os_sem_wait(cap->rt_sem);
		if (!os_atomic_load_bool(&cap->rt_running))
			break;

		const uint32_t max_ch = (cap->channels > 0 && cap->channels <= MAX_AUDIO_CHANNELS) ? cap->channels
												   : MAX_AUDIO_CHANNELS;
		uint32_t ch = (uint32_t)os_atomic_load_long(&cap->negotiated_channels);
		if (ch > max_ch)
			ch = max_ch;
		const uint32_t rate = (uint32_t)os_atomic_load_long(&cap->negotiated_rate);
		if (ch == 0 || ch > MAX_AUDIO_CHANNELS || rate == 0)
			continue;

		for (;;) {
			uint64_t end_ts = 0;
			long batch_avail = 0;
			for (int attempt = 0; attempt < 4; ++attempt) {
				end_ts = __atomic_load_n(&cap->rt_last_timestamp, __ATOMIC_ACQUIRE);
				long avail = LONG_MAX;
				for (uint32_t i = 0; i < ch; ++i) {
					const long r = spsc_fifo_readable_frames(&cap->rt_rings[i]);
					if (r < avail)
						avail = r;
				}
				batch_avail = avail == LONG_MAX ? 0 : avail;
				if (batch_avail <= 0)
					break;
				if (__atomic_load_n(&cap->rt_last_timestamp, __ATOMIC_ACQUIRE) == end_ts)
					break;
			}
			if (batch_avail <= 0)
				break;

			const bool stale_anchor = has_emitted && end_ts == prev_anchor_end_ts;
			long remaining = batch_avail;
			while (remaining > 0) {
				const long chunk_frames = remaining > PW_AUDIO_CHUNK_FRAMES ? PW_AUDIO_CHUNK_FRAMES
											    : remaining;
				uint64_t chunk_ts =
					stale_anchor ? next_expected_ts
						     : pw_audio_chunk_timestamp_ns(end_ts, (uint64_t)remaining, rate);
				if (has_emitted && chunk_ts <= last_chunk_ts)
					chunk_ts = next_expected_ts;

				struct obs_source_audio out;
				memset(&out, 0, sizeof(out));
				out.speakers = pw_audio_channels_to_speakers(ch);
				out.samples_per_sec = rate;
				out.format = AUDIO_FORMAT_FLOAT_PLANAR;
				out.frames = (uint32_t)chunk_frames;
				out.timestamp = chunk_ts;

				for (uint32_t i = 0; i < ch; ++i) {
					spsc_fifo_read(&cap->rt_rings[i], planes[i], chunk_frames);
					out.data[i] = (uint8_t *)planes[i];
				}

				obs_source_output_audio(cap->source, &out);

				last_chunk_ts = chunk_ts;
				next_expected_ts = chunk_ts + util_mul_div64((uint64_t)chunk_frames, 1000000000ULL,
									     (uint64_t)rate);
				has_emitted = true;
				remaining -= chunk_frames;
			}
			prev_anchor_end_ts = end_ts;
		}

		const long overruns = os_atomic_load_long(&cap->rt_overruns);
		if (overruns > 0) {
			os_atomic_set_long(&cap->rt_overruns, 0);
			blog(LOG_WARNING, "[pipewire-audio] capture ring overrun (%ldx)", overruns);
		}
	}
	return NULL;
}

static void pw_capture_stop_stream(struct pw_audio_capture *cap)
{
	if (cap->loop)
		pw_thread_loop_lock(cap->loop);

	os_atomic_set_bool(&cap->rt_running, false);
	if (cap->stream) {
		pw_stream_destroy(cap->stream);
		cap->stream = NULL;
	}

	if (cap->loop) {
		pw_thread_loop_unlock(cap->loop);
		pw_thread_loop_stop(cap->loop);
		pw_thread_loop_destroy(cap->loop);
		cap->loop = NULL;
	}

	if (cap->consumer_started) {
		if (cap->rt_sem)
			os_sem_post(cap->rt_sem);
		pthread_join(cap->consumer_thread, NULL);
		cap->consumer_started = false;
	}

	for (uint32_t i = 0; i < MAX_AUDIO_CHANNELS; ++i) {
		spsc_fifo_free(&cap->rt_rings[i]);
	}

	if (cap->rt_sem) {
		os_sem_destroy(cap->rt_sem);
		cap->rt_sem = NULL;
	}
}

static bool pw_capture_start_stream(struct pw_audio_capture *cap)
{
	struct obs_audio_info oai;
	cap->sample_rate = obs_get_audio_info(&oai) && oai.samples_per_sec > 0 ? oai.samples_per_sec
									       : PW_AUDIO_DEFAULT_RATE;

	if (os_sem_init(&cap->rt_sem, 0) != 0)
		return false;

	for (uint32_t i = 0; i < cap->channels; ++i) {
		if (!spsc_fifo_init(&cap->rt_rings[i], PW_AUDIO_RING_CAPACITY_FRAMES))
			goto fail;
	}

	os_atomic_set_long(&cap->rt_overruns, 0);
	os_atomic_set_long(&cap->negotiated_channels, (long)cap->channels);
	os_atomic_set_long(&cap->negotiated_src_channels, (long)cap->channels);
	os_atomic_set_long(&cap->negotiated_rate, (long)cap->sample_rate);
	os_atomic_set_bool(&cap->negotiated_planar, true);
	__atomic_store_n(&cap->rt_last_timestamp, 0ULL, __ATOMIC_RELAXED);
	os_atomic_set_bool(&cap->rt_running, true);

	if (pthread_create(&cap->consumer_thread, NULL, pw_capture_consumer_thread, cap) != 0) {
		os_atomic_set_bool(&cap->rt_running, false);
		goto fail;
	}
	cap->consumer_started = true;

	cap->loop = pw_thread_loop_new("obs-pw-audio-in", NULL);
	if (!cap->loop)
		goto fail;

	char latency_str[32];
	snprintf(latency_str, sizeof(latency_str), "%u/%u", cap->quantum, cap->sample_rate);

	struct pw_properties *props = pw_properties_new(PW_KEY_MEDIA_TYPE, "Audio", PW_KEY_MEDIA_CATEGORY, "Capture",
							PW_KEY_MEDIA_ROLE, "Production", PW_KEY_NODE_LATENCY,
							latency_str, NULL);
	if (cap->device_id && *cap->device_id && strcmp(cap->device_id, "default") != 0) {
		pw_properties_set(props, "target.object", cap->device_id);
	}

	const char *name = obs_source_get_name(cap->source);
	cap->stream = pw_stream_new_simple(pw_thread_loop_get_loop(cap->loop), name ? name : "OBS PipeWire Audio",
					   props, &pw_capture_stream_events, cap);
	if (!cap->stream)
		goto fail;

	uint8_t pod_buf[512];
	struct spa_pod_builder b = SPA_POD_BUILDER_INIT(pod_buf, (uint32_t)sizeof(pod_buf));
	struct spa_audio_info_raw info = SPA_AUDIO_INFO_RAW_INIT(.format = SPA_AUDIO_FORMAT_F32P,
								 .rate = cap->sample_rate, .channels = cap->channels);
	const struct spa_pod *params[1];
	params[0] = spa_format_audio_raw_build(&b, SPA_PARAM_EnumFormat, &info);

	if (pw_stream_connect(cap->stream, PW_DIRECTION_INPUT, PW_ID_ANY,
			      (enum pw_stream_flags)(PW_STREAM_FLAG_AUTOCONNECT | PW_STREAM_FLAG_MAP_BUFFERS |
						     PW_STREAM_FLAG_RT_PROCESS),
			      params, 1) < 0) {
		goto fail;
	}

	if (pw_thread_loop_start(cap->loop) < 0)
		goto fail;

	blog(LOG_INFO, "[pipewire-audio] capture started (%u ch, %u Hz, quantum %u, SPA_DATA_MemFd)", cap->channels,
	     cap->sample_rate, cap->quantum);
	return true;

fail:
	pw_capture_stop_stream(cap);
	return false;
}

static const char *pw_capture_get_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return obs_module_text("PipeWireAudioInput");
}

static void pw_capture_defaults(obs_data_t *settings)
{
	obs_data_set_default_string(settings, "device_id", "default");
	obs_data_set_default_int(settings, "channels", 2);
	obs_data_set_default_int(settings, "quantum", PW_AUDIO_DEFAULT_QUANTUM);
}

struct pw_audio_discovery_ctx {
	struct pw_audio_node_list nodes;
	bool for_output;
	int sync_seq;
	bool done;
};

static void pw_audio_discovery_global(void *data, uint32_t id, uint32_t permissions, const char *type, uint32_t version,
				      const struct spa_dict *props)
{
	UNUSED_PARAMETER(id);
	UNUSED_PARAMETER(permissions);
	UNUSED_PARAMETER(version);
	struct pw_audio_discovery_ctx *ctx = data;
	if (!ctx || !type || !props || strcmp(type, PW_TYPE_INTERFACE_Node) != 0) {
		return;
	}
	const char *media_class = spa_dict_lookup(props, PW_KEY_MEDIA_CLASS);
	const char *node_name = spa_dict_lookup(props, PW_KEY_NODE_NAME);
	const char *node_desc = spa_dict_lookup(props, PW_KEY_NODE_DESCRIPTION);
	const char *node_nick = spa_dict_lookup(props, PW_KEY_NODE_NICK);
	pw_audio_node_list_add(&ctx->nodes, node_name, node_desc, node_nick, media_class, ctx->for_output);
}

static void pw_audio_discovery_core_done(void *data, uint32_t id, int seq)
{
	struct pw_audio_discovery_ctx *ctx = data;
	if (ctx && id == PW_ID_CORE && seq == ctx->sync_seq) {
		ctx->done = true;
	}
}

static const struct pw_registry_events pw_audio_discovery_registry_events = {
	PW_VERSION_REGISTRY_EVENTS,
	.global = pw_audio_discovery_global,
};

static const struct pw_core_events pw_audio_discovery_core_events = {
	PW_VERSION_CORE_EVENTS,
	.done = pw_audio_discovery_core_done,
};

static void pw_audio_populate_device_list(obs_property_t *prop, bool for_output)
{
	struct pw_audio_discovery_ctx ctx;
	memset(&ctx, 0, sizeof(ctx));
	ctx.for_output = for_output;
	pw_audio_node_list_init(&ctx.nodes);

	pw_init(NULL, NULL);
	struct pw_main_loop *loop = pw_main_loop_new(NULL);
	if (loop) {
		struct pw_context *pw_ctx = pw_context_new(pw_main_loop_get_loop(loop), NULL, 0);
		if (pw_ctx) {
			struct pw_core *core = pw_context_connect(pw_ctx, NULL, 0);
			if (core) {
				struct spa_hook core_listener;
				memset(&core_listener, 0, sizeof(core_listener));
				pw_core_add_listener(core, &core_listener, &pw_audio_discovery_core_events, &ctx);

				struct pw_registry *registry = pw_core_get_registry(core, PW_VERSION_REGISTRY, 0);
				if (registry) {
					struct spa_hook reg_listener;
					memset(&reg_listener, 0, sizeof(reg_listener));
					pw_registry_add_listener(registry, &reg_listener,
								 &pw_audio_discovery_registry_events, &ctx);

					ctx.sync_seq = pw_core_sync(core, PW_ID_CORE, 0);
					const uint64_t deadline = os_gettime_ns() + 200000000ULL;
					struct pw_loop *raw_loop = pw_main_loop_get_loop(loop);
					while (!ctx.done && os_gettime_ns() < deadline) {
						int r = pw_loop_iterate(raw_loop, 20);
						if (r < 0) {
							break;
						}
					}

					spa_hook_remove(&reg_listener);
					pw_proxy_destroy((struct pw_proxy *)registry);
				}
				spa_hook_remove(&core_listener);
				pw_core_disconnect(core);
			}
			pw_context_destroy(pw_ctx);
		}
		pw_main_loop_destroy(loop);
	}

	for (size_t i = 0; i < ctx.nodes.count; ++i) {
		obs_property_list_add_string(prop, ctx.nodes.items[i].label, ctx.nodes.items[i].id);
	}
	pw_audio_node_list_free(&ctx.nodes);
}

static obs_properties_t *pw_capture_properties(void *unused)
{
	UNUSED_PARAMETER(unused);
	obs_properties_t *props = obs_properties_create();
	obs_property_t *dev = obs_properties_add_list(props, "device_id", obs_module_text("PipeWireTargetObject"),
						      OBS_COMBO_TYPE_EDITABLE, OBS_COMBO_FORMAT_STRING);
	pw_audio_populate_device_list(dev, false);
	obs_properties_add_int(props, "channels", obs_module_text("PipeWireChannels"), 1, MAX_AUDIO_CHANNELS, 1);

	obs_property_t *q = obs_properties_add_list(props, "quantum", obs_module_text("PipeWireAudioQuantum"),
						    OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_INT);
	obs_property_list_add_int(q, "32 frames", 32);
	obs_property_list_add_int(q, "64 frames", 64);
	obs_property_list_add_int(q, "128 frames", 128);
	obs_property_list_add_int(q, "256 frames", 256);
	obs_property_list_add_int(q, "512 frames", 512);
	obs_property_list_add_int(q, "1024 frames", 1024);
	return props;
}

static void pw_capture_update(void *vptr, obs_data_t *settings)
{
	struct pw_audio_capture *cap = vptr;
	if (!cap)
		return;

	pw_capture_stop_stream(cap);

	bfree(cap->device_id);
	const char *dev = obs_data_get_string(settings, "device_id");
	cap->device_id = bstrdup(dev ? dev : "default");

	int64_t ch = obs_data_get_int(settings, "channels");
	if (ch < 1)
		ch = 1;
	if (ch > MAX_AUDIO_CHANNELS)
		ch = MAX_AUDIO_CHANNELS;
	cap->channels = (uint32_t)ch;
	cap->quantum = pw_audio_clamp_quantum(obs_data_get_int(settings, "quantum"));

	pw_capture_start_stream(cap);
}

static void *pw_capture_create(obs_data_t *settings, obs_source_t *source)
{
	struct pw_audio_capture *cap = bzalloc(sizeof(*cap));
	cap->source = source;
	obs_source_set_async_compensation(source, true);
	pw_capture_update(cap, settings);
	return cap;
}

static void pw_capture_destroy(void *vptr)
{
	struct pw_audio_capture *cap = vptr;
	if (!cap)
		return;
	pw_capture_stop_stream(cap);
	bfree(cap->device_id);
	bfree(cap);
}

static struct obs_source_info pipewire_audio_capture_info = {
	.id = "pipewire_audio_capture",
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = pw_capture_get_name,
	.create = pw_capture_create,
	.destroy = pw_capture_destroy,
	.update = pw_capture_update,
	.get_defaults = pw_capture_defaults,
	.get_properties = pw_capture_properties,
	.icon_type = OBS_ICON_TYPE_AUDIO_INPUT,
};

/* ------------------------------------------------------------------------- */
/* PipeWire zero-copy audio output (raw_audio2 + raw_audio_monitoring)       */
/* ------------------------------------------------------------------------- */

typedef uint32_t (*pw_mmix_pull_fn)(void *ctx, uint32_t frames);

struct pw_audio_output {
	obs_output_t *output;

	char *target_object;
	uint32_t channels;
	uint32_t sample_rate;
	uint32_t quantum;
	bool use_monitoring;
	size_t mix_idx;

	struct pw_thread_loop *loop;
	struct pw_stream *stream;
	struct spsc_fifo out_rings[MAX_AUDIO_CHANNELS];
	volatile bool active;

	/* Hardware-clock monitoring_mix_pull bridge (#6434): zero locks/allocs on RT thread. */
	pw_mmix_pull_fn hw_pull_fn;
	void *hw_pull_ctx;
	bool hw_clock_acquired;
};

static void pw_output_on_param_changed(void *userdata, uint32_t id, const struct spa_pod *param)
{
	struct pw_audio_output *out = userdata;
	if (!out || !param || id != SPA_PARAM_Format)
		return;

	uint8_t pod_buf[512];
	struct spa_pod_builder b = SPA_POD_BUILDER_INIT(pod_buf, (uint32_t)sizeof(pod_buf));
	const int32_t blocks = (int32_t)out->channels;
	const int32_t stride = (int32_t)sizeof(float);
	/* The server decides how many frames it hands over at once, not
	 * out->quantum. Size output buffers to PW_AUDIO_MAX_SERVER_QUANTUM
	 * (8192) to match capture (#7669, #8111). */
	const int32_t min_size = 32 * stride;
	const int32_t max_size = PW_AUDIO_MAX_SERVER_QUANTUM * stride;
	const int32_t data_types = (int32_t)((1u << SPA_DATA_MemFd) | (1u << SPA_DATA_MemPtr));

	const struct spa_pod *params[1];
	params[0] = spa_pod_builder_add_object(&b, SPA_TYPE_OBJECT_ParamBuffers, SPA_PARAM_Buffers,
					       SPA_PARAM_BUFFERS_buffers, SPA_POD_CHOICE_RANGE_Int(4, 2, 16),
					       SPA_PARAM_BUFFERS_blocks, SPA_POD_Int(blocks), SPA_PARAM_BUFFERS_size,
					       SPA_POD_CHOICE_RANGE_Int(max_size, min_size, max_size),
					       SPA_PARAM_BUFFERS_stride, SPA_POD_Int(stride),
					       SPA_PARAM_BUFFERS_dataType, SPA_POD_CHOICE_FLAGS_Int(data_types));
	pw_stream_update_params(out->stream, params, 1);
}

static void pw_output_on_process(void *userdata)
{
	struct pw_audio_output *out = userdata;
	if (!out || !out->stream)
		return;

	struct pw_buffer *b = pw_stream_dequeue_buffer(out->stream);
	if (!b)
		return;

	struct spa_buffer *buf = b->buffer;
	if (!buf || buf->n_datas == 0 || !buf->datas[0].data) {
		pw_stream_queue_buffer(out->stream, b);
		return;
	}

	uint64_t requested = 0;
#if PW_CHECK_VERSION(0, 3, 49)
	requested = b->requested;
#endif
	const uint32_t ch = out->channels > MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS : out->channels;
	/* No more than any block it writes holds (pipewire-helpers.h). */
	struct obs_pipewire_block blocks[MAX_AUDIO_CHANNELS];
	const uint32_t n_blocks = pw_audio_blocks(buf, blocks);
	const uint32_t frames = obs_pipewire_audio_output_frames(ch, out->quantum, requested, blocks, n_blocks);

	const bool active = os_atomic_load_bool(&out->active);

	/* Drive monitoring_mix directly on PipeWire's RT hardware clock (#6434). */
	if (active && frames > 0 && out->hw_pull_fn && out->hw_pull_ctx) {
		out->hw_pull_fn(out->hw_pull_ctx, frames);
	}

	if (buf->n_datas >= ch) {
		for (uint32_t i = 0; i < ch; ++i) {
			float *dst = (float *)buf->datas[i].data;
			if (!dst || !buf->datas[i].chunk)
				continue;
			if (active && frames > 0) {
				spsc_fifo_read(&out->out_rings[i], dst, (long)frames);
			} else if (frames > 0) {
				memset(dst, 0, (size_t)frames * sizeof(float));
			}
			buf->datas[i].chunk->offset = 0;
			buf->datas[i].chunk->stride = (int32_t)sizeof(float);
			buf->datas[i].chunk->size = frames * (uint32_t)sizeof(float);
		}
	}

	pw_stream_queue_buffer(out->stream, b);
}

static const struct pw_stream_events pw_output_stream_events = {
	PW_VERSION_STREAM_EVENTS,
	.param_changed = pw_output_on_param_changed,
	.process = pw_output_on_process,
};

static void pw_output_push_audio(struct pw_audio_output *out, const struct audio_data *frames)
{
	if (!out || !frames || frames->frames == 0 || !os_atomic_load_bool(&out->active))
		return;

	const uint32_t ch = out->channels > MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS : out->channels;
	for (uint32_t i = 0; i < ch; ++i) {
		if (frames->data[i])
			spsc_fifo_write(&out->out_rings[i], (const float *)frames->data[i], (long)frames->frames);
	}
}

static void pw_output_raw_audio2(void *vptr, size_t idx, struct audio_data *frames)
{
	struct pw_audio_output *out = vptr;
	if (!out || out->use_monitoring || idx != out->mix_idx)
		return;
	pw_output_push_audio(out, frames);
}

static void pw_output_raw_audio_monitoring(void *vptr, struct audio_data *frames)
{
	struct pw_audio_output *out = vptr;
	if (!out || !out->use_monitoring)
		return;
	pw_output_push_audio(out, frames);
}

static void pw_output_release_hw_clock(struct pw_audio_output *out)
{
	if (!out || !out->hw_clock_acquired) {
		return;
	}
	out->hw_pull_fn = NULL;
	out->hw_pull_ctx = NULL;
	out->hw_clock_acquired = false;
	proc_handler_t *ph = obs_initialized() ? obs_get_proc_handler() : NULL;
	if (ph) {
		calldata_t cd = {0};
		proc_handler_call(ph, "monitoring_mix_hw_clock_release", &cd);
		calldata_free(&cd);
	}
}

static void pw_output_acquire_hw_clock(struct pw_audio_output *out)
{
	if (!out || !out->use_monitoring || out->hw_clock_acquired || !obs_initialized()) {
		return;
	}
	proc_handler_t *ph = obs_get_proc_handler();
	if (!ph) {
		return;
	}
	calldata_t cd = {0};
	calldata_set_int(&cd, "period_frames", (long long)out->quantum);
	if (proc_handler_call(ph, "monitoring_mix_hw_clock_acquire", &cd) && calldata_bool(&cd, "ok")) {
		out->hw_pull_fn = (pw_mmix_pull_fn)(uintptr_t)calldata_ptr(&cd, "pull_fn");
		out->hw_pull_ctx = calldata_ptr(&cd, "pull_ctx");
		out->hw_clock_acquired = (out->hw_pull_fn != NULL && out->hw_pull_ctx != NULL);
	}
	calldata_free(&cd);
}

static void pw_output_teardown(struct pw_audio_output *out)
{
	if (out->loop)
		pw_thread_loop_lock(out->loop);

	os_atomic_set_bool(&out->active, false);
	if (out->stream) {
		pw_stream_destroy(out->stream);
		out->stream = NULL;
	}

	if (out->loop) {
		pw_thread_loop_unlock(out->loop);
		pw_thread_loop_stop(out->loop);
		pw_thread_loop_destroy(out->loop);
		out->loop = NULL;
	}

	pw_output_release_hw_clock(out);

	for (uint32_t i = 0; i < MAX_AUDIO_CHANNELS; ++i) {
		spsc_fifo_free(&out->out_rings[i]);
	}
}

static bool pw_output_start(void *vptr)
{
	struct pw_audio_output *out = vptr;
	if (!out)
		return false;

	struct obs_audio_info oai;
	out->sample_rate = obs_get_audio_info(&oai) && oai.samples_per_sec > 0 ? oai.samples_per_sec
									       : PW_AUDIO_DEFAULT_RATE;

	for (uint32_t i = 0; i < out->channels; ++i) {
		if (!spsc_fifo_init(&out->out_rings[i], PW_AUDIO_RING_CAPACITY_FRAMES))
			goto fail;
	}

	out->loop = pw_thread_loop_new("obs-pw-audio-out", NULL);
	if (!out->loop)
		goto fail;

	char latency_str[32];
	snprintf(latency_str, sizeof(latency_str), "%u/%u", out->quantum, out->sample_rate);

	struct pw_properties *props = pw_properties_new(PW_KEY_MEDIA_TYPE, "Audio", PW_KEY_MEDIA_CATEGORY, "Playback",
							PW_KEY_MEDIA_ROLE, "Production", PW_KEY_NODE_LATENCY,
							latency_str, NULL);
	if (out->target_object && *out->target_object && strcmp(out->target_object, "default") != 0) {
		pw_properties_set(props, "target.object", out->target_object);
	}

	const char *name = obs_output_get_name(out->output);
	out->stream = pw_stream_new_simple(pw_thread_loop_get_loop(out->loop),
					   name ? name : "OBS PipeWire Audio Output", props, &pw_output_stream_events,
					   out);
	if (!out->stream)
		goto fail;

	uint8_t pod_buf[512];
	struct spa_pod_builder b = SPA_POD_BUILDER_INIT(pod_buf, (uint32_t)sizeof(pod_buf));
	struct spa_audio_info_raw info = SPA_AUDIO_INFO_RAW_INIT(.format = SPA_AUDIO_FORMAT_F32P,
								 .rate = out->sample_rate, .channels = out->channels);
	const struct spa_pod *params[1];
	params[0] = spa_format_audio_raw_build(&b, SPA_PARAM_EnumFormat, &info);

	os_atomic_set_bool(&out->active, true);
	if (pw_stream_connect(out->stream, PW_DIRECTION_OUTPUT, PW_ID_ANY,
			      (enum pw_stream_flags)(PW_STREAM_FLAG_AUTOCONNECT | PW_STREAM_FLAG_MAP_BUFFERS |
						     PW_STREAM_FLAG_RT_PROCESS),
			      params, 1) < 0) {
		goto fail;
	}

	if (pw_thread_loop_start(out->loop) < 0)
		goto fail;

	/* libobs gives an output only the tracks that it asked for (#8315). */
	if (!out->use_monitoring)
		obs_output_set_mixers(out->output, (size_t)1 << out->mix_idx);
	if (!obs_output_begin_data_capture(out->output, 0))
		goto fail;

	pw_output_acquire_hw_clock(out);

	blog(LOG_INFO, "[pipewire-audio] output started (%u ch, %u Hz, quantum %u, SPA_DATA_MemFd, hw_clock=%d)",
	     out->channels, out->sample_rate, out->quantum, (int)out->hw_clock_acquired);
	return true;

fail:
	pw_output_teardown(out);
	return false;
}

static void pw_output_stop(void *vptr, uint64_t ts)
{
	UNUSED_PARAMETER(ts);
	struct pw_audio_output *out = vptr;
	if (!out)
		return;
	obs_output_end_data_capture(out->output);
	pw_output_teardown(out);
}

static const char *pw_output_get_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return obs_module_text("PipeWireAudioOutput");
}

static void pw_output_defaults(obs_data_t *settings)
{
	obs_data_set_default_string(settings, "device_id", "default");
	obs_data_set_default_int(settings, "channels", 2);
	obs_data_set_default_int(settings, "quantum", PW_AUDIO_DEFAULT_QUANTUM);
	obs_data_set_default_bool(settings, "use_monitoring", true);
	obs_data_set_default_int(settings, "mix_idx", 0);
}

static obs_properties_t *pw_output_properties(void *unused)
{
	UNUSED_PARAMETER(unused);
	obs_properties_t *props = obs_properties_create();
	obs_property_t *dev = obs_properties_add_list(props, "device_id", obs_module_text("PipeWireTargetObject"),
						      OBS_COMBO_TYPE_EDITABLE, OBS_COMBO_FORMAT_STRING);
	pw_audio_populate_device_list(dev, true);
	obs_properties_add_int(props, "channels", obs_module_text("PipeWireChannels"), 1, MAX_AUDIO_CHANNELS, 1);
	obs_properties_add_bool(props, "use_monitoring", obs_module_text("PipeWireUseMonitoringMix"));

	obs_property_t *q = obs_properties_add_list(props, "quantum", obs_module_text("PipeWireAudioQuantum"),
						    OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_INT);
	obs_property_list_add_int(q, "32 frames", 32);
	obs_property_list_add_int(q, "64 frames", 64);
	obs_property_list_add_int(q, "128 frames", 128);
	obs_property_list_add_int(q, "256 frames", 256);
	obs_property_list_add_int(q, "512 frames", 512);
	obs_property_list_add_int(q, "1024 frames", 1024);
	return props;
}

static void pw_output_update(void *vptr, obs_data_t *settings)
{
	struct pw_audio_output *out = vptr;
	if (!out)
		return;

	bfree(out->target_object);
	const char *dev = obs_data_get_string(settings, "device_id");
	out->target_object = bstrdup(dev ? dev : "default");

	int64_t ch = obs_data_get_int(settings, "channels");
	if (ch < 1)
		ch = 1;
	if (ch > MAX_AUDIO_CHANNELS)
		ch = MAX_AUDIO_CHANNELS;
	out->channels = (uint32_t)ch;
	out->quantum = pw_audio_clamp_quantum(obs_data_get_int(settings, "quantum"));
	out->use_monitoring = obs_data_get_bool(settings, "use_monitoring");
	int64_t mix = obs_data_get_int(settings, "mix_idx");
	if (mix < 0 || mix >= MAX_AUDIO_MIXES)
		mix = 0;
	out->mix_idx = (size_t)mix;
}

static void *pw_output_create(obs_data_t *settings, obs_output_t *output)
{
	struct pw_audio_output *out = bzalloc(sizeof(*out));
	out->output = output;
	pw_output_update(out, settings);
	return out;
}

static void pw_output_destroy(void *vptr)
{
	struct pw_audio_output *out = vptr;
	if (!out)
		return;
	pw_output_teardown(out);
	bfree(out->target_object);
	bfree(out);
}

static struct obs_output_info pipewire_audio_output_info = {
	.id = "pipewire_audio_output",
	.flags = OBS_OUTPUT_AUDIO | OBS_OUTPUT_MULTI_TRACK,
	.get_name = pw_output_get_name,
	.create = pw_output_create,
	.destroy = pw_output_destroy,
	.start = pw_output_start,
	.stop = pw_output_stop,
	.update = pw_output_update,
	.get_defaults = pw_output_defaults,
	.get_properties = pw_output_properties,
	.raw_audio2 = pw_output_raw_audio2,
	.raw_audio_monitoring = pw_output_raw_audio_monitoring,
};

void pipewire_audio_load(void)
{
	obs_register_source(&pipewire_audio_capture_info);
	obs_register_output(&pipewire_audio_output_info);
}
