#!/usr/bin/env -S uv run --script
"""Keep the three copyable README prompts in sync with docs/worker-prompt.md."""

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FENCE = re.compile(r"^```text\n(.*?)^```$", re.S | re.M)


class ReadmeWorkerPromptTest(unittest.TestCase):
    def setUp(self):
        readme = (ROOT / "README.md").read_text(encoding="utf-8")
        self.intro = readme.split("\n# Install", 1)[0]
        self.prompts = FENCE.findall(self.intro)

    def test_clone_before_prompting(self):
        clone = "git clone https://github.com/obs-rust/obs-studio.git\ncd obs-studio"
        self.assertIn(clone, self.intro.partition("```text")[0])
        self.assertIn("agent-assisted pull requests only", self.intro.lower())
        skill = ".claude/skills/obs-worker/SKILL.md"
        self.assertIn(f"({skill})", self.intro)
        self.assertTrue((ROOT / skill).is_file())

    def test_prompts_match_canonical_file(self):
        canonical = (ROOT / "docs/worker-prompt.md").read_text(encoding="utf-8")
        self.assertEqual(self.prompts, FENCE.findall(canonical))

    def test_issue_pick_specific_bug_and_general_loop(self):
        self.assertEqual(self.prompts, [
            "Read the worker skill and work on issue #<NUMBER FROM THE CARD>\n",
            "Read the worker skill and fix bug <INSERT BUG DESCRIPTION HERE>\n",
            "/loop 10m Read the worker skill select the next thing to work on and do it\n",
        ])


if __name__ == "__main__":
    unittest.main()
