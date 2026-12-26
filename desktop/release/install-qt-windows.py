#!/usr/bin/env python3
"""Select the pinned Qt Windows index layout absent from aqtinstall 3.3.0."""
import argparse
from importlib.metadata import version
import sys

from aqt import main as aqt_main
from aqt.archives import QtArchives

QT_VERSION = '6.12.1'
AQT_VERSION = '3.3.0'
ARCH = 'win64_msvc2022_64'


def install():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('install_dir')
    parser.add_argument('--dry-run', action='store_true')
    args = parser.parse_args()
    if version('aqtinstall') != AQT_VERSION:
        raise RuntimeError(f'This index adapter requires aqtinstall {AQT_VERSION}')
    if not args.dry_run and sys.platform != 'win32':
        raise RuntimeError('This installer only provisions a Windows SDK')

    original_suffix = QtArchives._arch_ext

    def windows_suffix(self):
        if (self.os_name, self.target, str(self.version), self.arch) == ('windows', 'desktop', QT_VERSION, ARCH):
            return '_msvc2022_64'
        return original_suffix(self)

    # Qt moved just this Windows index under qt6_6121_msvc2022_64. Leave all
    # checksum and archive handling in aqtinstall unchanged. Remove this
    # adapter when updating to a version that recognizes the official layout.
    QtArchives._arch_ext = windows_suffix
    extra = ['--dry-run'] if args.dry_run else []
    sys.argv = ['aqt', 'install-qt', 'windows', 'desktop', QT_VERSION, ARCH,
                '--outputdir', args.install_dir, '--timeout', '30', *extra]
    return aqt_main()


if __name__ == '__main__':
    sys.exit(install())
