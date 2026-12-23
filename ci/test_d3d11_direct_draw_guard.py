"""Guards that close the CI testing gap behind obs-rust/obs-studio#7424 & #7545.

Commit c83545499 (#7229) deferred D3D11 shader/SRV binds into device_draw(),
leaving gs_device::HasBadNV12Output()'s direct context->Draw(4, 0) calls
unbound on Windows GPUs. Unit tests covered D3D11PipelineState in isolation,
but nothing checked every direct context->Draw* call site across libobs-d3d11/
or verified probe cleanup and post-log GPU prefetch ordering.
"""

from __future__ import annotations

import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
D3D11_DIR = ROOT / "libobs-d3d11"
D3D11_SUBSYSTEM = D3D11_DIR / "d3d11-subsystem.cpp.hpp"
OBS_APP = ROOT / "frontend" / "OBSApp.cpp.hpp"

DRAW_CALL_RE = re.compile(
    r"\bcontext->Draw(?:IndexedInstancedIndirect|InstancedIndirect|IndexedInstanced|Indexed|Instanced|Auto)?\s*\("
)
FLUSH_THEN_DRAW_RE = re.compile(r"\bFlushThenDraw\s*\(")


def _extract_balanced(text: str, open_idx: int, open_ch: str, close_ch: str) -> int:
    depth = 0
    for idx in range(open_idx, len(text)):
        ch = text[idx]
        if ch == open_ch:
            depth += 1
        elif ch == close_ch:
            depth -= 1
            if depth == 0:
                return idx + 1
    raise AssertionError(f"unterminated {open_ch}...{close_ch} starting at {open_idx}")


def _extract_function_span(text: str, signature: str) -> tuple[int, int]:
    start = text.find(signature)
    if start == -1:
        raise AssertionError(f"signature not found: {signature!r}")
    brace = text.find("{", start)
    if brace == -1:
        raise AssertionError(f"opening brace not found for: {signature!r}")
    return start, _extract_balanced(text, brace, "{", "}")


def _flush_then_draw_spans(text: str) -> list[tuple[int, int]]:
    spans: list[tuple[int, int]] = []
    for match in FLUSH_THEN_DRAW_RE.finditer(text):
        open_paren = match.end() - 1
        spans.append((match.start(), _extract_balanced(text, open_paren, "(", ")")))
    return spans


def _strip_comments_preserving_length(text: str) -> str:
    def _blank(match: re.Match[str]) -> str:
        return "".join("\n" if ch == "\n" else " " for ch in match.group(0))

    text = re.sub(r"/\*.*?\*/", _blank, text, flags=re.S)
    return re.sub(r"//[^\n]*", _blank, text)


class TestD3D11DirectDrawGuard(unittest.TestCase):
    def test_no_unguarded_direct_context_draws_in_libobs_d3d11(self) -> None:
        subsystem_text = _strip_comments_preserving_length(
            D3D11_SUBSYSTEM.read_text(encoding="utf-8")
        )
        device_draw_span = _extract_function_span(subsystem_text, "void device_draw(")

        offenders: list[str] = []
        for path in sorted(D3D11_DIR.rglob("*.hpp")):
            raw = path.read_text(encoding="utf-8")
            cleaned = _strip_comments_preserving_length(raw)
            flush_spans = _flush_then_draw_spans(cleaned)
            for match in DRAW_CALL_RE.finditer(cleaned):
                pos = match.start()
                in_device_draw = (
                    path == D3D11_SUBSYSTEM
                    and device_draw_span[0] <= pos < device_draw_span[1]
                )
                in_flush_call = any(s <= pos < e for s, e in flush_spans)
                if not (in_device_draw or in_flush_call):
                    lineno = raw.count("\n", 0, pos) + 1
                    line = raw.splitlines()[lineno - 1].strip()
                    offenders.append(f"{path.relative_to(ROOT)}:{lineno}: {line}")

        self.assertEqual(
            offenders,
            [],
            "Direct context->Draw* call outside device_draw() or "
            "obs_d3d11::FlushThenDraw():\n" + "\n".join(offenders),
        )

    def test_nv12_probe_uses_full_cleanup_and_logs_device_removed_reason(self) -> None:
        text = D3D11_SUBSYSTEM.read_text(encoding="utf-8")
        start = text.find("bool gs_device::HasBadNV12Output()")
        self.assertNotEqual(start, -1)
        end = text.find("static bool increase_maximum_frame_latency", start)
        self.assertNotEqual(end, -1)
        probe = text[start:end]

        self.assertIn("obs_d3d11::UnbindOnce", probe)
        self.assertIn("obs_d3d11::CleanupDirectDrawProbe", probe)
        self.assertIn("obs_d3d11::FlushThenDraw", probe)
        self.assertIn("GetDeviceRemovedReason()", probe)

    def test_gpu_status_prefetch_does_not_run_before_log_init_in_app_init(self) -> None:
        text = OBS_APP.read_text(encoding="utf-8")
        app_start, app_end = _extract_function_span(text, "void OBSApp::AppInit()")
        obs_start, obs_end = _extract_function_span(text, "bool OBSApp::OBSInit()")

        self.assertNotIn("GpuStatus::Prefetch()", text[app_start:app_end])
        self.assertIn("GpuStatus::Prefetch()", text[obs_start:obs_end])


if __name__ == "__main__":
    unittest.main()
