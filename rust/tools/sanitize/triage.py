#!/usr/bin/env -S uv run --script
"""Summarize one sanitize.py result directory as Markdown.

    triage.py <out>/<tool> [--tool=asan|tsan|valgrind|tsan-rust] [--fail-on-findings]

The tool defaults to the directory name (sanitize.py writes to <out>/<tool>).

A report counts as an OBS finding when OBS's own sources (libobs/, frontend/,
plugins/, shared/, deps/, test/) are where it happens, not merely somewhere up
the stack:

- ASan/UBSan: every report with an OBS frame (these sanitizers have no false
  positives from uninstrumented code that matter here).
- TSan: both racing accesses have an OBS frame in their top two frames. Races
  inside uninstrumented Qt, GLib, D-Bus, Mesa or PulseAudio are listed
  separately as external; TSan cannot see those libraries' locking.
- valgrind: memory errors with an OBS frame in the top four frames; definite
  leaks through OBS code only when the process exited without crashing (after a
  crash, live allocations show up as "definitely lost").

A sanitizer that fails one of its own checks ends the process; under TSan the
exit code is then 0 (exitcode=0, #3701). That is a finding whatever its frames
are, and so is a cmocka test that exits 0 before cmocka is done (#7904). KNOWN
hides neither.

An app launch that exits non-zero is a finding too, unless the exit code only
repeats a sanitizer report (#7910).

Unit tests that exit 77 (ctest's skip code) are skipped, not failed. A test in
KNOWN, a limitation of the tool or a failure an open issue tracks, is listed
but not counted: its exit and its sanitizer reports. A KNOWN test that ran
clean is listed too, so its entry can go.

Exit status is 0, or 1 with --fail-on-findings when there is a finding. A
failing run also prints one titled `::error` line to stderr naming the first
findings, so the job's check-run says what went red (#6128); stderr rather than
stdout, because `sanitizers_step.py` copies stdout into the step summary.
"""

import re
import signal
import sys
from pathlib import Path

OBS_FRAME = re.compile(r"(?<![\w/])/?(?:\.\./)*(?:[\w.-]+/)*?((?:libobs|frontend|plugins|shared|deps|test|rust)/[\w./+-]+:\d+)")
# (tool, test) -> (kind, why its failure under that tool is not counted).
# asan fails the job on anything else (#3238), so the list keeps itself honest:
# - "bug": the test is right and OBS (or its build) is wrong; it names its
#   issue. A bug entry that ran clean is a finding: the fix drops its entry.
# - "tool": a limitation of the tool itself, no OBS issue.
# - "third-party": the failure is inside a library OBS uses and no narrow
#   suppression can match it; it names the issue that tracks the upstream
#   fix. Like a bug entry, one that ran clean is a finding.
# A leak whose whole stack is in a library goes in lsan.supp instead, so the
# test's other reports still count (#3365).
KNOWN = {
    ("valgrind", "test_pipe"): ("tool", "valgrind runs posix_spawn as a plain fork, so a missing binary's exec "
                                "failure is never reported and test_pipe_create2_missing_binary gets a pipe back"),
    ("valgrind", "test_svt_av1"): ("tool", "SVT-AV1's encoder functions exhaust valgrind's VEX translation storage "
                                   '("VEX temporary storage exhausted")'),
    ("asan", "test_set_cmdline_args"): ("bug", "obs_set_cmdline_args leaks the empty table of a zero-count call "
                                        "when a later call copies; the C characterization pins it (#5550)"),
}
# Kinds that track an issue: a clean run means it is fixed, so the entry goes.
TRACKED_KINDS = ("bug", "third-party")
# Data races that an open issue tracks: (issue, what races, the functions of
# one side, those of the other). The triage puts their reports under the issue,
# because one race has many pairs of lines. They still count. The fix of an
# issue drops its entry.
TRACKED_RACES = [
    ("#7746", "a source's filter list and filter_target",
     re.compile(r"\bobs_source_filter_(?:add|remove|set_order|set_index)_(?:insert_front|erase|target)\b"),
     re.compile(r"\b(?:obs_source_video_render_has_filters|obs_source_filter_count|obs_filter_get_target"
                r"|obs_source_get_color_space_node|obs_source_base_(?:width|height))\b")),
    ("#7765", "a scene's id_counter",
     re.compile(r"\bobs_scene_add_internal_next_id\b"), re.compile(r"\bobs_scene_add_internal_next_id\b")),
    ("#7945", "the hotkey registry in the name setters",
     re.compile(r"\bobs_hotkey_(?:unregister_remove|context_release_(?:remove|free)_pair)\b"),
     re.compile(r"\bobs_hotkey_(?:identity_slot|seam_find_pair)\b")),
    ("#7955", "an output's total_frames",
     re.compile(r"\binc_total_frames\b"),
     re.compile(r"\bobs_output_(?:get_total_frames|log_frame_info_total_frames)\b")),
    ("#7955", "an output's reconnecting flag",
     re.compile(r"\breconnecting rust/obs-output/src/ffi/output_delay\.rs"),
     re.compile(r"\bobs_output_(?:reconnect_attempt|signal_stop_entry)_set_reconnecting\b")),
    ("#7956", "a display's enabled flag",
     re.compile(r"\bobs_display_set_enabled\b"), re.compile(r"\bobs_display_(?:seam_get_)?enabled\b")),
    ("#7956", "a source's async_rotation",
     re.compile(r"\bobs_source_set_async_rotation\b"), re.compile(r"\bobs_source_async_render_rotation\b")),
    ("#7957", "an image source's size and color space",
     re.compile(r"\bgs_image_file_ex_(?:init|free)\b"),
     re.compile(r"\bimage_source_get(?:width|height|_color_space)\b")),
    ("#7958", "the log count of two encoder tests",
     re.compile(r"\bcapture_log \S*/test_encoder_(?:audio_getters|set_audio)\.c"),
     re.compile(r"\S*/test_encoder_(?:audio_getters|set_audio)\.c")),
]
SKIP_EXIT = "77"
# Not OBS, although a path below may name an OBS folder: valgrind reports its
# own replacements as .../memcheck/../shared/vg_replace_strmem.c (#4045).
EXTERNAL = re.compile(r"/nix/store/|/usr/(?:include|lib)/|/usr/src/valgrind|/rustlib/")
# Not OBS either: a test that interposes a libc pthread function
# (test_pthread_init_failures) puts its wrapper on the stack of every driver
# race under it, as valgrind does with its replacements (#7020).
INTERPOSER = re.compile(r"#\d+ (?:0x[0-9a-f]+ in )?pthread_\w+ \S*/test/cmocka/")

# Rust's standard library, built with TSan by the tsan-rust pass (#7940). Its
# inlined functions are on top of the OBS code that made the access.
RUST_STD = re.compile(r" (?:/\S*/)?library/(?:alloc|core|std)/src/")


def obs_frame(line):
    """The OBS source location in one stack-frame line, or None."""
    if EXTERNAL.search(line):
        return None
    m = OBS_FRAME.search(line)
    return m.group(1) if m else None


# A frame in a library built from this tree, printed by module only: ASan gives
# a ported Rust function in libobs.so no source line (#6025). The app launch
# loads it from rundir/<build type>/lib (#7911).
OBS_MODULE = re.compile(
    r"\((?!/usr/|/nix/store/)[^()\s]*/(?:libobs|frontend|plugins|shared|deps|test|rundir/[^/()\s]+/(?:bin|lib))/[^()\s]*\+0x[0-9a-f]+\)"
)


def frames(lines):
    return [line for line in lines if re.match(r"\s+(#\d+ |at 0x|by 0x)", line)]


def top_frames(lines, depth):
    # An interposer or a standard library frame is skipped, not counted in the
    # depth: the frame under it is the caller the depth is meant to reach.
    return [f for f in frames(lines) if not INTERPOSER.search(f) and not RUST_STD.search(f)][:depth]


def first_obs(lines, depth):
    for line in top_frames(lines, depth):
        loc = obs_frame(line)
        if loc:
            return loc
    return None


def function_at(lines, loc):
    """The function name on the frame line that contains loc."""
    for line in frames(lines):
        if loc in line:
            m = re.search(r"(?:in |0x[0-9A-Fa-f]+: |#\d+ )([^(\s][^(]*?)\s*(?:\(|/|\.\./|$)", line)
            return m.group(1).strip() if m else ""
    return ""


def sanitizer_reports(path):
    """ASan/UBSan/TSan reports in one log file, as lists of lines."""
    text = path.read_text(errors="replace")
    if "ThreadSanitizer" in text:
        parts = re.split(r"^={18}\n|^(?===\d+==ERROR: ThreadSanitizer)", text, flags=re.M)
        return [p.splitlines() for p in parts if "WARNING: ThreadSanitizer" in p or "ERROR: ThreadSanitizer" in p]
    reports = []
    for chunk in re.split(r"^(?==+\d+==ERROR|.*runtime error:)", text, flags=re.M):
        if "ERROR: AddressSanitizer" in chunk or "ERROR: LeakSanitizer" in chunk or "runtime error:" in chunk:
            reports += leaks(chunk.splitlines())
    return reports


# `==1==AddressSanitizer: CHECK failed: ...` for ASan, no pid for TSan.
TOOL_CRASH = re.compile(r"(\w+Sanitizer): (CHECK failed: [^\s:]+:\d+)")
CMOCKA_START = re.compile(r"\[=+\] .*Running \d+ test\(s\)")
CMOCKA_END = re.compile(r"\[=+\] .*\d+ test\(s\) run")
CMOCKA_TEST = re.compile(r"\[ RUN +\] (\S+)")


def tool_crashes(path):
    """[(label, OBS location)] for each failed check of the sanitizer itself."""
    lines = path.read_text(errors="replace").splitlines()
    out = []
    for i, line in enumerate(lines):
        m = TOOL_CRASH.search(line)
        if m:
            stack = []
            for frame in lines[i + 1:]:
                if not frames([frame]):
                    break
                stack.append(frame)
            out.append((f"killed by {m.group(1)} ({m.group(2)})", first_obs(stack, len(stack)) or ""))
    return out


def cut_off(path):
    """Where a cmocka log stops short of cmocka's last line, or None. A test
    that does not use cmocka has no first line either: nothing to tell."""
    text = path.read_text(errors="replace") if path.exists() else ""
    if len(CMOCKA_START.findall(text)) <= len(CMOCKA_END.findall(text)):
        return None
    ran = CMOCKA_TEST.findall(text)
    return ran[-1] if ran else "its setup"


def exit_text(code):
    """`killed by SIGSEGV (exit 139)`, or `exited 1`. subprocess gives -N for
    signal N, a wrapper such as xvfb-run gives 128 + N."""
    number = -int(code) if int(code) < 0 else int(code) - 128
    if number in {s.value for s in signal.Signals}:
        return f"killed by {signal.Signals(number).name} (exit {code})"
    return f"exited {code}"


def launch_failed(tool, launch, crashed, reported):
    """The exit code of an app launch that failed, or None (#7910). A hang has
    its own finding, and an exit code that a sanitizer sets for its reports
    says nothing new: valgrind's 99 (sanitize.py), and ASan's 1 after a memory
    error. A leak leaves the code at 0 (halt_on_error=0), and so does TSan
    (exitcode=0, #3701). A death by signal is explained only by a crash that
    the sanitizer reported."""
    m = re.search(r"exit=(-?\d+) \((\w+)\)", launch)
    if not m or m.group(1) == "0" or m.group(2) == "killed" or crashed:
        return None
    code = m.group(1)
    if not exit_text(code).startswith("killed"):
        if (tool == "valgrind" and code == "99") or (tool == "asan" and code == "1" and reported):
            return None
    return code


def leaks(lines):
    """A LeakSanitizer report split into one report per leak (header kept)."""
    if not any("ERROR: LeakSanitizer" in line for line in lines):
        return [lines]
    starts = [i for i, line in enumerate(lines) if re.match(r"(Direct|Indirect) leak of", line)]
    if not starts:
        return [lines]
    head = lines[:starts[0]]
    return [head + lines[a:b] for a, b in zip(starts, starts[1:] + [len(lines)])]


def unloaded_init_leak(lines):
    """A leak allocated in a library's one-time init that was unloaded before
    LeakSanitizer ran (the OpenGL driver under gs_create): every frame between
    the allocator and OBS's first is `<unknown module>` or pthread_once. OBS's
    first frame may be a Rust function in libobs.so, printed by module only."""
    if not any("ERROR: LeakSanitizer" in line for line in lines):
        return False
    above = []
    for line in frames(lines)[1:]:
        if obs_frame(line) or OBS_MODULE.search(line):
            break
        above.append(line)
    else:
        return False
    return any("<unknown module>" in line for line in above) and all(
        "<unknown module>" in line or "pthread_once" in line for line in above
    )


def asan_finding(lines):
    head = next((line for line in lines if "ERROR:" in line or "runtime error:" in line), lines[0])
    if "runtime error:" in head:
        m = re.search(r"((?:libobs|frontend|plugins|shared|deps|test)/[\w./+-]+:\d+):\d+: runtime error: (.*)", head)
        if m:
            return f"UBSan: {m.group(2)}", m.group(1)
    kind = re.sub(r"^.*ERROR: (\w+Sanitizer): ", r"\1: ", head).split(" on ")[0].split(" (pc")[0].strip()
    loc = first_obs(lines, 40)
    return kind, loc


def tsan_blocks(lines):
    """A TSan report's parts: a heading and its stack."""
    blocks, cur = [], []
    for line in lines:
        if re.match(r"\s{2}\S", line) and not re.match(r"\s+#\d", line):
            if cur:
                blocks.append(cur)
            cur = [line]
        elif cur:
            cur.append(line)
    if cur:
        blocks.append(cur)
    return blocks, [b for b in blocks if re.match(r"\s+(Write|Read|Previous|Atomic)", b[0])]


def tracked_race(lines):
    """The TRACKED_RACES entry of a TSan report, or None."""
    _, access = tsan_blocks(lines)
    if len(access) < 2 or not any("ThreadSanitizer: data race" in line for line in lines):
        return None
    one, other = ("\n".join(top_frames(b[1:], 4)) for b in access[:2])
    for entry in TRACKED_RACES:
        _, _, left, right = entry
        if (left.search(one) and right.search(other)) or (left.search(other) and right.search(one)):
            return entry
    return None


def tsan_finding(lines):
    """(kind, signature, is_obs) for one TSan report."""
    if any("ERROR: ThreadSanitizer" in line for line in lines):
        kind, loc = asan_finding(lines)
        return kind, (loc,), loc is not None
    kind = re.search(r"WARNING: ThreadSanitizer: ([^(\n]+)", "\n".join(lines)).group(1).strip()
    blocks, access = tsan_blocks(lines)
    if kind.startswith("data race") and len(access) >= 2:
        locs = [first_obs(b[1:], 2) for b in access[:2]]
        return kind, tuple(locs), all(locs)
    first = blocks[0][1:] if blocks else lines
    loc = first_obs(first, 2)
    return kind, (loc,), loc is not None


def valgrind_findings(path):  # noqa: C901
    text = path.read_text(errors="replace")
    pids = re.findall(r"^==(\d+)==", text, flags=re.M)
    if not pids:
        return [], None
    pid = max(set(pids), key=pids.count)
    lines = [line.split("== ", 1)[1] if "== " in line else "" for line in text.splitlines() if line.startswith(f"=={pid}==")]
    records, cur = [], []
    for line in lines + [""]:
        if line.strip():
            cur.append(line)
        elif cur:
            records.append(cur)
            cur = []
    crash = None
    out = []
    for rec in records:
        head = rec[0]
        if head.startswith("Process terminating"):
            crash = (head, first_obs(rec, 6) or (frames(rec)[0].strip() if frames(rec) else ""))
            continue
        if re.match(r"(Invalid|Conditional jump|Use of uninitialised|Syscall param|Mismatched|Source and destination|Argument)", head):
            loc = first_obs(rec, 4)
            if loc:
                out.append((head.split(" at 0x")[0], loc, rec))
    if crash is None:
        for rec in records:
            if "definitely lost in loss record" in rec[0]:
                loc = first_obs(rec, 12)
                if loc:
                    out.append(("definite leak", loc, rec))
    return out, crash


def section(title, items, limit=12):
    md = [f"#### {title}", ""]
    if not items:
        return md + ["None.", ""]
    for i, (n, label, detail) in enumerate(items):
        if i == limit:
            md.append(f"- ...and {len(items) - limit} more (see the uploaded logs)")
            break
        md.append(f"- {n}× **{label}**" + (f" at `{detail}`" if detail else ""))
    return md + [""]


def group(entries):
    """[(label, detail)] -> [(count, label, detail)] in first-seen order."""
    counts = {}
    for key in entries:
        counts[key] = counts.get(key, 0) + 1
    return [(n, label, detail) for (label, detail), n in counts.items()]


def _annotation_escape(text: str) -> str:
    """Escape a value for a GitHub Actions ``::error`` command."""
    return text.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")


def error_annotation(tool: str, subjects: list[str], count: int) -> str:
    """The ``::error`` line a failing triage emits, naming what it found.

    The check-run is the only thing most people see; a red ``asan 🧪`` without
    this line says nothing (#6128). ``subjects`` is one line per counted
    finding, in the order the report lists them; ``count`` is the finding count
    even if a future finding adds no subject line.
    """
    noun = "finding" if count == 1 else "findings"
    title = f"{tool}: {count} {noun}"
    shown = subjects[:3]
    message = "; ".join(shown) if shown else f"{count} counted finding(s)"
    if count > len(shown):
        message += f"; +{count - len(shown)} more"
    message += ". See the step summary and uploaded logs."
    return f"::error title={_annotation_escape(title)}::{_annotation_escape(message)}"


def main():  # noqa: C901
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if len(args) != 1:
        sys.exit(__doc__)
    out = Path(args[0])
    tool = next((a.split("=", 1)[1] for a in sys.argv[1:] if a.startswith("--tool=")), out.name)
    md = [f"### {tool}", ""]
    findings = 0
    subjects = []

    summary = out / "tests" / "summary.txt"
    if summary.exists():
        rows = summary.read_text().split("\n")
        exits = {r.split()[0]: r.split("=")[-1] for r in rows if " exit=" in r}
        skipped = [r.split()[0] for r in rows if "skipped" in r]
        skipped += [n for n, code in exits.items() if code == SKIP_EXIT]
        ran = {n: code for n, code in exits.items() if code != SKIP_EXIT and (tool, n) not in KNOWN}
        known = {n: code for n, code in exits.items() if code != SKIP_EXIT and (tool, n) in KNOWN}
        failed = [(n, code) for n, code in ran.items() if code != "0"]
        test_reports, test_ext, tracked, reported = [], [], [], set()
        died = []
        test_logs = sorted((out / "tests").glob("*.*san.*"))
        test_logs += [f for f in sorted((out / "tests").glob("*.log")) if not f.name.endswith(".vg.log")]
        for f in test_logs:
            died += [(f"{f.name.split('.')[0]}: {label}", loc) for label, loc in tool_crashes(f)]
            for rep in sanitizer_reports(f):
                if tool == "asan":
                    kind, loc = asan_finding(rep)
                    external = unloaded_init_leak(rep)
                else:
                    # No OBS frame on any side: uninstrumented glib, Mesa.
                    kind, loc, _ = tsan_finding(rep)
                    external = not any(loc)
                name = f.name.split(".")[0]
                if (tool, name) in KNOWN:
                    reported.add(name)
                    continue
                race = tracked_race(rep)
                if race:
                    tracked.append((f"{race[0]}: {race[1]}", name))
                    continue
                (test_ext if external else test_reports).append((f"{name}: {kind}", str(loc)))
        for f in sorted((out / "tests").glob("*.vg.log")):
            name = f.name.split(".")[0]
            errs, crash = valgrind_findings(f)
            if (tool, name) in KNOWN:
                reported.update([name] if errs else [])
                continue
            test_reports += [(f"{name}: {k}", loc) for k, loc, _ in errs]
        crashed = {label.split(":", 1)[0] for label, _ in died}
        for name in (n for n, code in exits.items() if code == "0" and n not in crashed):
            last = cut_off(out / "tests" / f"{name}.log")
            if last:
                died.append((f"{name} ended with exit code 0 before cmocka was done, in {last}", ""))
                crashed.add(name)
        reported.update(crashed & set(known))
        hit = sorted(n for n in known if known[n] != "0" or n in reported)
        clean = sorted(n for n in known if n not in hit)
        fixed = [n for n in clean if KNOWN[(tool, n)][0] in TRACKED_KINDS]
        # TSan runs with exitcode=0 (#3701): clean is exit 0 and no counted report.
        reported_tests = {label.split(":", 1)[0] for label, _ in test_reports}.union(name for _, name in tracked)
        unclean = reported_tests.union(crashed, (n for n, _ in failed)) & set(ran)
        md.append(f"**Unit tests:** {len(ran) - len(unclean)}/{len(ran)} clean"
                  + (f", {len(known)} known (not counted)" if known else "")
                  + (f", skipped: {', '.join(skipped)}" if skipped else ""))
        md.append("")
        # run_tests() writes this line first and drops it at the end (#7001).
        planned = next((r.split()[2] for r in rows if r.startswith("# incomplete: ")), None)
        if planned:
            done = sum(" exit=" in r or "skipped" in r for r in rows)
            md += [f"The run stopped early: {done} of {planned} tests have a result.", ""]
        # The known list first, so it is read, not scrolled past.
        if hit:
            md += ["#### Known (not counted)", ""] + [f"- **{n}** ({KNOWN[(tool, n)][0]}): {KNOWN[(tool, n)][1]}" for n in hit] + [""]
        if fixed:
            md += ["#### Known bugs that ran clean: drop the entry (counted)", ""] + [f"- **{n}**: {KNOWN[(tool, n)][1]}" for n in fixed] + [""]
        if [n for n in clean if n not in fixed]:
            md += ["#### Known entries that ran clean", "", ", ".join(n for n in clean if n not in fixed), ""]
        findings += len(died) + len(failed) + len(test_reports) + len(tracked) + len(fixed)
        subjects += [f"{label} at {detail}" if detail else label for label, detail in died]
        subjects += [f"{n} {exit_text(code)}" for n, code in failed]
        subjects += [f"{label} at {detail}" if detail else label for label, detail in test_reports]
        subjects += [f"{label} in {name}" for label, name in tracked]
        subjects += [f"known {n} ran clean; drop its entry" for n in fixed]
        if died:
            md += section("Unit tests that did not finish", group(died))
        md += section("Unit tests with a non-zero exit", [(1, f"{n}: {exit_text(code)}", "") for n, code in failed])
        md += section("Sanitizer reports in unit tests", group(test_reports))
        if tracked:
            md += section("Races that an issue tracks (counted)", group(tracked))
        if test_ext:
            title = "leaks in unloaded library init" if tool == "asan" else "no OBS frame in the report"
            md += section(f"External: {title} (not counted)", group(test_ext), limit=8)
    else:
        md += ["**Unit tests:** not run", ""]

    exit_file = out / "app-exit.txt"
    launch = exit_file.read_text().strip() if exit_file.exists() else "not run"
    md.append(
        f"**App launch:** `{launch}` (exited = shut down after SIGINT; "
        "killed = still running after the grace period, then SIGKILL)"
    )
    md.append("")
    launch_crashed = launch_reported = False
    hang = out / "hang-backtrace.txt"
    if "(killed)" in launch:
        # A shutdown hang is an OBS finding (#462).
        findings += 1
        subjects.append("app launch hung (killed)")
        if hang.exists():
            lines = hang.read_text(errors="replace").splitlines()
            md += ["<details><summary>Threads when it hung (gdb)</summary>", "", "```", *lines[:400], "```", "</details>", ""]
        else:
            md += ["No backtrace was captured (gdb missing or not allowed to attach).", ""]
    if tool == "valgrind":
        log = out / "app.vg.log"
        if log.exists():
            errs, crash = valgrind_findings(log)
            items = [(k, loc) for k, loc, _ in errs]
            if crash:
                md += [f"Process crashed: {crash[0]} at `{crash[1]}`. Leak results skipped (live allocations look lost after a crash).", ""]
                if OBS_FRAME.search(crash[1]):
                    launch_crashed = True
                    items.insert(0, ("crash (" + re.sub(r".*signal \d+ \((\w+)\).*", r"\1", crash[0]) + ")", crash[1]))
            findings += len(items)
            subjects += [f"{kind} at {loc}" if loc else kind for kind, loc in items]
            md += section("OBS memory errors and leaks", group(items))
    else:
        obs, ext = [], []
        # Sanitizer log files first, then the app's stderr: UBSan in particular
        # can ignore log_path and print there. A report seen in both counts once.
        logs = [f for kind in ("asan", "ubsan", "tsan") for f in sorted(out.glob(f"{kind}.*"))] + [out / "app.log"]
        seen = set()
        for f in [f for f in logs if f.exists()]:
            crashes = tool_crashes(f)
            launch_crashed = launch_crashed or bool(crashes)
            obs += [(f"app launch: {label}", loc) for label, loc in crashes]
            for rep in sanitizer_reports(f):
                launch_reported = launch_reported or any("ERROR: AddressSanitizer" in line for line in rep)
                if tool in ("tsan", "tsan-rust"):
                    kind, sig, is_obs = tsan_finding(rep)
                    detail = " ↔ ".join(s or "external" for s in sig)
                    race = tracked_race(rep)
                    if race:
                        kind, is_obs = f"{kind} ({race[0]})", True
                else:
                    kind, loc = asan_finding(rep)
                    detail, is_obs = loc or "", loc is not None and not unloaded_init_leak(rep)
                if f.name == "app.log" and (kind, detail) in seen:
                    continue
                seen.add((kind, detail))
                (obs if is_obs else ext).append((kind, detail))
        findings += len(obs)
        subjects += [f"{kind} at {detail}" if detail else kind for kind, detail in obs]
        md += section("OBS findings", group(obs))
        if ext:
            md += section("External / uninstrumented (not counted)", group(ext), limit=8)

    code = launch_failed(tool, launch, launch_crashed, launch_reported)
    if code is not None:
        findings += 1
        subjects.append(f"app launch {exit_text(code)}")
        md += section("App launch with a non-zero exit", [(1, exit_text(code), "")])

    print("\n".join(md))
    if findings and "--fail-on-findings" in sys.argv:
        # stderr, not stdout: sanitizers_step.py copies stdout into the step
        # summary, where a workflow command would be shown literally.
        print(error_annotation(tool, subjects, findings), file=sys.stderr, flush=True)
        sys.exit(1)


if __name__ == "__main__":
    main()
