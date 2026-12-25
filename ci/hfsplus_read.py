#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""A read-only HFS+ reader: what is really in a volume image, without the tool that wrote it (#7128).

    uv run --no-project ci/hfsplus_read.py volume.raw

ci/macos_dmg.py writes a volume with `hfsplus`, which can lose an entry, a mode or a symlink without failing.
This module reads the catalog B-tree itself (Apple TN1150), so the check does not trust the writer. It covers
what a freshly written, unjournaled image has: every fork inside its eight inline extents. A fork that needs the
extents overflow file is an error, never a silent short read.
"""
from __future__ import annotations

import stat
import struct
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import BinaryIO, Iterator

HEADER = 1024
ROOT_ID = 2
FOLDER, FILE = 1, 2
CUSTOM_ICON = 0x0400  # kHasCustomIcon in FinderInfo.finderFlags


class VolumeError(ValueError):
    pass


@dataclass(frozen=True)
class Fork:
    size: int
    extents: tuple[tuple[int, int], ...]


@dataclass(frozen=True)
class Entry:
    cnid: int
    parent: int
    name: str
    mode: int
    finder_flags: int
    fork: Fork | None  # None for a folder

    @property
    def kind(self) -> str:
        if self.fork is None:
            return "dir"
        return "symlink" if stat.S_ISLNK(self.mode) else "file"


def parse_fork(data: bytes) -> Fork:
    size, _clump, blocks = struct.unpack_from(">QII", data)
    numbers = struct.unpack_from(">16I", data, 16)
    extents = tuple((start, count) for start, count in zip(numbers[::2], numbers[1::2]) if count)
    if sum(count for _, count in extents) != blocks:
        raise VolumeError("a fork uses the extents overflow file, which this reader does not support")
    return Fork(size, extents)


class Volume:
    def __init__(self, image: BinaryIO):
        self.image = image
        header = self._at(HEADER, 512)
        if header[:2] != b"H+":
            raise VolumeError(f"not an HFS+ volume: signature {header[:2]!r}")
        self.created, = struct.unpack_from(">I", header, 16)  # seconds since 1904-01-01
        self.files, self.folders, self.block = struct.unpack_from(">III", header, 32)
        self.catalog = parse_fork(header[272:352])
        self.name = ""
        self.root: Entry | None = None
        self.entries: dict[str, Entry] = {}
        self._load()

    def _at(self, offset: int, size: int) -> bytes:
        self.image.seek(offset)
        data = self.image.read(size)
        if len(data) != size:
            raise VolumeError(f"the image ends inside {size} bytes at {offset}")
        return data

    def chunks(self, fork: Fork, step: int = 1 << 20) -> Iterator[bytes]:
        left = fork.size
        for start, count in fork.extents:
            offset, room = start * self.block, count * self.block
            while room and left:
                size = min(step, room, left)
                yield self._at(offset, size)
                offset, room, left = offset + size, room - size, left - size
        if left:
            raise VolumeError(f"a fork is {left} bytes shorter than its size")

    def data(self, entry: Entry) -> bytes:
        return b"".join(self.chunks(entry.fork)) if entry.fork else b""

    def _records(self) -> Iterator[tuple[int, str, bytes]]:
        tree = b"".join(self.chunks(self.catalog))
        first_leaf, = struct.unpack_from(">I", tree, 14 + 10)
        node_size, = struct.unpack_from(">H", tree, 14 + 18)
        node, seen = first_leaf, set()
        while node:
            if node in seen or not node_size or (node + 1) * node_size > len(tree):
                raise VolumeError(f"the catalog B-tree is damaged at node {node}")
            seen.add(node)
            page = tree[node * node_size:(node + 1) * node_size]
            following, _back, kind, _height, count = struct.unpack_from(">IIbBH", page)
            if kind != -1:
                raise VolumeError(f"catalog node {node} is not a leaf")
            for index in range(count):
                offset, = struct.unpack_from(">H", page, node_size - 2 * (index + 1))
                key_length, parent, length = struct.unpack_from(">HIH", page, offset)
                name = page[offset + 8:offset + 8 + 2 * length].decode("utf-16-be")
                yield parent, name, page[offset + 2 + key_length:]
            node = following

    def _load(self) -> None:
        by_id: dict[int, Entry] = {}
        for parent, name, record in self._records():
            kind, = struct.unpack_from(">h", record)
            if kind not in (FOLDER, FILE):
                continue
            cnid, = struct.unpack_from(">I", record, 8)
            mode, = struct.unpack_from(">H", record, 42)
            flags, = struct.unpack_from(">H", record, 56)
            fork = parse_fork(record[88:168]) if kind == FILE else None
            by_id[cnid] = Entry(cnid, parent, name, mode, flags, fork)
        self.root = by_id.pop(ROOT_ID, None)
        if self.root is None:
            raise VolumeError("the catalog has no root folder")
        self.name = self.root.name
        for entry in by_id.values():
            parts, above = [entry.name], entry.parent
            while above != ROOT_ID:
                if above not in by_id or len(parts) > 256:
                    raise VolumeError(f"{entry.name!r} is not reachable from the root folder")
                parts.append(by_id[above].name)
                above = by_id[above].parent
            self.entries["/".join(reversed(parts))] = entry
        found = (sum(e.fork is not None for e in by_id.values()), sum(e.fork is None for e in by_id.values()))
        if found != (self.files, self.folders):
            raise VolumeError(f"the header counts {self.files} files and {self.folders} folders, the catalog has {found}")


def main(argv: list[str]) -> int:
    with Path(argv[0]).open("rb") as image:
        volume = Volume(image)
        print(f"{volume.name}: {volume.files} files, {volume.folders} folders")
        for path, entry in sorted(volume.entries.items()):
            target = f" -> {volume.data(entry).decode()}" if entry.kind == "symlink" else ""
            print(f"{stat.filemode(entry.mode)} {entry.fork.size if entry.fork else 0:>12} {path}{target}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
