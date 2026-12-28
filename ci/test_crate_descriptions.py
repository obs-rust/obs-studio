#!/usr/bin/env -S uv run --script
"""Keep crate descriptions fixed summaries, not per-port lists.

    uv run python -m unittest ci/test_crate_descriptions.py

Each port used to append its file to its crate's one-line `description`,
so every pair of open ports of a crate conflicted on that line. The
per-file record is the port's own file in `rust/README.d/` (#7825).
"""

import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LIMIT = 300


class CrateDescriptionTest(unittest.TestCase):
    def test_descriptions_are_short_fixed_summaries(self):
        long = []
        for manifest in sorted([*ROOT.glob("rust/*/Cargo.toml"), *ROOT.glob("dylints/*/Cargo.toml")]):
            package = tomllib.loads(manifest.read_text(encoding="utf-8")).get("package", {})
            description = package.get("description", "")
            if isinstance(description, str) and len(description) > LIMIT:
                long.append(f"{manifest.relative_to(ROOT)}: {len(description)} chars")
        self.assertEqual(
            long,
            [],
            "Keep crate descriptions a fixed summary of at most "
            f"{LIMIT} characters; record ported files in rust/README.d/ (one file per port), "
            "not Cargo.toml (a conflict hot spot for every open port)",
        )


if __name__ == "__main__":
    unittest.main()
