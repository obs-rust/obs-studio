/* Tier 3 (#6938): the unchanged add_caption() of
 * libobs/obs-output-add-caption.c.h, renamed oracle_add_caption, against the
 * Rust export obs_output_add_caption().
 *
 * Both run over the same real-layout struct obs_output (its caption track,
 * CC deque and text nodes) and a refcounted encoder_packet of a real-layout
 * encoder, with scripted codec, priority, payload and queue. The export
 * reaches them through the production adapter
 * (libobs/obs-output-add-caption-fields.c.h, compiled here under its own
 * names, the one definition of each adapter in the oracle library); the
 * original runs the C decisions of oracle/output_caption.c. libcaption is
 * not linked here: recording stand-ins take the place of sei_*, cea708_*,
 * caption_frame_* and sei_from_caption_frame(), metadata_obu(),
 * obs_encoder_packet_release() and blog(). Each logs its arguments, and the
 * SEI and OBU stand-ins write bytes derived from what they were given, so
 * each run gives the call log, the result, the new packet's bytes and
 * fields, the queue left, and the SEI messages still allocated. Planted
 * mutants of the original run through the same fixture.
 *
 * ENABLE_HEVC is on, as in the shipped build, for the adapter and the
 * original alike.
 *
 * _NO_CRT_STDIO_INLINE: nothing here formats, so the MSVC UCRT's inline
 * stdio stays declarations only and a COFF link never pulls this member
 * into an unrelated test. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define OAC_TLS __declspec(thread)
#else
#define OAC_TLS _Thread_local
#endif

#define OAC_LOG_MAX 48
#define OAC_OUT_MAX 160
#define OAC_DATA_MAX 16
#define OAC_CC_MAX 8
#define OAC_TRACK_MAX 2

enum oac_op {
	OAC_SEI_INIT = 1,
	OAC_MSG_NEW,
	OAC_MSG_APPEND,
	OAC_SEI_FREE,
	OAC_RENDER_SIZE,
	OAC_RENDER,
	OAC_CEA_INIT,
	OAC_CEA_ADD,
	OAC_CEA_RENDER,
	OAC_FRAME_INIT,
	OAC_FRAME_TEXT,
	OAC_SEI_FROM_FRAME,
	OAC_OBU,
	OAC_RELEASE,
	OAC_LOG,
};

/* One run as the Rust test scripts it. codec: 0 "h264", 1 "hevc", 2 "av1",
 * 3 "prores". */
struct oac_input {
	uint32_t codec;
	int32_t priority;
	uint32_t track_idx;
	uint32_t has_track;
	uint32_t data_len;
	uint32_t cc_count; /* triplets */
	uint32_t text_count;
	uint32_t pad;
	uint8_t data[OAC_DATA_MAX];
	uint8_t cc[OAC_CC_MAX * 3];
};

struct oac_entry {
	uint32_t op;
	uint32_t a;
	uint32_t b;
	uint32_t c;
};

/* `kept`: bit 0 the pts, dts, timebase, type, keyframe, priority, track and
 * encoder kept; bit 1 the reference count before the data is 1; bit 2 the
 * data pointer is the original one. */
struct oac_run {
	uint32_t result;
	uint32_t log_count;
	uint32_t out_size;
	uint32_t cc_left;
	uint32_t texts_left;
	uint32_t kept;
	uint32_t live_messages;
	uint32_t pad;
	uint8_t out[OAC_OUT_MAX];
	struct oac_entry log[OAC_LOG_MAX];
};

static const char *const oac_texts[] = {"first caption", "second"};
static const char *const oac_codecs[] = {"h264", "hevc", "av1", "prores"};

struct oac_fixture {
	struct obs_output output;
	struct obs_encoder encoder;
	struct encoder_packet packet;
	struct caption_track_data track;
	struct oac_run *run;
	uint8_t *original_data;
	const caption_frame_t *frame; /* the one a text went into */
	uint32_t cea_count;
	uint16_t cea_words[64];
	uint8_t cea_types[64];
	int live_messages;
};
static OAC_TLS struct oac_fixture *current;

static void oac_log(uint32_t op, uint32_t a, uint32_t b, uint32_t c)
{
	struct oac_run *run = current->run;
	if (run->log_count < OAC_LOG_MAX) {
		struct oac_entry *e = &run->log[run->log_count];
		e->op = op;
		e->a = a;
		e->b = b;
		e->c = c;
	}
	run->log_count++;
}

/* --- libcaption stand-ins -------------------------------------------- */

static void oac_sei_init(sei_t *sei, double timestamp)
{
	oac_log(OAC_SEI_INIT, timestamp == 0.0, 0, 0);
	sei->timestamp = timestamp;
	sei->head = NULL;
	sei->tail = NULL;
}

static size_t oac_sei_message_size(sei_message_t *msg)
{
	return msg->size;
}

static uint8_t *oac_sei_message_data(sei_message_t *msg)
{
	return (uint8_t *)(msg + 1);
}

static sei_message_t *oac_sei_message_new(sei_msgtype_t type, uint8_t *data, size_t size)
{
	oac_log(OAC_MSG_NEW, (uint32_t)type, (uint32_t)size, data == NULL);
	sei_message_t *msg = calloc(1, sizeof(*msg) + size);
	if (!msg)
		abort();
	msg->type = type;
	msg->size = size;
	if (data)
		memcpy(msg + 1, data, size);
	current->live_messages++;
	return msg;
}

static void oac_sei_message_append(sei_t *sei, sei_message_t *msg)
{
	oac_log(OAC_MSG_APPEND, (uint32_t)msg->size, (uint32_t)msg->type, 0);
	msg->next = NULL;
	if (!sei->head) {
		sei->head = msg;
	} else {
		sei->tail->next = msg;
	}
	sei->tail = msg;
}

static void oac_sei_free(sei_t *sei)
{
	uint32_t n = 0;
	sei_message_t *msg = sei->head;
	while (msg) {
		sei_message_t *next = msg->next;
		free(msg);
		current->live_messages--;
		n++;
		msg = next;
	}
	sei->head = NULL;
	sei->tail = NULL;
	oac_log(OAC_SEI_FREE, n, 0, 0);
}

/* NAL type 6, then type and size bytes and the payload of each message,
 * then a stop byte; nothing for an empty SEI, like libcaption. */
static size_t oac_sei_render_size(sei_t *sei)
{
	size_t size = 0;
	if (sei->head) {
		size = 2;
		for (sei_message_t *m = sei->head; m; m = m->next)
			size += 2 + m->size;
	}
	oac_log(OAC_RENDER_SIZE, (uint32_t)size, 0, 0);
	return size;
}

static size_t oac_sei_render(sei_t *sei, uint8_t *data)
{
	size_t n = 0;
	if (sei->head) {
		data[n++] = 6;
		for (sei_message_t *m = sei->head; m; m = m->next) {
			data[n++] = (uint8_t)m->type;
			data[n++] = (uint8_t)m->size;
			memcpy(data + n, m + 1, m->size);
			n += m->size;
		}
		data[n++] = 0x80;
	}
	oac_log(OAC_RENDER, (uint32_t)n, 0, 0);
	return n;
}

static int oac_cea708_init(cea708_t *cea708, double timestamp)
{
	oac_log(OAC_CEA_INIT, timestamp == 0.0, 0, 0);
	memset(cea708, 0, sizeof(*cea708));
	current->cea_count = 0;
	return 0;
}

static int oac_cea708_add_cc_data(cea708_t *cea708, int valid, cea708_cc_type_t type, uint16_t cc_data)
{
	(void)cea708;
	oac_log(OAC_CEA_ADD, (uint32_t)valid, (uint32_t)type, cc_data);
	struct oac_fixture *f = current;
	if (f->cea_count < 64) {
		f->cea_words[f->cea_count] = cc_data;
		f->cea_types[f->cea_count] = (uint8_t)type;
		f->cea_count++;
	}
	return 0;
}

/* The count, then each type and word. */
static int oac_cea708_render(cea708_t *cea708, uint8_t *data, size_t size)
{
	(void)cea708;
	struct oac_fixture *f = current;
	size_t n = 0;
	oac_log(OAC_CEA_RENDER, (uint32_t)size, f->cea_count, 0);
	data[n++] = (uint8_t)f->cea_count;
	for (uint32_t i = 0; i < f->cea_count && n + 3 <= size; i++) {
		data[n++] = f->cea_types[i];
		data[n++] = (uint8_t)(f->cea_words[i] >> 8);
		data[n++] = (uint8_t)f->cea_words[i];
	}
	return (int)n;
}

static void oac_caption_frame_init(caption_frame_t *frame)
{
	oac_log(OAC_FRAME_INIT, 0, 0, 0);
	(void)frame;
	current->frame = NULL;
}

static uint32_t oac_text_id(const char *text)
{
	for (uint32_t i = 0; i < 2; i++)
		if (strcmp(text, oac_texts[i]) == 0)
			return i + 1;
	return 0;
}

static int oac_caption_frame_from_text(caption_frame_t *frame, const utf8_char_t *data)
{
	struct oac_fixture *f = current;
	bool head = f->track.caption_head && data == f->track.caption_head->text;
	oac_log(OAC_FRAME_TEXT, oac_text_id(data), head, 0);
	f->frame = frame;
	return 0;
}

static libcaption_stauts_t oac_sei_from_caption_frame(sei_t *sei, caption_frame_t *frame)
{
	struct oac_fixture *f = current;
	oac_log(OAC_SEI_FROM_FRAME, frame == f->frame, 0, 0);
	const char *text = f->track.caption_head ? f->track.caption_head->text : "";
	size_t len = strlen(text);
	sei_message_t *msg = calloc(1, sizeof(*msg) + len);
	if (!msg)
		abort();
	msg->type = sei_type_user_data_registered_itu_t_t35;
	msg->size = len;
	memcpy(msg + 1, text, len);
	f->live_messages++;
	msg->next = NULL;
	if (!sei->head)
		sei->head = msg;
	else
		sei->tail->next = msg;
	sei->tail = msg;
	return LIBCAPTION_OK;
}

/* A marker, the type, then the payload. */
static void oac_metadata_obu(const uint8_t *source_buffer, size_t source_bufsize, uint8_t **out_buffer,
			     size_t *outbuf_size, uint8_t metadata_type)
{
	oac_log(OAC_OBU, (uint32_t)source_bufsize, metadata_type, source_buffer != NULL);
	*out_buffer = bmalloc(source_bufsize + 2);
	(*out_buffer)[0] = 0x2a;
	(*out_buffer)[1] = metadata_type;
	if (source_bufsize)
		memcpy(*out_buffer + 2, source_buffer, source_bufsize);
	*outbuf_size = source_bufsize + 2;
}

static void oac_packet_release(struct encoder_packet *pkt)
{
	struct oac_fixture *f = current;
	oac_log(OAC_RELEASE, pkt == &f->packet, pkt->data == f->original_data, 0);
	if (pkt->data) {
		long *refs = ((long *)pkt->data) - 1;
		if (--*refs == 0)
			bfree(refs);
	}
	memset(pkt, 0, sizeof(*pkt));
}

static const char oac_no_track[] = "Caption track for index: %lu has not been initialized";
static const char oac_no_start[] = "Annex-B start code not found. We may not "
				   "generate a valid HEVC NAL unit header "
				   "for our caption";

static void oac_blog(int level, const char *format, ...)
{
	uint32_t id = strcmp(format, oac_no_track) == 0 ? 1u : strcmp(format, oac_no_start) == 0 ? 2u : 0u;
	uint32_t arg = 0;
	if (id == 1) {
		va_list args;
		va_start(args, format);
		arg = (uint32_t)va_arg(args, unsigned long);
		va_end(args);
	}
	oac_log(OAC_LOG, (uint32_t)level, id, arg);
}

#define sei_init oac_sei_init
#define sei_message_size oac_sei_message_size
#define sei_message_data oac_sei_message_data
#define sei_message_new oac_sei_message_new
#define sei_message_append oac_sei_message_append
#define sei_free oac_sei_free
#define sei_render_size oac_sei_render_size
#define sei_render oac_sei_render
#define cea708_init oac_cea708_init
#define cea708_add_cc_data oac_cea708_add_cc_data
#define cea708_render oac_cea708_render
#define caption_frame_init oac_caption_frame_init
#define caption_frame_from_text oac_caption_frame_from_text
#define sei_from_caption_frame oac_sei_from_caption_frame
#define metadata_obu oac_metadata_obu
#define obs_encoder_packet_release oac_packet_release
#define blog oac_blog
#ifndef ENABLE_HEVC
#define ENABLE_HEVC
#define OAC_DEFINED_HEVC
#endif

/* The production adapter the Rust export calls, under its real names. Its
 * forwarder names the export and is never used here. */
#include "libobs/obs-output-add-caption-fields.c.h"

/* The original, with the C decisions of oracle/output_caption.c. */
bool oracle_obs_output_caption_begin(const char *codec, bool hevc, int priority, uint32_t *carrier);
bool oracle_obs_output_caption_hevc_sei_header_sized(const uint8_t *data, size_t size, uint8_t header[2]);
bool oracle_obs_output_caption_cc_keep(const uint8_t triplet[3], uint16_t *cc_data);
#define obs_output_caption_begin oracle_obs_output_caption_begin
#define obs_output_caption_hevc_sei_header_sized oracle_obs_output_caption_hevc_sei_header_sized
#define obs_output_caption_cc_keep oracle_obs_output_caption_cc_keep
#define add_caption oracle_add_caption
#include "libobs/obs-output-add-caption.c.h"
#undef add_caption

/* Planted mutants of the original, each one change. */
struct oac_shape {
	bool no_priority_gate;   /* a packet above priority 1 takes the caption */
	bool silent_no_track;    /* no debug line for a missing track */
	bool hevc_4byte;         /* the HEVC caption after a 4-byte start code */
	bool keep_every_cc;      /* the CC filter skipped */
	bool text_first;         /* a queued text before the CC bytes */
	bool no_pop_text;        /* the text node left at the head */
	bool avc_no_start_code;  /* the AVC SEI without its start code */
	bool hevc_keep_nal_byte; /* the SEI's 1-byte NAL header kept for HEVC */
	bool no_release;         /* the old packet not released */
	bool none_returns_true;  /* a codec with no carrier answers true */
	bool av1_as_sei;         /* AV1 gets the rendered SEI, not the OBU */
	bool no_sei_free;        /* the SEI's messages not freed */
	bool cc_type_byte;       /* cea708 cc_type the whole first byte */
	bool drain_one;          /* only one CC triplet per packet */
};

static OAC_TLS const struct oac_shape *current_shape;

static bool oac_mutant(struct obs_output *output, struct encoder_packet *out)
{
	const struct oac_shape *m = current_shape;
	struct encoder_packet backup = *out;
	sei_t sei;
	uint8_t *data = NULL;
	size_t size = 0;
	long ref = 1;
	uint32_t carrier;

	bool takes = obs_output_caption_begin(out->encoder->info.codec, true, out->priority, &carrier);
	if (!takes && !m->no_priority_gate)
		return false;

	bool avc = carrier == OBS_OUTPUT_CAPTION_AVC;
	bool hevc = carrier == OBS_OUTPUT_CAPTION_HEVC;
	bool av1 = carrier == OBS_OUTPUT_CAPTION_AV1;

	struct caption_track_data *ctrack = output->caption_tracks[out->track_idx];
	if (!ctrack) {
		if (!m->silent_no_track)
			blog(LOG_DEBUG, "Caption track for index: %lu has not been initialized", out->track_idx);
		return false;
	}

	uint8_t hevc_nal_header[2];
	if (hevc && !obs_output_caption_hevc_sei_header_sized(out->data, out->size, hevc_nal_header)) {
		blog(LOG_DEBUG, "Annex-B start code not found. We may not "
				"generate a valid HEVC NAL unit header "
				"for our caption");
		return false;
	}
	sei_init(&sei, 0.0);

	bool cc = ctrack->caption_data.size > 0;
	bool text = ctrack->caption_head != NULL;
	if (m->text_first && text)
		cc = false;

	if (cc) {
		cea708_t cea708;
		cea708_init(&cea708, 0);
		uint8_t caption_buf[3];
		while (ctrack->caption_data.size > 0) {
			deque_pop_front(&ctrack->caption_data, caption_buf, 3);
			uint16_t captionData;
			bool keep = obs_output_caption_cc_keep(caption_buf, &captionData);
			if (m->keep_every_cc) {
				captionData = (uint16_t)((caption_buf[1] << 8) | caption_buf[2]);
				keep = true;
			}
			if (keep)
				cea708_add_cc_data(&cea708, 1,
						   (cea708_cc_type_t)(m->cc_type_byte ? caption_buf[0]
										      : caption_buf[0] & 0x3),
						   captionData);
			if (m->drain_one)
				break;
		}
		sei_message_t *msg = sei_message_new(sei_type_user_data_registered_itu_t_t35, 0, CEA608_MAX_SIZE);
		msg->size = (size_t)cea708_render(&cea708, sei_message_data(msg), sei_message_size(msg));
		sei_message_append(&sei, msg);
	} else if (text) {
		caption_frame_t cf;
		caption_frame_init(&cf);
		caption_frame_from_text(&cf, &ctrack->caption_head->text[0]);
		sei_from_caption_frame(&sei, &cf);
		if (!m->no_pop_text) {
			struct caption_text *next = ctrack->caption_head->next;
			bfree(ctrack->caption_head);
			ctrack->caption_head = next;
		}
	}

	if (avc || hevc || av1) {
		DARRAY(uint8_t) out_data;
		da_init(out_data);
		da_push_back_array(out_data, (uint8_t *)&ref, sizeof(ref));
		da_push_back_array(out_data, out->data, out->size);

		if (avc || hevc || (av1 && m->av1_as_sei)) {
			data = bmalloc(sei_render_size(&sei));
			size = sei_render(&sei, data);
		}
		if (avc || (av1 && m->av1_as_sei)) {
			if (!m->avc_no_start_code)
				da_push_back_array(out_data, nal_start, 4);
			da_push_back_array(out_data, data, size);
		} else if (hevc) {
			if (m->hevc_4byte)
				da_push_back_array(out_data, nal_start, 4);
			else
				da_push_back_array(out_data, nal_start + 1, 3);
			da_push_back_array(out_data, hevc_nal_header, 2);
			if (m->hevc_keep_nal_byte)
				da_push_back_array(out_data, data, size);
			else
				da_push_back_array(out_data, &data[1], size - 1);
		} else if (av1) {
			uint8_t *obu_buffer = NULL;
			size_t obu_buffer_size = 0;
			size = extract_buffer_from_sei(&sei, &data);
			metadata_obu(data, size, &obu_buffer, &obu_buffer_size, METADATA_TYPE_ITUT_T35);
			if (obu_buffer) {
				da_push_back_array(out_data, obu_buffer, obu_buffer_size);
				bfree(obu_buffer);
			}
		}
		if (data)
			bfree(data);
		if (m->no_release) {
			/* the old buffer leaks into the fixture's cleanup */
			long *refs = ((long *)out->data) - 1;
			if (out->data && --*refs == 0)
				bfree(refs);
		} else {
			obs_encoder_packet_release(out);
		}

		*out = backup;
		out->data = (uint8_t *)out_data.array + sizeof(ref);
		out->size = out_data.num - sizeof(ref);
	}
	if (m->no_sei_free) {
		/* freed quietly, so only the log shows it */
		sei_message_t *msg = sei.head;
		while (msg) {
			sei_message_t *next = msg->next;
			free(msg);
			current->live_messages--;
			msg = next;
		}
	} else {
		sei_free(&sei);
	}
	return avc || hevc || av1 || m->none_returns_true;
}

#undef obs_output_caption_cc_keep
#undef obs_output_caption_hevc_sei_header_sized
#undef obs_output_caption_begin
#ifdef OAC_DEFINED_HEVC
#undef ENABLE_HEVC
#undef OAC_DEFINED_HEVC
#endif
#undef blog
#undef obs_encoder_packet_release
#undef metadata_obu
#undef sei_from_caption_frame
#undef caption_frame_from_text
#undef caption_frame_init
#undef cea708_render
#undef cea708_add_cc_data
#undef cea708_init
#undef sei_render
#undef sei_render_size
#undef sei_free
#undef sei_message_append
#undef sei_message_new
#undef sei_message_data
#undef sei_message_size
#undef sei_init

static const struct oac_shape shapes[] = {
	{.no_priority_gate = true},  {.silent_no_track = true},    {.hevc_4byte = true},
	{.keep_every_cc = true},     {.text_first = true},         {.no_pop_text = true},
	{.avc_no_start_code = true}, {.hevc_keep_nal_byte = true}, {.no_release = true},
	{.none_returns_true = true}, {.av1_as_sei = true},         {.no_sei_free = true},
	{.cc_type_byte = true},      {.drain_one = true},
};

#define OAC_MUTANTS (sizeof(shapes) / sizeof(shapes[0]))

typedef bool (*oac_fn)(struct obs_output *output, struct encoder_packet *out);

static void oac_run_one(oac_fn fn, const struct oac_input *cfg, struct oac_run *run)
{
	struct oac_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		abort();
	memset(run, 0, sizeof(*run));
	f->run = run;

	f->encoder.info.codec = oac_codecs[cfg->codec % 4];

	size_t len = cfg->data_len > OAC_DATA_MAX ? OAC_DATA_MAX : cfg->data_len;
	long *refs = bmalloc(sizeof(long) + len);
	*refs = 1;
	uint8_t *data = (uint8_t *)(refs + 1);
	memcpy(data, cfg->data, len);
	f->original_data = data;

	struct encoder_packet *p = &f->packet;
	p->data = data;
	p->size = len;
	p->pts = 1234;
	p->dts = 1200;
	p->timebase_num = 1;
	p->timebase_den = 30;
	p->type = OBS_ENCODER_VIDEO;
	p->keyframe = true;
	p->priority = cfg->priority;
	p->track_idx = cfg->track_idx % OAC_TRACK_MAX;
	p->encoder = &f->encoder;

	if (cfg->has_track)
		f->output.caption_tracks[p->track_idx] = &f->track;
	uint32_t cc = cfg->cc_count > OAC_CC_MAX ? OAC_CC_MAX : cfg->cc_count;
	deque_push_back(&f->track.caption_data, cfg->cc, cc * 3);
	struct caption_text **tail = &f->track.caption_head;
	for (uint32_t i = 0; i < cfg->text_count && i < 2; i++) {
		size_t tl = strlen(oac_texts[i]);
		struct caption_text *node = bzalloc(sizeof(*node) + tl + 1);
		memcpy(node->text, oac_texts[i], tl + 1);
		node->display_duration = 2.0;
		*tail = node;
		tail = &node->next;
	}

	current = f;
	bool result = fn(&f->output, p);
	current = NULL;

	run->result = result ? 1u : 0u;
	run->out_size = (uint32_t)p->size;
	size_t copy = p->size < OAC_OUT_MAX ? p->size : OAC_OUT_MAX;
	if (p->data && copy)
		memcpy(run->out, p->data, copy);
	bool kept = p->pts == 1234 && p->dts == 1200 && p->timebase_num == 1 && p->timebase_den == 30 &&
		    p->type == OBS_ENCODER_VIDEO && p->keyframe && p->priority == cfg->priority &&
		    p->track_idx == cfg->track_idx % OAC_TRACK_MAX && p->encoder == &f->encoder;
	run->kept = (kept ? 1u : 0u) | (p->data && ((long *)p->data)[-1] == 1 ? 2u : 0u) |
		    (p->data == f->original_data ? 4u : 0u);
	run->cc_left = (uint32_t)f->track.caption_data.size;
	for (struct caption_text *n = f->track.caption_head; n;) {
		struct caption_text *next = n->next;
		run->texts_left++;
		bfree(n);
		n = next;
	}
	run->live_messages = (uint32_t)f->live_messages;

	if (p->data)
		bfree(((long *)p->data) - 1);
	deque_free(&f->track.caption_data);
	free(f);
}

void oracle_output_add_caption_layout(size_t *out);
void oracle_output_add_caption_run(oac_fn fn, const struct oac_input *cfg, struct oac_run *run);
unsigned oracle_output_add_caption_mutants(void);
void oracle_output_add_caption_mutant_run(unsigned index, const struct oac_input *cfg, struct oac_run *run);

/* The sizes the Rust mirrors. */
void oracle_output_add_caption_layout(size_t *out)
{
	out[0] = sizeof(struct oac_input);
	out[1] = sizeof(struct oac_entry);
	out[2] = sizeof(struct oac_run);
}

/* One run of `fn` (NULL: the original). */
void oracle_output_add_caption_run(oac_fn fn, const struct oac_input *cfg, struct oac_run *run)
{
	oac_run_one(fn ? fn : oracle_add_caption, cfg, run);
}

unsigned oracle_output_add_caption_mutants(void)
{
	return (unsigned)OAC_MUTANTS;
}

/* One run of planted mutant `index`. */
void oracle_output_add_caption_mutant_run(unsigned index, const struct oac_input *cfg, struct oac_run *run)
{
	if (index >= OAC_MUTANTS)
		abort();
	current_shape = &shapes[index];
	oac_run_one(oac_mutant, cfg, run);
	current_shape = NULL;
}
