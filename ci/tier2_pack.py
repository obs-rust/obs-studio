#!/usr/bin/env -S uv run --script
"""Pack Tier 2 with setup-soldr's (or the caller's) zstd environment."""
from pathlib import Path
import subprocess
import sys


def pack(build: Path, output: Path) -> None:
    output.mkdir(parents=True, exist_ok=True)
    archive = output / 'tier2-tree.tar.zst'
    # The test jobs download this at about 0.5 MB/s, so size matters (#7733).
    # The test programs share much code: let zstd look back 128 MB, not 2 MB.
    # That is the largest window a plain `zstd -d` or `tar -xf` accepts.
    # No explicit level or thread count: tar's zstd process inherits
    # ZSTD_CLEVEL/ZSTD_NBTHREADS, exported by setup-soldr when it selects a
    # policy. An unset environment preserves the hosted zstd defaults.
    subprocess.run(['tar', '-I', 'zstd --long=27', '-cf', str(archive), '-C', str(build),
                    # Only the compiler and the linker read these.
                    '--exclude=*.o', '--exclude=*.a', '--exclude=*.rlib', '--exclude=*.rmeta', '--exclude=*.gch',
                    '--exclude=tree/cargo', 'tree'], check=True)
    print(f'== packed {archive.stat().st_size} bytes')


if __name__ == '__main__':
    pack(Path(sys.argv[1]), Path(sys.argv[2]))
