#!/usr/bin/env python3
"""Verify a public checkout before archiving its tracked files."""
import hashlib
from pathlib import Path
import subprocess

MANIFEST = 'SOURCE-MANIFEST.sha256'


def verify(root, tracked):
    root = root.resolve()
    expected = set(tracked) - {MANIFEST}
    if MANIFEST not in tracked or not expected:
        raise SystemExit('Expected a public snapshot with a tracked source manifest')
    seen = set()
    for line in (root / MANIFEST).read_text().splitlines():
        digest, separator, name = line.partition('  ')
        if not separator or name not in expected or name in seen:
            raise SystemExit(f'Unexpected or duplicate manifest entry: {name}')
        path = root / name
        if path.is_symlink() or not path.is_file() or not path.resolve().is_relative_to(root):
            raise SystemExit(f'Expected a regular source file: {name}')
        if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
            raise SystemExit(f'Stale source checksum: {name}')
        seen.add(name)
    if expected != seen:
        raise SystemExit(f'Tracked files missing from manifest: {sorted(expected - seen)}')
    print(f'Checked {len(seen)} source files')


if __name__ == '__main__':
    root = Path(__file__).resolve().parents[1]
    files = subprocess.check_output(['git', 'ls-files', '-z'], cwd=root)
    verify(root, files.decode().rstrip('\0').split('\0'))
