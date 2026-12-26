#!/usr/bin/env python3
"""Build an unsigned desktop package for a CI job. Never uploads anything."""
import os
import subprocess
import sys
from pathlib import Path


def run(*args):
    subprocess.run([str(arg) for arg in args], check=True)


def main():
    if len(sys.argv) != 3:
        raise SystemExit('usage: check-package.py <QtKeychain source> <build directory>')
    source, root = map(lambda arg: Path(arg).resolve(), sys.argv[1:])
    repo = Path(__file__).resolve().parents[2]
    qt = Path(os.environ['QT_ROOT_DIR']).resolve()
    key_build, key_install, app_build = (root / s for s in ('keychain-build', 'keychain', 'app'))
    if not (qt / 'lib' / 'cmake' / 'Qt6' / 'Qt6Config.cmake').is_file():
        raise SystemExit('QT_ROOT_DIR must point to the requested Qt SDK')
    if not (source / 'COPYING').is_file():
        raise SystemExit('the QtKeychain source and its license notice are required')
    run('cmake', '-S', source, '-B', key_build, '-DCMAKE_BUILD_TYPE=Release',
        f'-DCMAKE_PREFIX_PATH={qt.as_posix()}', f'-DCMAKE_INSTALL_PREFIX={key_install.as_posix()}',
        '-DBUILD_WITH_QT5=OFF', '-DBUILD_TRANSLATIONS=OFF', '-DBUILD_TESTING=OFF', '-DBUILD_SHARED_LIBS=OFF')
    run('cmake', '--build', key_build, '--config', 'Release', '--parallel', '3')
    run('cmake', '--install', key_build, '--config', 'Release')
    vulkan = 'OFF' if sys.platform == 'darwin' else 'ON'
    run('cmake', '-S', repo / 'desktop', '-B', app_build, '-DCMAKE_BUILD_TYPE=Release',
        f'-DCMAKE_PREFIX_PATH={qt.as_posix()};{key_install.as_posix()}',
        f'-DTRAMAVELO_KEYCHAIN_NOTICE={source.joinpath("COPYING").as_posix()}',
        '-DTRAMAVELO_REQUIRE_KEYCHAIN=ON', f'-DTRAMAVELO_ENABLE_VULKAN={vulkan}', '-DBUILD_TESTING=ON')
    run('cmake', '--build', app_build, '--config', 'Release', '--parallel', '3')
    run('ctest', '--test-dir', app_build, '-C', 'Release', '--output-on-failure', '--no-tests=error')
    run('cpack', '--config', app_build / 'CPackConfig.cmake', '-C', 'Release', '-B', root / 'packages')


if __name__ == '__main__':
    main()
