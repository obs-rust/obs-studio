#!/usr/bin/env -S uv run --script
"""build-macos keeps xcodebuild's raw output and shows it when the build fails.

obs-rust/obs-studio#7096: the macOS arm64 release gate failed at
run_xcodebuild with only "script execution error", because xcbeautify drops
the xcodebuild lines that explain a script-phase or signing failure.
"""

from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / ".github/scripts/build-macos"


def run_xcodebuild_body() -> str:
    text = SCRIPT.read_text()
    start = text.index("run_xcodebuild() {")
    end = text.index("local -a build_args=(", start)
    return text[start:end]


class BuildMacosXcodebuildLog(unittest.TestCase):
    def test_raw_output_is_teed_to_a_log(self):
        body = run_xcodebuild_body()
        self.assertRegex(body, r"xcodebuild \$\{@\} 2>&1 \| tee \$\{raw_log\} \| xcbeautify")
        self.assertIn("RUNNER_TEMP", body)

    def test_failure_prints_raw_errors_and_tail_then_fails(self):
        body = run_xcodebuild_body()
        # The status is captured without tripping ERR_EXIT, then re-raised.
        self.assertIn("|| xc_status=$?", body)
        self.assertRegex(body, r"return \$\{xc_status\}")
        failure = body[body.index("if (( xc_status ))"):]
        self.assertIn("grep", failure)
        self.assertRegex(failure, r"tail -n 200 \$\{raw_log\}")

    def test_push_and_pr_renderers_are_kept(self):
        body = run_xcodebuild_body()
        self.assertIn("terminal", body)
        self.assertIn("github-actions", body)
        self.assertTrue(re.search(r"GITHUB_EVENT_NAME\} == push", body))


if __name__ == "__main__":
    unittest.main()
