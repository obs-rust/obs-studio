/* Test-only oracle: the original replay buffer's bookkeeping
 * (legacy/obs-ffmpeg-replay-buffer.inc, #7693) on packets without data. It
 * counts the references that the original takes and drops.
 *
 * The original never returns from replay_buffer_purge() when the buffer is
 * empty and the new packet alone is past a limit. The oracle leaves the loop
 * there and reports it. */
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

#include <obs.h>
#include <util/darray.h>
#include <util/deque.h>

struct oracle_replay_packet {
	int64_t pts;
	int64_t dts;
	int64_t dts_usec;
	uint64_t size;
	uint64_t id;
	uint32_t track;
	int32_t timebase_den;
	bool video;
	bool keyframe;
};

typedef DARRAY(struct encoder_packet) mux_packets_t;

/* What the original uses of struct ffmpeg_muxer. */
struct ffmpeg_muxer {
	struct deque packets;
	mux_packets_t mux_packets;
	int64_t cur_size;
	int64_t cur_time;
	int64_t max_size;
	int64_t max_time;
	int64_t save_ts;
	int keyframes;

	int64_t references;
	bool endless;
};

static _Thread_local struct ffmpeg_muxer *oracle_replay_owner;
/* Set while a packet is pushed. */
static _Thread_local bool oracle_replay_pushing;

static void oracle_replay_ref(struct encoder_packet *dst, struct encoder_packet *src)
{
	oracle_replay_owner->references++;
	*dst = *src;
}

/* As the real one, a cleared packet has no reference to drop. */
static void oracle_replay_release(struct encoder_packet *packet)
{
	if (packet->data)
		oracle_replay_owner->references--;
	memset(packet, 0, sizeof(*packet));
}

/* The condition of each `while`: false where the original would never end. */
static bool oracle_replay_goes_on(bool condition)
{
	if (condition && oracle_replay_pushing && !oracle_replay_owner->packets.size) {
		oracle_replay_owner->endless = true;
		return false;
	}
	return condition;
}

void oracle_replay_buffer_sort_packets(mux_packets_t *packets);

#define replay_buffer_sort_packets oracle_replay_buffer_sort_packets
#define obs_encoder_packet_ref oracle_replay_ref
#define obs_encoder_packet_release oracle_replay_release
#define while(condition) while (oracle_replay_goes_on(condition))
#include "../legacy/obs-ffmpeg-replay-buffer.inc"
#undef while
#undef obs_encoder_packet_release
#undef obs_encoder_packet_ref

struct ffmpeg_muxer *oracle_replay_new(int64_t max_size, int64_t max_time);
bool oracle_replay_push(struct ffmpeg_muxer *stream, const struct oracle_replay_packet *packet);
size_t oracle_replay_count(const struct ffmpeg_muxer *stream);
void oracle_replay_buffered(struct ffmpeg_muxer *stream, size_t index, struct oracle_replay_packet *out);
size_t oracle_replay_save(struct ffmpeg_muxer *stream, bool sort, struct oracle_replay_packet *out);
int64_t oracle_replay_free(struct ffmpeg_muxer *stream);

struct ffmpeg_muxer *oracle_replay_new(int64_t max_size, int64_t max_time)
{
	struct ffmpeg_muxer *stream = bzalloc(sizeof(*stream));
	stream->max_size = max_size;
	stream->max_time = max_time;
	return stream;
}

/* False where the original would never return. */
bool oracle_replay_push(struct ffmpeg_muxer *stream, const struct oracle_replay_packet *in)
{
	static uint8_t data;
	struct encoder_packet packet = {
		.data = &data,
		.size = (size_t)in->size,
		.pts = in->pts,
		.dts = in->dts,
		.timebase_num = 1,
		.timebase_den = in->timebase_den,
		.type = in->video ? OBS_ENCODER_VIDEO : OBS_ENCODER_AUDIO,
		.keyframe = in->keyframe,
		.dts_usec = in->dts_usec,
		.sys_dts_usec = (int64_t)in->id,
		.track_idx = in->track,
	};
	oracle_replay_owner = stream;
	stream->endless = false;
	oracle_replay_pushing = true;
	replay_buffer_push(stream, &packet);
	oracle_replay_pushing = false;
	return !stream->endless;
}

size_t oracle_replay_count(const struct ffmpeg_muxer *stream)
{
	return stream->packets.size / sizeof(struct encoder_packet);
}

static void oracle_replay_out(const struct encoder_packet *packet, struct oracle_replay_packet *out)
{
	*out = (struct oracle_replay_packet){
		.pts = packet->pts,
		.dts = packet->dts,
		.dts_usec = packet->dts_usec,
		.size = packet->size,
		.id = (uint64_t)packet->sys_dts_usec,
		.track = (uint32_t)packet->track_idx,
		.timebase_den = packet->timebase_den,
		.video = packet->type == OBS_ENCODER_VIDEO,
		.keyframe = packet->keyframe,
	};
}

void oracle_replay_buffered(struct ffmpeg_muxer *stream, size_t index, struct oracle_replay_packet *out)
{
	oracle_replay_out(deque_data(&stream->packets, index * sizeof(struct encoder_packet)), out);
}

/* What the mux thread gets to write: `out` has room for every packet. */
size_t oracle_replay_save(struct ffmpeg_muxer *stream, bool sort, struct oracle_replay_packet *out)
{
	oracle_replay_owner = stream;
	replay_buffer_snapshot(stream);
	if (sort)
		oracle_replay_buffer_sort_packets(&stream->mux_packets);

	const size_t count = stream->mux_packets.num;
	for (size_t i = 0; i < count; i++) {
		oracle_replay_out(&stream->mux_packets.array[i], &out[i]);
		oracle_replay_release(&stream->mux_packets.array[i]);
	}
	da_free(stream->mux_packets);
	return count;
}

/* The references that are left, which should be none. */
int64_t oracle_replay_free(struct ffmpeg_muxer *stream)
{
	oracle_replay_owner = stream;
	replay_buffer_clear(stream);
	const int64_t references = stream->references;
	bfree(stream);
	return references;
}
