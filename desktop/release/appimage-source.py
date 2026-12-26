#!/usr/bin/env python3
"""Stage the x86-64 AppImage runtime source and its pinned build environment."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import argparse
import hashlib
import re
import subprocess

ALPINE_SOURCE = 'https://distfiles.alpinelinux.org/distfiles/v3.21/'
ALPINE_ROOT = 'https://dl-cdn.alpinelinux.org/alpine/v3.21/releases/x86_64/'
APORTS = 'https://raw.githubusercontent.com/alpinelinux/aports/'
MINIROOT = 'alpine-minirootfs-3.21.10-x86_64.tar.gz'
MINIROOT_DIGEST = 'd225c786541b5ae5ba006ef541701d9ecc7e732bd16317c08adfb93212345efa'
APORTS_REVISIONS = (
    ('5245849e14d213abe18d589b4b80d65793327940/main/musl', '226b1016860e931a7bd186e6f3160fe057e7098e65bf84c9e2b3e655804db5e0'),
    ('d3332621d44c2c4cf52e52217b16674db190212c/main/zlib', '4f36ca092f06125076baff75624deb977a1ecbd3deda6e1bbdc7ebc02802ce21'),
    ('830652b9a76f070b8a2dd05979fe7e7475418a17/main/zstd', '6d04e2181163a2051dc63de04f6e24820d0f54d0f00fb89ff99c00faae312c63'),
    ('5a1a5dc3216a69e3cd66a57ee07cb5ef01b8be39/community/mimalloc2', 'bb2618381e98ef508b41697d9177b7d1fef6f61bf38543aa055b9e0002c3c54b'),
    ('1a03a2a9c9e77f1a07d48b6f6805e72c8c63c03f/main/gcc', '392e19a434cd12e8eb6d3ef2b941fdc6a170d4e2e4f74d6014125fe0852660cb'),
)
CORE_SOURCES = (
    ('type2-runtime.tar.gz', 'https://codeload.github.com/AppImage/type2-runtime/tar.gz/dd6cebedcbddde9c82f89b011e8e1d40b6e43868', 'f5fec23be76e50e2445ed2d018bac49b367490fc483c62c4637e99ec705d27ba'),
    ('fuse-3.15.0.tar.xz', 'https://github.com/libfuse/libfuse/releases/download/fuse-3.15.0/fuse-3.15.0.tar.xz', '70589cfd5e1cff7ccd6ac91c86c01be340b227285c5e200baa284e401eea2ca0'),
    ('squashfuse-0.5.2.tar.gz', 'https://github.com/vasi/squashfuse/archive/0.5.2.tar.gz', 'db0238c5981dabbd80ee09ae15387f390091668ca060a7bc38047912491443d3'),
)


def fetch(path, uri, expected, algo):
    path.parent.mkdir(parents=True, exist_ok=True)
    fresh = not path.exists()
    part = path.with_name(path.name + '.part') if fresh else path
    try:
        if fresh:
            subprocess.run(['curl', '--proto', '=https', '--proto-redir', '=https', '--fail', '--silent',
                            '--show-error', '--location', '--retry', '2', '--max-time', '120', uri,
                            '--output', str(part)], check=True)
        hashed = hashlib.new(algo)
        with part.open('rb') as source:
            while chunk := source.read(1 << 20):
                hashed.update(chunk)
        if hashed.hexdigest() != expected:
            raise ValueError(f'{algo} mismatch for {path.name}')
        if fresh:
            part.replace(path)
    finally:
        if fresh:
            part.unlink(missing_ok=True)


def aports_files(destination, spec, expected):
    uri = APORTS + spec + '/'
    folder = destination / 'aports' / spec.rsplit('/', 1)[-1]
    build = folder / 'APKBUILD'
    fetch(build, uri + 'APKBUILD', expected, 'sha256')
    # Parse only the integrity records. Do not run the remote APKBUILD as shell.
    records = re.search(r'(?ms)^sha512sums="\n([^\"]+)^"$', build.read_text())
    if records is None:
        raise ValueError(f'Missing source digests in {spec}')
    for line in records[1].splitlines():
        h, name = line.split()
        if not re.fullmatch('[0-9a-f]{128}', h) or not re.fullmatch('[0-9A-Za-z_][0-9A-Za-z._+-]*', name):
            raise ValueError(f'Invalid Alpine integrity record in {spec}')
        upstream = ALPINE_SOURCE if name.endswith(('.tar.xz', '.tar.gz')) else uri
        fetch(folder / name, upstream + name, h, 'sha512')
    (folder / 'APORTS-REVISION.txt').write_text(uri + 'APKBUILD\n')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path)
    args = parser.parse_args()
    directory = args.directory
    sources = directory / 'runtime-source'
    builds = directory / 'environment'
    with ThreadPoolExecutor(max_workers=8) as pool:
        jobs = [pool.submit(fetch, builds / MINIROOT, ALPINE_ROOT + MINIROOT, MINIROOT_DIGEST, 'sha256')]
        jobs += [pool.submit(fetch, sources / name, uri, h, 'sha256') for name, uri, h in CORE_SOURCES]
        jobs += [pool.submit(aports_files, sources, spec, h) for spec, h in APORTS_REVISIONS]
        for job in jobs:
            job.result()


if __name__ == '__main__':
    main()
