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

DRAW_CALL_RE = re.compile(r"\bcontext->Draw(?:Indexed|Instanced)?\s*\(")


def _extract_function_body(text: str, signature: str) -> str:
    start = text.find(signature)
    if start == -1:
        raise AssertionError(f"signature not found: {signature!r}")
    brace = text.find("{", start)
    if brace == -1:
        raise AssertionError(f"opening brace not found for: {signature!r}")
    depth = 0
    for idx in range(brace, len(text)):
        ch = text[idx]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return text[start : idx + 1]
    raise AssertionError(f"unterminated function body for: {signature!r}")


def _strip_comments(line: str) -> str:
    line = re.sub(r"/\*.*?\*/", "", line)
    return line.split("//", 1)[0]


class TestD3D11DirectDrawGuard(unittest.TestCase):
    def test_no_unguarded_direct_context_draws_in_libobs_d3d11(self) -> None:
        subsystem_text = D3D11_SUBSYSTEM.read_text(encoding="utf-8")
        device_draw_body = _extract_function_body(subsystem_text, "void device_draw(")
        device_draw_start = subsystem_text.find(device_draw_body)
        device_draw_end = device_draw_start + len(device_draw_body)

        offenders: list[str] = []
        for path in sorted(D3D11_DIR.rglob("*.hpp")):
            text = path.read_text(encoding="utf-8")
            lines = text.splitlines()
            offset = 0
            for lineno, raw_line in enumerate(lines, start=1):
                code = _strip_comments(raw_line)
                if DRAW_CALL_RE.search(code):
                    in_device_draw = (
                        path == D3D11_SUBSYSTEM
                        and device_draw_start <= offset < device_draw_end
                    )
                    window = "\n".join(lines[max(0, lineno - 4) : lineno])
                    in_flush_then_draw = "FlushThenDraw(" in window
                    if not (in_device_draw or in_flush_then_draw):
                        rel = path.relative_to(ROOT)
                        offenders.append(f"{rel}:{lineno}: {raw_line.strip()}")
                offset += len(raw_line) + 1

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
        app_init = _extract_function_body(text, "void OBSApp::AppInit()")
        obs_init = _extract_function_body(text, "bool OBSApp::OBSInit()")

        self.assertNotIn("GpuStatus::Prefetch()", app_init)
        self.assertIn("GpuStatus::Prefetch()", obs_init)


if __name__ == "__main__":
    unittest.main()
