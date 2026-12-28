/* Unity group (BUILD.md): the C reference of the codec headers and AV1 packets the hybrid build takes from Rust. Apart from
 * obs-outputs.mux-c-reference, whose FLV writer needs librtmp's AMF encoders: the MP4 tests link no librtmp. */

#include "plugins/obs-outputs/build/obs-outputs-mux-c-reference.pch.h"

#include "plugins/obs-outputs/rtmp-av1-c-reference.c.h"
#include "plugins/obs-outputs/rtmp-hevc-c-reference.c.h"
