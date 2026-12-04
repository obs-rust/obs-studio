"""Tier 2 Linux links run in a memory-sized Ninja pool (Fixes #6125).

Without a link pool Ninja ran nproc+2 (66 on the Dell slots) ld.lld links of
the large static Rust test binaries at once and the OOM killer ended the
build with exit 137 on three master runs.
"""
import importlib.util
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent
VALIDATE = ROOT / 'rust/tools/linux-validate/validate.sh'
HELPER = ROOT / 'rust/tools/linux-validate/link_jobs.py'


def load_helper():
    spec = importlib.util.spec_from_file_location('link_jobs', HELPER)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class LinkPoolTest(unittest.TestCase):
    def test_tier2_configure_passes_the_link_pool(self):
        text = VALIDATE.read_text()
        start = text.index('tier2_configure -S "$SRC"')
        configure = text[start:text.index('>"$build.configure.log"', start)]
        # Through tier2_configure, so the kept-tree fingerprint covers it and
        # a reused tree keeps (or re-configures to) the same pool.
        self.assertIn('"-DCMAKE_JOB_POOLS=link=$link_jobs"', configure)
        self.assertIn('-DCMAKE_JOB_POOL_LINK=link', configure)
        before = text[:start]
        self.assertRegex(before, r'link_jobs=\$\(uv run --no-project "\$SRC"/rust/tools/linux-validate/link_jobs\.py\)')

    def test_pool_size_from_memory(self):
        mod = load_helper()
        gib = 1024 * 1024 * 1024
        # Budget is half the memory left, so compiles keep the other half.
        self.assertEqual(mod.link_jobs(available=64 * gib, peak=4 * gib, cpus=64), 8)
        self.assertEqual(mod.link_jobs(available=1 * gib, peak=4 * gib, cpus=64), 1)
        self.assertEqual(mod.link_jobs(available=4096 * gib, peak=4 * gib, cpus=16), 16)

    def test_env_override_and_validation(self):
        mod = load_helper()
        self.assertEqual(mod.resolve({'OBS_TIER2_LINK_JOBS': '3'}), 3)
        for bad in ('0', '-2', 'many'):
            with self.subTest(bad=bad), self.assertRaises(SystemExit):
                mod.resolve({'OBS_TIER2_LINK_JOBS': bad})

    def test_cgroup_limit_bounds_available_memory(self):
        mod = load_helper()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            meminfo = root / 'meminfo'
            meminfo.write_text('MemTotal: 134217728 kB\nMemAvailable: 100663296 kB\n')
            cg = root / 'cg'
            cg.mkdir()
            (cg / 'memory.max').write_text(f'{32 * 1024**3}\n')
            (cg / 'memory.current').write_text(f'{8 * 1024**3}\n')
            self.assertEqual(mod.available_bytes(meminfo, [cg]), 24 * 1024**3)
            (cg / 'memory.max').write_text('max\n')
            self.assertEqual(mod.available_bytes(meminfo, [cg]), 96 * 1024**3)

    def test_cli_prints_a_positive_integer(self):
        out = subprocess.run(['uv', 'run', '--no-project', str(HELPER)], check=True, capture_output=True, text=True).stdout
        self.assertRegex(out.strip(), r'^[1-9][0-9]*$')
        self.assertTrue(re.fullmatch(r'[1-9][0-9]*', out.strip()))


if __name__ == '__main__':
    unittest.main()
