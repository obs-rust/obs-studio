"""Compile the virtual camera unity source against the untouched win-dshow scaler."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
SHARED = ROOT / "shared/obs-tiny-nv12-scale"
HARNESS = r"""
#include <assert.h>
#include <stdlib.h>
#include <stdio.h>
#include "shared/obs-tiny-nv12-scale/build/tiny-nv12-scale.core+.h.c"

void reference_scale(nv12_scale_t *, uint8_t *, const uint8_t *);

static void compare(int sw, int sh, int dw, int dh)
{
    size_t in = sw * sh * 3 / 2, out = dw * dh * 2;
    unsigned char *src = malloc(in + 1), *a = malloc(out + 2), *b = malloc(out + 2);
    assert(src && a && b);
    for (size_t i = 0; i < in; ++i)
        src[i + 1] = (unsigned char)(i * 73 + i / 7 + i / 256);
    for (int f = TARGET_FORMAT_NV12; f <= TARGET_FORMAT_YUY2; ++f) {
        if (f == TARGET_FORMAT_YUY2 && ((sw | sh | dw | dh) & 1))
            continue;
        nv12_scale_t s;
        nv12_scale_init(&s, (enum target_format)f, dw, dh, sw, sh);
        memset(a, 0xa5, out + 2);
        memset(b, 0xa5, out + 2);
        reference_scale(&s, a + 1, src + 1);
        nv12_do_scale(&s, b + 1, src + 1);
        if (memcmp(a, b, out + 2)) {
            fprintf(stderr, "%dx%d -> %dx%d format %d\n", sw, sh, dw, dh, f);
            abort();
        }
    }
    free(b);
    free(a);
    free(src);
}

int main(void)
{
    for (int w = 2; w <= 70; w += 2) {
        compare(w, 6, w, 6);
        compare(w, 8, w, 14);
        compare(w * 2, 12, w, 6);
        compare(w, 6, w * 2, 6);
        compare(w, 6, w * 2, 14);
        compare(w, 14, w * 2, 6);
        for (int d = 2; d <= 70; d += 2)
            compare(w, 10, d, 14);
    }
    compare(1920, 1080, 1280, 720);
    compare(1280, 720, 1920, 1080);
    compare(3840, 2160, 1920, 1080);
    compare(4102, 8, 4126, 6);
    compare(1920, 1080, 3840, 2160);
    compare(2050, 8, 4100, 6);
    compare(17, 8, 34, 6);
    compare(1280, 720, 1920, 2160);
    compare(1822, 6, 4126, 16);
    compare(4102, 6, 4126, 16);
    compare(14, 8, 9, 13);
    compare(8204, 12, 4102, 6);
    compare(3, 6, 3, 6);
    compare(35, 8, 35, 6);
    compare(2049, 8, 2049, 6);
    compare(14, 8, 9, 5);
    return 0;
}
"""

AXIS = r"""
#include <assert.h>
#include "shared/obs-tiny-nv12-scale/build/tiny-nv12-scale.core+.h.c"
int main(void)
{
    // A truncated 16.16 step misses the exact boundary at x = 3.
    const unsigned sizes[][2] = {{4, 6}, {10, 6}, {65534, 65538}, {2147483647, 97}};
    for (unsigned i = 0; i < sizeof(sizes) / sizeof(*sizes); i++) {
        unsigned src = sizes[i][0], dst = sizes[i][1];
        struct nv12_axis axis = nv12_axis_init(src, dst);
        for (unsigned x = 0; x < dst; x++)
            assert(nv12_next(&axis) == (uint64_t)x * src / dst);
    }
}
"""


class TinyNV12(unittest.TestCase):
    def check_c(self, source, *flags):
        with tempfile.TemporaryDirectory() as tmp:
            exe = Path(tmp) / "check"
            cc = os.environ.get("CC", "cc")
            oracle = Path(tmp) / "baseline.o"
            subprocess.run(
                [cc, "-O2", "-Dnv12_scale_init=reference_init", "-Dnv12_do_scale=reference_scale",
                 "-c", "plugins/win-dshow/tiny-nv12-scale.c", "-o", oracle],
                cwd=ROOT, check=True,
            )
            subprocess.run(
                [cc, oracle, "-std=c11", "-O2", "-I.", f"-I{SHARED}",
                 *flags, "-x", "c", "-", "-o", exe],
                cwd=ROOT, input=source, text=True, check=True,
            )
            subprocess.run([exe], check=True)

    def test_coordinates(self):
        self.check_c(AXIS)

    def test_pixels(self):
        self.check_c(HARNESS)
        self.check_c(HARNESS, "-DNV12_DISABLE_SIMD")


if __name__ == "__main__":
    unittest.main()
