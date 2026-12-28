#!/usr/bin/env -S uv run --no-project --script
# /// script
# requires-python = ">=3.11"
# dependencies = ["swig==4.1.0", "cmake==4.1.3", "ninja==1.13.0"]
# ///
"""The macOS analysis lane is one Python call per step (#3040, GEN-005).

`.github/workflows/analyze-project.yaml`'s macOS job carried three multi-line
zsh `run:` steps -- *Set Up Environment*, *Build OBS Studio* and *Compile
Analytics Data* -- so the workflow produced a GEN-005 approved exception for
each, and the disabled PVS-Studio Windows job carried a fourth (a
`defaults.run.shell: pwsh` that no step used, since every step is `uses:`).
Each step is now a single call:

    uv run --no-project --script ci/analyze_project.py setup
    uv run --no-project --script ci/analyze_project.py build
    uv run --no-project --script ci/analyze_project.py merge-sarif

`setup` provisions the Darwin toolchain closure with `soldr toolchain darwin
--json` (clang, the 26.5 SDK, the CMake toolchain file); no Homebrew, no Xcode,
no Mac (#7125). `build` configures the `macos-cross-ci` preset (Debug, arm64,
`CMAKE_EXPORT_COMPILE_COMMANDS=ON`) on Linux, builds only the generated sources
(Qt moc/uic/rcc, Corrosion headers, configured headers), then runs
`clang --analyze --analyzer-output sarif -o analytics/<n>.sarif` for every C,
C++, Objective-C and Objective-C++ entry of `compile_commands.json`, in
parallel, with the explicit `CHECKERS` list. Static analysis executes no target
code, and no signing secret is involved.

`merge-sarif` flattens `analytics/StaticAnalyzer/obs-studio/**/*.plist` to
`analytics/<name>.sarif` and merges them into `analytics/merged.sarif`: the
first document's `$schema`/`version`, the first `tool.driver` without its
`rules`, the concatenated de-duplicated `rules` and `artifacts`, every
`results` entry, and every `region.endLine`/`endColumn` in a result dropped
where it is `0` (LLVM writes zero-sized regions in code flows and in a result's
own `locations`, and the codeql uploader rejects them, #7493). On reports whose
only zero regions are in code flows this is the previous `jq -s` program, kept
equivalent by `ci/test_analyze_project.py`.
"""

from __future__ import annotations

import argparse
import json
import os
import shlex
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any, Callable

ROOT = Path(__file__).resolve().parents[1]
ANALYTICS = ROOT / 'analytics'
BUILD_DIR = ROOT / 'build_macos'
COMPILE_COMMANDS = BUILD_DIR / 'compile_commands.json'
ARCH = 'arm64'
TRIPLE = 'aarch64-apple-darwin'
SDK_VERSION = '26.5'
MERGED = 'merged.sarif'

Runner = Callable[[list[str], Path | None], int]
LoggedRunner = Callable[[list[str], Path | None, Path], int]

BUILD_LOG = 'analyze-build.log'

# The analyzer's checkers, explicit because upstream clang's default set differs
# from Xcode's: these are Xcode's "Analyze" defaults for the project
# (cmake/macos/xcode.cmake sets only warning flags; the analyzer set is Xcode's own).
CHECKERS: tuple[str, ...] = (
    'core', 'deadcode', 'cplusplus', 'nullability', 'apiModeling', 'unix',
    'security.FloatLoopCounter',
    'security.insecureAPI.UncheckedReturn', 'security.insecureAPI.bcmp', 'security.insecureAPI.bcopy',
    'security.insecureAPI.bzero', 'security.insecureAPI.getpw', 'security.insecureAPI.gets',
    'security.insecureAPI.mkstemp', 'security.insecureAPI.mktemp', 'security.insecureAPI.rand',
    'security.insecureAPI.strcpy', 'security.insecureAPI.vfork',
    'osx.API', 'osx.SecKeychainAPI', 'osx.NumberObjectConversion',
    'osx.cocoa.AtSync', 'osx.cocoa.AutoreleaseWrite', 'osx.cocoa.ClassRelease',
    'osx.cocoa.Dealloc', 'osx.cocoa.IncompatibleMethodTypes', 'osx.cocoa.Loops',
    'osx.cocoa.MissingSuperCall', 'osx.cocoa.NSAutoreleasePool', 'osx.cocoa.NSError',
    'osx.cocoa.NilArg', 'osx.cocoa.NonNilReturnValue', 'osx.cocoa.ObjCGenerics',
    'osx.cocoa.RetainCount', 'osx.cocoa.SelfInit',
    'osx.cocoa.SuperDealloc', 'osx.cocoa.UnusedIvars', 'osx.cocoa.VariadicMethodTypes',
    'osx.coreFoundation.CFError', 'osx.coreFoundation.CFNumber', 'osx.coreFoundation.CFRetainRelease',
    'osx.coreFoundation.containers.OutOfBounds', 'osx.coreFoundation.containers.PointerSizedValues',
)
SOURCE_SUFFIXES = {'.c': 'clang', '.m': 'clang', '.cpp': 'clangxx', '.cc': 'clangxx', '.cxx': 'clangxx', '.mm': 'clangxx'}
# Ninja targets that produce generated sources: Qt autogen (moc/uic/rcc), Corrosion/cbindgen headers, configured headers.
GENERATED_TARGET_MARKERS = (
    'cmake_object_order_depends_target_', '_autogen', 'cargo-build_', 'cargo-prebuild_', 'cbindgen', 'generate',
)
# Compile-command options that belong to producing an object, not to analyzing.
DROPPED_WITH_VALUE = {'-o', '-MF', '-MT', '-MQ'}
DROPPED_FLAGS = {'-c', '-MD', '-MMD', '-MP', '-Winvalid-pch'}
# CMake's own precompiled-header compiles (`cmake_pch.h.c`, `cmake_pch_arm64.hxx.cxx`, ...): not sources (#7415).
PCH_SOURCE_PREFIX = 'cmake_pch'

# Lines of the log's end that a failure without error lines prints.
TAIL_LINES = 40


def run_command(argv: list[str], cwd: Path | None = None) -> int:
    """Run a command, echoing it the way `setopt XTRACE` did for RUNNER_DEBUG."""

    print('+ ' + ' '.join(argv), flush=True)
    return subprocess.run(argv, cwd=cwd, check=False).returncode


def run_command_logged(argv: list[str], cwd: Path | None, log: Path) -> int:
    """Run a command with its stdout and stderr in `log`, not in the job log."""

    print('+ ' + ' '.join(argv) + f' > {log} 2>&1', flush=True)
    log.parent.mkdir(parents=True, exist_ok=True)
    with log.open('wb') as handle:
        return subprocess.run(argv, cwd=cwd, stdout=handle, stderr=subprocess.STDOUT, check=False).returncode


def is_warning(line: str) -> bool:
    """A warning as xcbeautify's github-actions renderer or raw xcodebuild prints it."""

    return line.startswith(('::warning', '##[warning]')) or ': warning: ' in line


def is_error(line: str) -> bool:
    return line.startswith(('::error', '##[error]')) or ': error: ' in line or ': fatal error: ' in line


def summarize_build_log(log: Path, status: int) -> None:
    """Print the build's result without the analyzer's findings.

    The findings (every warning line) stay in the log file and reach code
    scanning through the SARIF upload. The job log gets the exit status, the
    warning count and the error lines; a failure without error lines also gets
    the log's last lines, warnings left out."""

    lines = log.read_text(encoding='utf-8', errors='replace').splitlines() if log.is_file() else []
    warnings = sum(1 for line in lines if is_warning(line))
    errors = [line for line in lines if is_error(line)]
    print(
        f'analyze build: exit status {status}, {warnings} warning line(s) (the findings are in the SARIF upload), '
        f'{len(errors)} error line(s); full output in {log}',
        flush=True,
    )
    for line in errors:
        print(line, flush=True)
    if status != 0 and not errors:
        tail = [line for line in lines if not is_warning(line)][-TAIL_LINES:]
        print(f'::group::Last {len(tail)} line(s) of the build log, warnings left out', flush=True)
        for line in tail:
            print(line, flush=True)
        print('::endgroup::', flush=True)


def toolchain_argv() -> list[str]:
    return ['soldr', 'toolchain', 'darwin', '--target', TRIPLE, '--sdk-version', SDK_VERSION, '--json']


def load_toolchain() -> dict[str, Any]:
    result = subprocess.run(toolchain_argv(), stdout=subprocess.PIPE, text=True, check=True)
    return json.loads(result.stdout)


def list_ninja_targets() -> list[str]:
    result = subprocess.run(
        ['ninja', '-C', str(BUILD_DIR), '-t', 'targets', 'all'], stdout=subprocess.PIPE, text=True, check=True
    )
    return [line.split(':', 1)[0] for line in result.stdout.splitlines() if ':' in line]


def generated_targets(targets: list[str]) -> list[str]:
    """The top-level Ninja targets that only produce generated sources."""

    markers = GENERATED_TARGET_MARKERS
    return sorted({t for t in targets if '/' not in t and not t.endswith(('.o', '.a')) and any(m in t for m in markers)})


def setup(run: Runner = run_command, environ: dict[str, str] | None = None, output: Path | None = None) -> int:
    """Provision the Darwin toolchain closure (clang, SDK, CMake toolchain file)."""

    print('::group::Provision the Darwin toolchain', flush=True)
    status = run(toolchain_argv(), None)
    print('::endgroup::', flush=True)
    return status


def configure_argv(toolchain: dict[str, Any]) -> list[str]:
    import macos_app_build

    args = macos_app_build.parse(['--arch', ARCH, '--config', 'Debug'])
    tools = macos_app_build.prepare_tools(ARCH, toolchain)
    # Only generated sources are built here, so the compile database cannot depend on compiled PCH files.
    configure = macos_app_build.configure_argv(ARCH, toolchain, args, None, tools)
    return [*configure, '-DCMAKE_EXPORT_COMPILE_COMMANDS=ON', '-DENABLE_PCH=OFF']


def analyzable(entry: dict[str, Any]) -> bool:
    path = Path(entry['file'])
    return path.suffix in SOURCE_SUFFIXES and not path.name.startswith(PCH_SOURCE_PREFIX)


def without_pch_use(tokens: list[str]) -> list[str]:
    """Drop `-Xclang -include-pch -Xclang <x>.pch` (#7415).

    Only generated targets are built, so the `.pch` never exists. CMake follows it
    with `-Xclang -include -Xclang <x>`, the header the PCH was made from, which
    stays and gives the analyzer the same declarations.
    """

    kept: list[str] = []
    index = 0
    while index < len(tokens):
        if tokens[index : index + 2] == ['-Xclang', '-include-pch'] and index + 3 < len(tokens):
            index += 4
            continue
        kept.append(tokens[index])
        index += 1
    return kept


def one_arch_only(tokens: list[str]) -> list[str]:
    """Analyze a universal target for one architecture (#7415).

    `--analyzer-output sarif` refuses several `-arch` values. Keep `ARCH` when the
    entry names it, else its first `-arch`; a `-Xarch_<arch> <flag>` for the kept
    architecture becomes a plain `<flag>` (CMake includes each architecture's PCH
    header that way), and one for any other architecture is dropped.
    """

    archs = [tokens[i + 1] for i, token in enumerate(tokens[:-1]) if token == '-arch']
    if len(archs) < 2:
        return tokens
    keep = ARCH if ARCH in archs else archs[0]
    kept: list[str] = []
    index = 0
    while index < len(tokens):
        token = tokens[index]
        if token == '-arch' and index + 1 < len(tokens):
            if tokens[index + 1] == keep and '-arch' not in kept:
                kept += ['-arch', keep]
            index += 2
        elif token.startswith('-Xarch_') and index + 1 < len(tokens):
            if token == f'-Xarch_{keep}':
                kept.append(tokens[index + 1])
            index += 2
        else:
            kept.append(token)
            index += 1
    return kept


def analyze_argv(entry: dict[str, Any], toolchain: dict[str, Any], output: Path) -> list[str]:
    """The `clang --analyze` invocation for one compile-commands entry."""

    tokens = list(entry['arguments']) if 'arguments' in entry else shlex.split(entry['command'])
    # Drop a compiler launcher in front of the compiler.
    index = next((i for i, token in enumerate(tokens) if Path(token).name.startswith(('clang', 'cc', 'c++'))), 0)
    tokens = one_arch_only(without_pch_use(tokens[index + 1 :]))
    kept: list[str] = []
    skip = False
    for token in tokens:
        if skip:
            skip = False
        elif token in DROPPED_WITH_VALUE:
            skip = True
        elif token not in DROPPED_FLAGS and token != entry['file']:
            kept.append(token)
    argv = [toolchain[SOURCE_SUFFIXES[Path(entry['file']).suffix]], *kept]
    if not any(token.startswith('--target') or token == '-target' for token in argv):
        argv.append(f'--target={TRIPLE}')
    if '-isysroot' not in argv:
        argv += ['-isysroot', toolchain['sdk']]
    argv += ['--analyze', '--analyzer-output', 'sarif']
    for checker in CHECKERS:
        argv += ['-Xclang', f'-analyzer-checker={checker}']
    return [*argv, '-o', str(output), entry['file']]


def analyze_entries(
    entries: list[dict[str, Any]],
    toolchain: dict[str, Any],
    analytics: Path,
    jobs: int,
    run_one: Callable[[list[str], Path | None], tuple[int, str]],
) -> list[str]:
    """Analyze every entry in parallel; return the files whose analyzer run failed."""

    analytics.mkdir(parents=True, exist_ok=True)
    selected = [entry for entry in entries if analyzable(entry)]

    def one(item: tuple[int, dict[str, Any]]) -> tuple[str, int, str]:
        number, entry = item
        status, text = run_one(analyze_argv(entry, toolchain, analytics / f'{number}.sarif'), Path(entry['directory']))
        return entry['file'], status, text

    with ThreadPoolExecutor(max_workers=jobs) as pool:
        results = list(pool.map(one, enumerate(selected)))
    failed = []
    for file, status, text in results:
        if status != 0:
            failed.append(file)
            print(f'::error::analyzer failed on {file} (exit status {status})\n{text}', flush=True)
    print(f'analyzed {len(selected)} translation unit(s), {len(failed)} failure(s)', flush=True)
    return failed


def run_captured(argv: list[str], cwd: Path | None) -> tuple[int, str]:
    result = subprocess.run(argv, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, check=False)
    return result.returncode, result.stdout


def build(
    run: Runner = run_command,
    environ: dict[str, str] | None = None,
    run_logged: LoggedRunner = run_command_logged,
    load: Callable[[], dict[str, Any]] = load_toolchain,
    list_targets: Callable[[], list[str]] = list_ninja_targets,
    run_one: Callable[[list[str], Path | None], tuple[int, str]] = run_captured,
    compile_commands: Path = COMPILE_COMMANDS,
    analytics: Path = ANALYTICS,
) -> int:
    """Configure, build the generated sources, then analyze every translation unit.

    The configure and generated-source output goes to a log file, not the job
    log: see summarize_build_log()."""

    environment = dict(os.environ if environ is None else environ)
    status = run(['git', 'fetch', 'origin', '--no-tags', '--no-recurse-submodules', '-q'], ROOT)
    if status != 0:
        return status
    log_dir = Path(environment['RUNNER_TEMP']) if environment.get('RUNNER_TEMP') else BUILD_DIR
    toolchain = load()

    log = log_dir / BUILD_LOG
    status = run_logged(configure_argv(toolchain), ROOT, log)
    summarize_build_log(log, status)
    if status != 0:
        return status

    targets = generated_targets(list_targets())
    if targets:
        status = run_logged(['cmake', '--build', str(BUILD_DIR), '--target', *targets], ROOT, log)
        summarize_build_log(log, status)
        if status != 0:
            return status

    entries = json.loads(compile_commands.read_text(encoding='utf-8'))
    failed = analyze_entries(entries, toolchain, analytics, os.cpu_count() or 4, run_one)
    return 1 if failed else 0


def flatten_plists(analytics: Path) -> list[Path]:
    """Move every analyzer `*.plist` beside `merged.sarif` as `*.sarif`."""

    source_root = analytics / 'StaticAnalyzer' / 'obs-studio'
    flattened: list[Path] = []
    for plist in sorted(source_root.glob('**/*.plist')):
        target = analytics / plist.name.replace('plist', 'sarif')
        print(f'{plist} -> {target}', flush=True)
        plist.replace(target)
        flattened.append(target)
    return flattened


def load_documents(analytics: Path) -> list[dict[str, Any]]:
    documents: list[dict[str, Any]] = []
    for path in sorted(analytics.glob('*.sarif')):
        if path.name == MERGED:
            continue
        documents.append(json.loads(path.read_text(encoding='utf-8')))
    return documents


def unique(values: list[Any]) -> list[Any]:
    """`jq unique`: sort by value, then drop the duplicates."""

    def canonical(value: Any) -> str:
        return json.dumps(value, sort_keys=True, ensure_ascii=False)

    ordered = sorted(values, key=canonical)
    result: list[Any] = []
    previous: str | None = None
    for value in ordered:
        key = canonical(value)
        if key != previous:
            result.append(value)
            previous = key
    return result


def runs(document: dict[str, Any]) -> list[dict[str, Any]]:
    value = document.get('runs')
    return value if isinstance(value, list) else []


def driver_of(document: dict[str, Any]) -> dict[str, Any] | None:
    for run in runs(document):
        driver = (run.get('tool') or {}).get('driver')
        if driver is not None:
            return driver
    return None


def first_driver(documents: list[dict[str, Any]]) -> dict[str, Any]:
    for document in documents:
        driver = driver_of(document)
        if driver is not None:
            return driver
    return {}


def collect(documents: list[dict[str, Any]], path: tuple[str, ...]) -> list[Any]:
    """Concatenate a nested array across every run of every document."""

    values: list[Any] = []
    for document in documents:
        for run in runs(document):
            node: Any = run
            for step in path:
                node = node.get(step) if isinstance(node, dict) else None
            if isinstance(node, list):
                values.extend(node)
    return values


def drop_zero_ends(node: Any) -> None:
    """Delete zero `endLine`/`endColumn` from every `region` under `node`."""

    if isinstance(node, list):
        for value in node:
            drop_zero_ends(value)
        return
    if not isinstance(node, dict):
        return
    region = node.get('region')
    if isinstance(region, dict):
        for key in ('endLine', 'endColumn'):
            if region.get(key) == 0:
                del region[key]
    for value in node.values():
        drop_zero_ends(value)


def strip_zero_regions(results: list[Any]) -> list[Any]:
    """Drop zero `endLine`/`endColumn` from every region of every result.

    LLVM writes these zero-sized regions in code flows and in a result's own
    `locations` (#7493); the codeql uploader rejects any of them.
    """

    drop_zero_ends(results)
    return results


def merge(documents: list[dict[str, Any]]) -> dict[str, Any]:
    """The `jq -s` program the shell step ran, on parsed documents."""

    first = documents[0]
    driver = {key: value for key, value in first_driver(documents).items() if key != 'rules'}
    driver['rules'] = unique(collect(documents, ('tool', 'driver', 'rules')))
    merged: dict[str, Any] = {}
    if '$schema' in first:
        merged['$schema'] = first['$schema']
    merged['version'] = first.get('version')
    merged['runs'] = [
        {
            'tool': {'driver': driver},
            'artifacts': unique(collect(documents, ('artifacts',))),
            'results': strip_zero_regions(collect(documents, ('results',))),
        }
    ]
    return merged


def merge_sarif(analytics: Path = ANALYTICS) -> int:
    flatten_plists(analytics)
    documents = load_documents(analytics)
    if not documents:
        print(f'::error::no *.sarif files under {analytics}', flush=True)
        return 1
    merged = merge(documents)
    target = analytics / MERGED
    target.write_text(json.dumps(merged, indent=2, ensure_ascii=False) + '\n', encoding='utf-8')
    print(f'wrote {target} ({len(merged["runs"][0]["results"])} result(s))', flush=True)
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('command', choices=('setup', 'build', 'merge-sarif'))
    arguments = parser.parse_args(argv)
    if arguments.command == 'setup':
        return setup()
    if arguments.command == 'build':
        return build()
    return merge_sarif()


if __name__ == '__main__':
    sys.exit(main())
