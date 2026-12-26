#!/usr/bin/env python3
"""Collect upstream notices for the Qt modules this installer may deploy."""
import argparse
import json
from pathlib import Path, PurePosixPath
import posixpath
import tarfile
import zipfile

from importlib import import_module

qt_source = import_module('qt-source')
MODULES = {'qtbase', 'qtdeclarative', 'qtsvg', 'qttranslations', 'qtwayland'}
TOP = 'qt-everywhere-src-6.12.1'


def payload(archive, member):
    if not member.isfile() or member.size > 2 ** 20:
        raise RuntimeError(f'Invalid Qt notice file: {member.name}')
    with archive.extractfile(member) as file:
        return file.read()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('qt_archive', type=Path)
    parser.add_argument('notice_zip', type=Path)
    args = parser.parse_args()
    qt_source.verify(args.qt_archive)
    data = {}
    refs = set()
    with tarfile.open(args.qt_archive, 'r|xz') as archive:
        for member in archive:
            path = PurePosixPath(member.name)
            parts = path.parts
            if len(parts) < 4 or parts[0] != TOP or parts[1] not in MODULES or not member.isfile():
                continue
            if parts[2] == 'LICENSES':
                data[member.name] = payload(archive, member)
            elif parts[2] in {'src', 'cmake'} and path.name == 'qt_attribution.json':
                data[member.name] = payload(archive, member)
                entries = json.loads(data[member.name], strict=False)
                for entry in entries if isinstance(entries, list) else [entries]:
                    names = [entry[k] for k in ('LicenseFile', 'CopyrightFile') if entry.get(k)]
                    names += entry.get('LicenseFiles', [])
                    directory = str(path.parent)
                    for name in names:
                        reference = posixpath.normpath(posixpath.join(directory, name))
                        if not reference.startswith(f'{TOP}/{parts[1]}/'):
                            raise ValueError(f'Qt notice reference escaped its module: {reference}')
                        refs.add(reference)
    if not data or not refs:
        raise RuntimeError('No matching Qt module notice records')
    missing = refs.difference(data)
    with tarfile.open(args.qt_archive, 'r|xz') as archive:
        for member in archive:
            if member.name in missing:
                data[member.name] = payload(archive, member)
                missing.remove(member.name)
                if not missing:
                    break
    if missing:
        raise RuntimeError(f'Missing upstream Qt notices: {sorted(missing)}')
    args.notice_zip.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(args.notice_zip, 'w', compression=zipfile.ZIP_DEFLATED, compresslevel=9) as result:
        for name, content in sorted(data.items()):
            entry = zipfile.ZipInfo(name, (2026, 12, 26, 0, 0, 0))
            entry.compress_type = zipfile.ZIP_DEFLATED
            result.writestr(entry, content, compresslevel=9)
    print(f'{len(data)} upstream license and attribution files')


if __name__ == '__main__':
    main()
