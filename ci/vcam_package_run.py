#!/usr/bin/env -S uv run --no-project --script
"""RED stub (#7320): the newest successful run, as the workflow does today."""

from __future__ import annotations


def pick_run(runs, artifacts_of, platform):
    return (runs[0], f"obs-studio-{platform}-3191d23fc9") if runs else None
