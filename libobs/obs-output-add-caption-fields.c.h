#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust add_caption() (#6938), the caption
 * insertion the interleaver runs on each video packet it sends: the
 * packet's codec, priority and payload, the caption track, the two debug
 * lines, the caption queue (CC bytes and text nodes), libcaption's SEI and
 * CEA-708 frames, the AV1 metadata OBU and the new refcounted packet. Rust
 * decides which run, in which order, and the caption bytes that follow the
 * payload. Hidden in libobs: not EXPORT.
 *
 * add_caption() is static in obs-output.c.h's unity group, where
 * obs_output_interleave_add_caption() calls it: the forwarder below keeps
 * that name, on the hybrid's Rust body or the C reference's original
 * (libobs.ported-output-add-caption). */

bool obs_output_add_caption(struct obs_output *output, struct encoder_packet *out);

static inline bool add_caption(struct obs_output *output, struct encoder_packet *out)
{
	return obs_output_add_caption(output, out);
}

/* Moved verbatim out of obs-output-add-caption.c.h: the AV1 path's SEI
 * payload copy, for the adapter below and (through it) the C reference's
 * original (obs-output-add-caption-support.c.h). */
static size_t extract_buffer_from_sei(sei_t *sei, uint8_t **data_out)
{
	if (!sei || !sei->head) {
		return 0;
	}
	/* We should only need to get one payload, because the SEI that was
	 * generated should only have one message, so no need to iterate. If
	 * we did iterate, we would need to generate multiple OBUs. */
	sei_message_t *msg = sei_message_head(sei);
	int payload_size = (int)sei_message_size(msg);
	uint8_t *payload_data = sei_message_data(msg);
	*data_out = bmalloc((size_t)payload_size);
	memcpy(*data_out, payload_data, (size_t)payload_size);
	return (size_t)payload_size;
}

size_t obs_output_add_caption_extract_buffer_from_sei(sei_t *sei, uint8_t **data_out);
size_t obs_output_add_caption_extract_buffer_from_sei(sei_t *sei, uint8_t **data_out)
{
	return extract_buffer_from_sei(sei, data_out);
}

/* ENABLE_HEVC: whether an HEVC encoder's packets carry captions. */
bool obs_output_add_caption_hevc_enabled(void);
bool obs_output_add_caption_hevc_enabled(void)
{
#ifdef ENABLE_HEVC
	return true;
#else
	return false;
#endif
}

const char *obs_output_add_caption_codec(const struct encoder_packet *out);
const char *obs_output_add_caption_codec(const struct encoder_packet *out)
{
	return out->encoder->info.codec;
}

int obs_output_add_caption_priority(const struct encoder_packet *out);
int obs_output_add_caption_priority(const struct encoder_packet *out)
{
	return out->priority;
}

static inline struct caption_track_data *add_caption_track(struct obs_output *output, const struct encoder_packet *out)
{
	return output->caption_tracks[out->track_idx];
}

bool obs_output_add_caption_has_track(struct obs_output *output, const struct encoder_packet *out);
bool obs_output_add_caption_has_track(struct obs_output *output, const struct encoder_packet *out)
{
	return add_caption_track(output, out) != NULL;
}

void obs_output_add_caption_log_no_track(const struct encoder_packet *out);
void obs_output_add_caption_log_no_track(const struct encoder_packet *out)
{
	blog(LOG_DEBUG, "Caption track for index: %lu has not been initialized", out->track_idx);
}

/* The packet's payload, out->size bytes at out->data. */
const uint8_t *obs_output_add_caption_packet_data(const struct encoder_packet *out, size_t *size);
const uint8_t *obs_output_add_caption_packet_data(const struct encoder_packet *out, size_t *size)
{
	*size = out->size;
	return out->data;
}

void obs_output_add_caption_log_no_start_code(void);
void obs_output_add_caption_log_no_start_code(void)
{
	/* We shouldn't ever see this unless we start getting
	 * packets without annex-b start codes. */
	blog(LOG_DEBUG, "Annex-B start code not found. We may not "
			"generate a valid HEVC NAL unit header "
			"for our caption");
}

/* The SEI the caption goes into, sei_init(sei, 0.0); freed with
 * obs_output_add_caption_sei_free(). */
sei_t *obs_output_add_caption_sei_new(void);
sei_t *obs_output_add_caption_sei_new(void)
{
	sei_t *sei = bmalloc(sizeof(*sei));
	sei_init(sei, 0.0);
	return sei;
}

void obs_output_add_caption_sei_free(sei_t *sei);
void obs_output_add_caption_sei_free(sei_t *sei)
{
	sei_free(sei);
	bfree(sei);
}

bool obs_output_add_caption_cc_pending(struct obs_output *output, const struct encoder_packet *out);
bool obs_output_add_caption_cc_pending(struct obs_output *output, const struct encoder_packet *out)
{
	return add_caption_track(output, out)->caption_data.size > 0;
}

/* One queued CEA-608 triplet off the front of the track's queue. */
void obs_output_add_caption_pop_cc(struct obs_output *output, const struct encoder_packet *out, uint8_t triplet[3]);
void obs_output_add_caption_pop_cc(struct obs_output *output, const struct encoder_packet *out, uint8_t triplet[3])
{
	deque_pop_front(&add_caption_track(output, out)->caption_data, triplet, 3 * sizeof(uint8_t));
}

/* A new popon CEA-708 frame, cea708_init(cea708, 0); the SEI message
 * obs_output_add_caption_sei_append_cea708() renders it into frees it. */
cea708_t *obs_output_add_caption_cea708_new(void);
cea708_t *obs_output_add_caption_cea708_new(void)
{
	cea708_t *cea708 = bmalloc(sizeof(*cea708));
	cea708_init(cea708, 0); // set up a new popon frame
	return cea708;
}

void obs_output_add_caption_cea708_add(cea708_t *cea708, uint8_t cc_type, uint16_t cc_data);
void obs_output_add_caption_cea708_add(cea708_t *cea708, uint8_t cc_type, uint16_t cc_data)
{
	cea708_add_cc_data(cea708, 1, (cea708_cc_type_t)cc_type, cc_data);
}

void obs_output_add_caption_sei_append_cea708(sei_t *sei, cea708_t *cea708);
void obs_output_add_caption_sei_append_cea708(sei_t *sei, cea708_t *cea708)
{
	sei_message_t *msg = sei_message_new(sei_type_user_data_registered_itu_t_t35, 0, CEA608_MAX_SIZE);
	msg->size = (size_t)cea708_render(cea708, sei_message_data(msg), sei_message_size(msg));
	sei_message_append(sei, msg);
	bfree(cea708);
}

bool obs_output_add_caption_text_pending(struct obs_output *output, const struct encoder_packet *out);
bool obs_output_add_caption_text_pending(struct obs_output *output, const struct encoder_packet *out)
{
	return add_caption_track(output, out)->caption_head != NULL;
}

/* The head caption text's frame, rendered into the SEI. */
void obs_output_add_caption_sei_from_text(struct obs_output *output, const struct encoder_packet *out, sei_t *sei);
void obs_output_add_caption_sei_from_text(struct obs_output *output, const struct encoder_packet *out, sei_t *sei)
{
	caption_frame_t cf;
	caption_frame_init(&cf);
	caption_frame_from_text(&cf, &add_caption_track(output, out)->caption_head->text[0]);

	sei_from_caption_frame(sei, &cf);
}

void obs_output_add_caption_pop_text(struct obs_output *output, const struct encoder_packet *out);
void obs_output_add_caption_pop_text(struct obs_output *output, const struct encoder_packet *out)
{
	struct caption_track_data *ctrack = add_caption_track(output, out);
	struct caption_text *next = ctrack->caption_head->next;
	bfree(ctrack->caption_head);
	ctrack->caption_head = next;
}

/* sei_render(): a bmalloc'd buffer of sei_render_size() bytes, of which
 * *size were written. The caller frees it with bfree(). */
uint8_t *obs_output_add_caption_sei_render(sei_t *sei, size_t *size);
uint8_t *obs_output_add_caption_sei_render(sei_t *sei, size_t *size)
{
	uint8_t *data = bmalloc(sei_render_size(sei));
	*size = sei_render(sei, data);
	return data;
}

/* The AV1 metadata OBU (ITU-T T.35) around the SEI's payload: a bmalloc'd
 * buffer, or NULL. The caller frees it with bfree(). */
uint8_t *obs_output_add_caption_av1_obu(sei_t *sei, size_t *obu_size);
uint8_t *obs_output_add_caption_av1_obu(sei_t *sei, size_t *obu_size)
{
	uint8_t *data = NULL;
	uint8_t *obu_buffer = NULL;
	size_t size = extract_buffer_from_sei(sei, &data);
	*obu_size = 0;
	metadata_obu(data, size, &obu_buffer, obu_size, METADATA_TYPE_ITUT_T35);
	if (data) {
		bfree(data);
	}
	return obu_buffer;
}

/* The new packet: a reference count, then the old packet's data and the
 * caption bytes. The old packet is released; its other fields stay. */
void obs_output_add_caption_replace_packet(struct encoder_packet *out, const uint8_t *caption, size_t caption_size);
void obs_output_add_caption_replace_packet(struct encoder_packet *out, const uint8_t *caption, size_t caption_size)
{
	struct encoder_packet backup = *out;
	long ref = 1;
	DARRAY(uint8_t) out_data;
	da_init(out_data);
	da_push_back_array(out_data, (uint8_t *)&ref, sizeof(ref));
	da_push_back_array(out_data, out->data, out->size);
	da_push_back_array(out_data, caption, caption_size);
	obs_encoder_packet_release(out);

	*out = backup;
	out->data = (uint8_t *)out_data.array + sizeof(ref);
	out->size = out_data.num - sizeof(ref);
}

void obs_output_add_caption_bfree(void *ptr);
void obs_output_add_caption_bfree(void *ptr)
{
	bfree(ptr);
}
