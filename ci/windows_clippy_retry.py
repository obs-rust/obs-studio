"""Retry Windows Clippy once uncached on soldr 0.9.69 dep-info escape errors (#7589, Refs #7575)."""

from pathlib import Path
import os
import re
import subprocess
import sys


DEP_INFO_RE = re.compile(r"could not parse/generate dep info at:\s*(.+)")


def run_streaming(cmd: list[str], env: dict[str, str]) -> tuple[int, str]:
    proc = subprocess.Popen(
        cmd,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    assert proc.stdout is not None
    chunks: list[str] = []
    for line in proc.stdout:
        sys.stdout.write(line)
        sys.stdout.flush()
        chunks.append(line)
    return proc.wait(), "".join(chunks)


def is_soldr_windows_dep_info_error(output: str) -> bool:
    return bool(DEP_INFO_RE.search(output)) and "unknown escape character" in output


def remove_corrupted_dep_files(output: str) -> None:
    for match in DEP_INFO_RE.finditer(output):
        raw_path = match.group(1).strip()
        if not raw_path:
            continue
        dep_path = Path(raw_path)
        try:
            if dep_path.is_file():
                dep_path.unlink()
        except OSError:
            pass


def main(argv: list[str]) -> int:
    if "--" in argv:
        cmd = argv[argv.index("--") + 1 :]
    else:
        cmd = argv[1:]
    if not cmd:
        sys.stderr.write("usage: windows_clippy_retry.py -- <command...>\n")
        return 2

    rc, output = run_streaming(cmd, dict(os.environ))
    if rc == 0 or not is_soldr_windows_dep_info_error(output):
        return rc

    sys.stderr.write(
        "::warning::soldr 0.9.69 Windows dep-info escape failure (#7575/#7589); "
        "removing corrupted .d file(s) and retrying clippy once with ZCCACHE_DISABLE=1\n"
    )
    sys.stderr.flush()
    remove_corrupted_dep_files(output)

    retry_env = dict(os.environ)
    retry_env["ZCCACHE_DISABLE"] = "1"
    retry_rc, _ = run_streaming(cmd, retry_env)
    return retry_rc


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
