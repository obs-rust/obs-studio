#include "libobs/build/libobs.pch.h"

/* The caption insertion the interleaver runs on each video packet it
 * sends (#6938). Moved verbatim out of obs-output.c.h. */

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

static const uint8_t nal_start[4] = {0, 0, 0, 1};

#ifdef ENABLE_HEVC
#define CAPTION_HEVC true
#else
#define CAPTION_HEVC false
#endif

static bool add_caption(struct obs_output *output, struct encoder_packet *out)
{
	struct encoder_packet backup = *out;
	sei_t sei;
	uint8_t *data = NULL;
	/* Only set when the packet carries a caption; reading it without
	 * a caption is guarded below. Starting at zero silences MSVC's C4701
	 * "potentially uninitialized" at /W4 without changing behavior. */
	size_t size = 0;
	long ref = 1;
	uint32_t carrier;

	/* The carrier and the priority gate: obs-output-caption.c. A codec
	 * with no carrier still takes the caption off the queue below. */
	if (!obs_output_caption_begin(out->encoder->info.codec, CAPTION_HEVC, out->priority, &carrier))
		return false;

	bool avc = carrier == OBS_OUTPUT_CAPTION_AVC;
	bool hevc = carrier == OBS_OUTPUT_CAPTION_HEVC;
	bool av1 = carrier == OBS_OUTPUT_CAPTION_AV1;

	struct caption_track_data *ctrack = output->caption_tracks[out->track_idx];
	if (!ctrack) {
		blog(LOG_DEBUG, "Caption track for index: %lu has not been initialized", out->track_idx);
		return false;
	}

#ifdef ENABLE_HEVC
	/* The suffix SEI's NAL unit header, from the packet's own after its
	 * start code: obs-output-caption.c. */
	uint8_t hevc_nal_header[2];
	if (hevc && !obs_output_caption_hevc_sei_header_sized(out->data, out->size, hevc_nal_header)) {
		/* We shouldn't ever see this unless we start getting
		 * packets without annex-b start codes. */
		blog(LOG_DEBUG, "Annex-B start code not found. We may not "
				"generate a valid HEVC NAL unit header "
				"for our caption");
		return false;
	}
#endif
	sei_init(&sei, 0.0);

	if (ctrack->caption_data.size > 0) {

		cea708_t cea708;
		cea708_init(&cea708, 0); // set up a new popon frame
		void *caption_buf = bzalloc(3 * sizeof(uint8_t));

		while (ctrack->caption_data.size > 0) {
			deque_pop_front(&ctrack->caption_data, caption_buf, 3 * sizeof(uint8_t));

			/* Only CEA-608 field 1 data, no padding, no zero and
			 * odd parity: obs-output-caption.c. */
			uint16_t captionData;
			if (!obs_output_caption_cc_keep(caption_buf, &captionData))
				continue;

			cea708_add_cc_data(&cea708, 1, ((uint8_t *)caption_buf)[0] & 0x3, captionData);
		}

		bfree(caption_buf);

		sei_message_t *msg = sei_message_new(sei_type_user_data_registered_itu_t_t35, 0, CEA608_MAX_SIZE);
		msg->size = (size_t)cea708_render(&cea708, sei_message_data(msg), sei_message_size(msg));
		sei_message_append(&sei, msg);
	} else if (ctrack->caption_head) {
		caption_frame_t cf;
		caption_frame_init(&cf);
		caption_frame_from_text(&cf, &ctrack->caption_head->text[0]);

		sei_from_caption_frame(&sei, &cf);

		struct caption_text *next = ctrack->caption_head->next;
		bfree(ctrack->caption_head);
		ctrack->caption_head = next;
	}

	if (avc || hevc || av1) {
		/* The new packet: a reference count, then the old packet's
		 * data and the caption. Only codecs that carry the caption
		 * need it; for any other codec the packet stays as it is. */
		DARRAY(uint8_t) out_data;
		da_init(out_data);
		da_push_back_array(out_data, (uint8_t *)&ref, sizeof(ref));
		da_push_back_array(out_data, out->data, out->size);

		if (avc || hevc) {
			data = bmalloc(sei_render_size(&sei));
			size = sei_render(&sei, data);
		}
		/* In each of these specs there is an identical structure that
		 * carries caption information. It is named slightly differently
		 * in each one. The metadata_itut_t35 in AV1 or the
		 * user_data_registered_itu_t_t35 in HEVC/AVC. We have an AVC
		 * SEI wrapped version of that here. We will strip it out and
		 * repackage it slightly to fit the different codec carrying
		 * mechanisms. A slightly modified SEI for HEVC and a metadata
		 * OBU for AV1. */
		if (avc) {
			/* TODO: SEI should come after AUD/SPS/PPS,
			 * but before any VCL */
			da_push_back_array(out_data, nal_start, 4);
			da_push_back_array(out_data, data, size);
#ifdef ENABLE_HEVC
		} else if (hevc) {
			/* Only first NAL (VPS/PPS/SPS) should use the 4 byte
			 * start code. SEIs use 3 byte version */
			da_push_back_array(out_data, nal_start + 1, 3);
			/* The HEVC NAL unit header is 2 byte instead of
			 * one, otherwise everything else is the
			 * same. */
			da_push_back_array(out_data, hevc_nal_header, 2);
			da_push_back_array(out_data, &data[1], size - 1);
#endif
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
		if (data) {
			bfree(data);
		}
		obs_encoder_packet_release(out);

		*out = backup;
		out->data = (uint8_t *)out_data.array + sizeof(ref);
		out->size = out_data.num - sizeof(ref);
	}
	sei_free(&sei);
	return avc || hevc || av1;
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef CAPTION_HEVC
