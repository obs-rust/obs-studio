#!/usr/bin/env -S uv run --script
"""The README's "pick one now" card (#7819). Stub: the RED commit."""

from __future__ import annotations

from dataclasses import dataclass

WIDTH = 820
FILTER_URL = ""


@dataclass(frozen=True)
class Pick:
    number: int
    title: str
    priority: str
    size: str


def select(issues: list[dict], limit: int = 5) -> list[Pick]:
    raise NotImplementedError


def shorten(title: str, budget: int) -> str:
    raise NotImplementedError


def render_svg(picks: list[Pick], updated: str) -> str:
    raise NotImplementedError
