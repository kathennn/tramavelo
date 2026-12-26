#!/usr/bin/env python3
"""Fetch the fixed Qt source archive for beta draft staging. Never uploads."""
import argparse
import hashlib
import subprocess
from pathlib import Path

QT_SOURCE = 'qt-everywhere-src-6.12.1.tar.xz'
QT_SOURCE_URI = 'https://download.qt.io/official_releases/qt/6.12/6.12.1/single/' + QT_SOURCE
QT_SOURCE_SHA256 = 'cedb7a6dd4aec5d1c9d03df46028a523c9a274869528a6f3041667f47d14966f'
QT_SOURCE_BYTES = 444_372_928


def verify(path):
    if path.stat().st_size != QT_SOURCE_BYTES:
        raise RuntimeError('Unexpected Qt source archive size')
    state = hashlib.sha256()
    with path.open('rb') as source:
        while chunk := source.read(1 << 20):
            state.update(chunk)
    if state.hexdigest() != QT_SOURCE_SHA256:
        raise RuntimeError('Unexpected Qt source archive SHA-256')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path)
    args = parser.parse_args()
    args.directory.mkdir(parents=True, exist_ok=True)
    archive = args.directory / QT_SOURCE
    if archive.exists():
        verify(archive)
    else:
        piece = archive.with_suffix('.part')
        try:
            subprocess.run(['curl', '--proto', '=https', '--proto-redir', '=https',
                            '--retry', '2', '--fail', '--silent', '--show-error',
                            '--location', '--max-time', '240', QT_SOURCE_URI,
                            '--output', str(piece)], check=True)
            verify(piece)
            piece.replace(archive)
        finally:
            piece.unlink(missing_ok=True)
    print(f'{QT_SOURCE_SHA256}  {archive.name}')


if __name__ == '__main__':
    main()
