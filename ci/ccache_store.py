"""The compiler cache a forge-ci host keeps between jobs (#7823)."""
from __future__ import annotations

import os  # noqa: F401
from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path

HOST_STORE = "/opt/forge-cache/ccache"


@dataclass(frozen=True)
class Store:
    directory: Path
    readonly: bool


def find(directory: str, env: Mapping[str, str]) -> Store | None:
    raise NotImplementedError


def compiler_digest(driver: Path) -> str:
    raise NotImplementedError


def namespace(driver: Path) -> str:
    raise NotImplementedError
