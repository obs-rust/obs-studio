/* Test-only oracle: the original shared/media-playback/media-playback/decode.c.h,
 * unmodified (build.rs copies it after its precompiled header), with its
 * exports renamed to oracle_* so it can link next to the Rust decoder. It runs
 * over the FFmpeg stand-in of media_decode_ffmpeg.c. */
#include "media_decode_env.h"

#define hw_priority oracle_mp_decode_hw_priority
#define mp_decode_init oracle_mp_decode_init
#define mp_decode_free oracle_mp_decode_free
#define mp_decode_clear_packets oracle_mp_decode_clear_packets
#define mp_decode_push_packet oracle_mp_decode_push_packet
#define mp_decode_next oracle_mp_decode_next
#define mp_decode_is_keyframe oracle_mp_decode_is_keyframe
#define mp_decode_flush oracle_mp_decode_flush

/* decode.h declared the unrenamed functions. */
bool mp_decode_init(struct mp_media *media, enum AVMediaType type, bool hw);
void mp_decode_free(struct mp_decode *decode);
void mp_decode_clear_packets(struct mp_decode *decode);
void mp_decode_push_packet(struct mp_decode *decode, AVPacket *pkt);
bool mp_decode_next(struct mp_decode *decode);
bool mp_decode_is_keyframe(const struct mp_decode *decode, const AVFrame *frame);
void mp_decode_flush(struct mp_decode *decode);

#include "media-decode-original.inc"
