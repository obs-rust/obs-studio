#!/usr/bin/env -S uv run --script
"""Select Tier 2 scheduling without changing either backend's test registry."""

import json
import os


def matrix() -> dict[str, list[str]]:
    # Every event: the serial tests on their own runners. On one runner they
    # added about 100 s to the critical path of each PR and queue run.
    # CTest keeps RUN_SERIAL isolation within each backend.
    return {"mode": ["OFF", "ON"], "part": ["suite", "serial-1-of-2", "serial-2-of-2"]}


def main() -> None:
    line = "matrix=" + json.dumps(matrix(), separators=(",", ":"))
    print(line)
    with open(os.environ["GITHUB_OUTPUT"], "a") as output:
        output.write(line + "\n")


if __name__ == "__main__":
    main()
