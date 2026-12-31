#!/usr/bin/env -S uv run --script
"""An encoder group has one Rust owner (#7706): its lock, members and state.

    uv run --no-project python -m unittest ci/test_encoder_group_field_access.py

A group's `mutex`, `encoders` and state (STATE_FIELDS) stay in
`struct obs_encoder_group`, and each member's `encoder_group` in `struct obs_encoder`, because the unchanged C tests
read and write them. The code that uses them is
`rust/obs-core/src/ffi/encoder_group.rs`, which reaches them through
`libobs/obs-encoder-group-fields.c.h`. The files listed below are the other ones
that name them:

- REFERENCE: the original C (in obs-encoder-group-reconfig.c.h, `group` is a copy
  of the reconfigure fields), compiled for `libobs-c-reference` and the Tier 3
  oracle, never in the hybrid build.
- LIFECYCLE: C that creates the mutex with the group and destroys it after the
  last thread used it.
- IDENTITY: C that hands out which group an encoder is in, only to compare it.
- LIVE_C: the GPU encode loop, still C, which reads the start timestamp under the
  mutex.
- CMOCKA_FIELD_USERS: the C tests that name the fields. They are why the fields
  are C-stored.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

STATE_FIELDS = (
    "destroy_on_stop",
    "num_encoders_started",
    "start_timestamp",
    "frame_rate_divisors_lcm",
    "reconfigure_request",
    "next_pts",
    "encoders_updated_next_pts",
    "encoders_reconfigured",
    "reconfigure_again",
)

FIELD = re.compile(
    r"(?:->|\.)encoder_group\b|\b(?:\w+_)?group->(?:mutex|encoders|"
    + "|".join(STATE_FIELDS)
    + r")\b"
)

OWNER = "libobs/obs-encoder-group-fields.c.h"

REFERENCE = (
    "libobs/obs-encoder-add-connection.c.h",
    "libobs/obs-encoder-group-lifecycle.c.h",
    "libobs/obs-encoder-group-num-started.c.h",
    "libobs/obs-encoder-group-reconfig.c.h",
    "libobs/obs-encoder-group-reconfigure-request-support.c.h",
    "libobs/obs-encoder-group-reconfigure-request.c.h",
    "libobs/obs-encoder-interleave-info.c.h",
    "libobs/obs-encoder-receive-video.c.h",
    "libobs/obs-encoder-remove-connection-support.c.h",
    "libobs/obs-encoder-remove-connection.c.h",
    "libobs/obs-encoder-set-group.c.h",
    "libobs/obs-encoder-stop.c.h",
    "libobs/obs-encoder-update-support.c.h",
    "libobs/obs-encoder-update.c.h",
    "libobs/obs-video-start-ready-encoder-groups.c.h",
)

LIFECYCLE = ("libobs/obs-encoder-group-lifecycle-fields.c.h",)

IDENTITY = ("libobs/obs-encoder-interleave-info-fields.c.h",)

LIVE_C = ("libobs/obs-video-gpu-encode.c.h",)

CMOCKA_FIELD_USERS = (
    "test/cmocka/output_interleave_fields_stub.c",
    "test/cmocka/test_encoder_add_connection.c",
    "test/cmocka/test_encoder_destroy.c",
    "test/cmocka/test_encoder_gpu_gates_steps.c",
    "test/cmocka/test_encoder_group_lifecycle.c",
    "test/cmocka/test_encoder_group_lifecycle_api.c",
    "test/cmocka/test_encoder_group_move.c",
    "test/cmocka/test_encoder_group_restart.c",
    "test/cmocka/test_encoder_remove_connection.c",
    "test/cmocka/test_encoder_set_group.c",
    "test/cmocka/test_encoder_stop.c",
    "test/cmocka/test_encoder_update.c",
    "test/cmocka/test_output_interleave.c",
    "test/cmocka/test_video_start_ready_encoder_groups.c",
)


def strip_comments(text: str) -> str:
    """Blank out C comments, keeping each newline so line numbers stay right."""
    text = re.sub(
        r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S
    )
    return re.sub(r"//[^\n]*", "", text)


def users(paths: list[Path]) -> list[str]:
    """The files among `paths` whose code names a group's lock or members, sorted."""
    return sorted(
        path.relative_to(ROOT).as_posix()
        for path in paths
        if FIELD.search(
            strip_comments(path.read_text(encoding="utf-8", errors="replace"))
        )
    )


class EncoderGroupFieldAccess(unittest.TestCase):
    maxDiff = None

    def test_only_the_owner_and_the_listed_c_name_the_fields(self) -> None:
        roots = ("libobs", "plugins", "frontend", "shared")
        sources = [p for d in roots for p in (ROOT / d).rglob("*.[ch]*") if p.is_file()]
        self.assertEqual(
            sorted((OWNER, *REFERENCE, *LIFECYCLE, *IDENTITY, *LIVE_C)),
            users(sources),
            "an encoder group is Rust-owned: go through "
            "rust/obs-core/src/ffi/encoder_group.rs (issue #7706)",
        )

    def test_the_reference_files_are_not_in_the_hybrid_build(self) -> None:
        groups = ROOT / "libobs/build"
        for name in REFERENCE:
            include = f'#include "{name}"'
            compiled = [
                p.name
                for p in groups.glob("*.h.c")
                if include in p.read_text(encoding="utf-8")
            ]
            self.assertTrue(compiled, name)
            self.assertTrue(
                all(".ported-" in group for group in compiled), f"{name}: {compiled}"
            )

    def test_the_c_tests_that_pin_the_fields_are_listed(self) -> None:
        self.assertEqual(
            sorted(CMOCKA_FIELD_USERS),
            users(sorted((ROOT / "test/cmocka").glob("*.c"))),
            "a cmocka test names an encoder group's lock or members: list it here (issue #7706)",
        )


if __name__ == "__main__":
    unittest.main()
