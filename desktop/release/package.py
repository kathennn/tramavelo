#!/usr/bin/env python3
"""Build the unpublished desktop release candidates. This script never uploads."""
import argparse
import hashlib
import json
import os
import platform
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
QT_VERSION = '6.12.1'
QTKEYCHAIN_REV = 'e86bc3cbb50b172be61ed857803a372412b6ad85'
LINUX_TOOLING = (
    ('appimagetool', 'https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage',
     'ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0'),
    ('runtime', 'https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64',
     '2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d'),
)


def run(*parts, **options):
    return subprocess.run([str(p) for p in parts], check=True, **options)


def digest(path):
    result = hashlib.sha256()
    with path.open('rb') as f:
        while chunk := f.read(1 << 20):
            result.update(chunk)
    return result.hexdigest()


def write_json(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')


def pkg_arch():
    host = platform.machine().lower()
    if host in ('amd64', 'x86_64'):
        return 'x86_64'
    if host in ('arm64', 'aarch64'):
        return 'arm64'
    raise RuntimeError(f'Unexpected package architecture: {host}')


def exact_version():
    versions = [re.search(pattern, (ROOT / path).read_text(encoding='utf-8')).group(1) for pattern, path in (
        (r'(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"', 'Cargo.toml'),
        (r'project\(TramaveloDesktop VERSION (\d+\.\d+\.\d+)', 'desktop/CMakeLists.txt'),
    )]
    if versions[0] != versions[1]:
        raise RuntimeError(f'The engine and desktop package versions differ: {versions}')
    return versions[0]


def inventory(destination, qt, qtkeychain, features, native_target):
    destination.mkdir(parents=True)
    metadata = json.loads(run('cargo', 'metadata', '--locked', '--format-version', '1',
                              '--features', features, '--filter-platform', native_target,
                              cwd=ROOT, capture_output=True, encoding='utf-8').stdout)
    resolved = {p['id'] for p in metadata['resolve']['nodes']}
    crates = []
    licenses = destination / 'rust-license-files'
    for p in sorted(metadata['packages'], key=lambda v: (v['name'], v['version'])):
        if p['id'] not in resolved or p['source'] is None:
            continue
        source = Path(p['manifest_path']).parent
        license_folder = licenses / (p['name'] + '-' + p['version'])
        copied = []
        candidates = [f for f in source.iterdir() if f.is_file() and
                      re.match(r'^(?:LICEN[CS]E|COPYING|NOTICE|COPYRIGHT|UNLICENSE)(?:[.\-_]|$)', f.name, re.I)]
        if p['license_file']:
            named = source / p['license_file']
            if named.resolve().is_relative_to(source.resolve()) and named.is_file() and named not in candidates:
                candidates.append(named)
        for f in sorted(candidates):
            license_folder.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(f, license_folder / f.name)
            copied.append(f.relative_to(source).as_posix())
        crates.append({'name': p['name'], 'version': p['version'], 'source': p['source'],
                       'repository': p['repository'], 'declared_license': p['license'], 'license_files': copied})
    write_json(destination / 'rust-resolved-dependencies.json', {'target': native_target, 'features': features,
               'scope': 'Cargo dependency graph (includes build dependencies; not a list of every component linked).',
               'packages': crates})
    sdk_specs = destination / 'qt-sdk-spdx'
    sdk_specs.mkdir()
    for bottle in sorted((qt / 'sbom').glob('*.spdx.json')):
        shutil.copyfile(bottle, sdk_specs / bottle.name)
    shutil.copyfile(qtkeychain / 'COPYING', destination / 'QtKeychain.txt')
    shutil.copyfile(ROOT / 'examples/motion/OFL.txt', destination / 'Noto-Font-LICENSE.txt')
    shutil.copyfile(ROOT / 'LICENSE', destination / 'Tramavelo-LICENSE.txt')
    notices = ROOT / 'desktop/release/notices'
    for filename in ('Qt-GPL-3.0-only.txt', 'Qt-LGPL-3.0-only.txt'):
        shutil.copyfile(notices / filename, destination / filename)
    if native_target.endswith('-linux-gnu'):
        pico = ROOT / 'vendor/pico'
        shutil.copytree(pico / 'notices', destination / 'svox-pico')
        shutil.copyfile(pico / 'PROVENANCE.md', destination / 'svox-pico/PROVENANCE.md')
    shutil.copyfile(ROOT / 'desktop/release/BUNDLED-COMPONENTS.txt', destination / 'BUNDLED-COMPONENTS.txt')


def linux_packages(out, stage, work, version):
    bundle = stage / 'opt/tramavelo'
    tools = work / 'appimage-tools'
    tools.mkdir()
    pinned = {}
    for name, url, sha in LINUX_TOOLING:
        path = tools / name
        run('curl', '--fail', '--silent', '--show-error', '--location', '--proto', '=https',
            '--max-time', '90', url, '-o', path)
        if digest(path) != sha:
            raise RuntimeError(f'The pinned {name} checksum did not match')
        path.chmod(0o755)
        pinned[name] = path
    appdir = work / 'Tramavelo.AppDir'
    appdir.mkdir()
    shutil.copytree(bundle, appdir / 'usr', symlinks=True)
    shutil.copyfile(ROOT / 'desktop/release/notices/AppImage-runtime-LICENSE.txt',
                    appdir / 'usr/share/tramavelo/licenses/AppImage-runtime-LICENSE.txt')
    shutil.copyfile(ROOT / 'desktop/branding/tramavelo.desktop', appdir / 'tramavelo.desktop')
    shutil.copyfile(ROOT / 'docs/media/logo.png', appdir / 'tramavelo.png')
    (appdir / '.DirIcon').symlink_to('tramavelo.png')
    launcher = appdir / 'AppRun'
    launcher.write_text('#!/bin/sh\nset -eu\nappdir=${APPDIR:-$(CDPATH="" cd -- "$(dirname -- "$0")" && pwd -P)}\n'
                        'exec "$appdir/usr/bin/TramaveloDesktop" "$@"\n', encoding='utf-8')
    launcher.chmod(0o755)
    run(pinned['appimagetool'], '--appimage-extract-and-run', '--runtime-file', pinned['runtime'],
        '--no-appstream', appdir, out / f'TramaveloDesktop-{version}-linux-x86_64.AppImage',
        env={**os.environ, 'ARCH': 'x86_64'})
    debian = stage / 'DEBIAN'
    debian.mkdir()
    (debian / 'control').write_text(
        f'Package: tramavelo-desktop\nVersion: {version}\nArchitecture: amd64\nSection: video\nPriority: optional\n'
        'Maintainer: Tramavelo <mechelinux26@gmail.com>\nHomepage: https://github.com/kathennn/tramavelo\n'
        'Depends: libc6 (>= 2.39), libgl1, libegl1, libxkbcommon0, libxkbcommon-x11-0, libxcb-cursor0, '
        'libxcb-xinerama0, libsecret-1-0, libfontconfig1, libwayland-client0, libwayland-cursor0\n'
        'Description: Local 2D and 3D timeline editor and renderer\n Uses Tramavelo’s Rust engine for local preview and verified MP4 exports.\n',
        encoding='utf-8')
    shim = stage / 'usr/bin/tramavelo-desktop'
    shim.parent.mkdir(parents=True)
    shim.symlink_to('/opt/tramavelo/bin/TramaveloDesktop')
    for install_path, original in [
        ('usr/share/applications/tramavelo.desktop', ROOT / 'desktop/branding/tramavelo.desktop'),
        ('usr/share/icons/hicolor/1024x1024/apps/tramavelo.png', ROOT / 'docs/media/logo.png'),
        ('usr/share/doc/tramavelo-desktop/copyright', ROOT / 'desktop/release/BUNDLED-COMPONENTS.txt'),
    ]:
        target = stage / install_path
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(original, target)
    run('dpkg-deb', '--root-owner-group', '--build', stage, out / f'tramavelo-desktop_{version}_amd64.deb')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('qtkeychain', type=Path)
    parser.add_argument('work', type=Path)
    parser.add_argument('--expected-sha', required=True)
    args = parser.parse_args()
    key_source, work = args.qtkeychain.resolve(), args.work.resolve()
    sha = run('git', 'rev-parse', 'HEAD', cwd=ROOT, capture_output=True, encoding='utf-8').stdout.strip()
    if not re.fullmatch('[a-f0-9]{40}', args.expected_sha) or sha != args.expected_sha:
        raise RuntimeError('The requested release commit does not match the checkout')
    keychain_rev = run('git', '-C', key_source, 'rev-parse', 'HEAD', capture_output=True, encoding='utf-8').stdout.strip()
    if keychain_rev != QTKEYCHAIN_REV:
        raise RuntimeError('Wrong QtKeychain checkout')
    qt = Path(os.environ['QT_ROOT_DIR']).resolve()
    version = exact_version()
    arch = pkg_arch()
    linux = sys.platform.startswith('linux')
    mac = sys.platform == 'darwin'
    is_windows = sys.platform == 'win32'
    if not ((linux or is_windows) and arch == 'x86_64' or mac):
        raise RuntimeError(f'Unsupported packaging environment: {sys.platform}/{arch}')
    system = 'linux' if linux else 'macos' if mac else 'windows'
    configured_platform = os.environ.get('TRAMAVELO_CANDIDATE_PLATFORM', f'{system}-{arch}')
    if configured_platform != f'{system}-{arch}':
        raise RuntimeError(f'Platform {system}-{arch} differs from the configured {configured_platform}')
    qt_core = json.loads((qt / 'modules/Core.json').read_text(encoding='utf-8'))
    if qt_core.get('version') != QT_VERSION:
        raise RuntimeError(f'The Qt SDK must be {QT_VERSION}')
    native_target = {'linux': 'x86_64-unknown-linux-gnu', 'windows': 'x86_64-pc-windows-msvc',
                     'macos': 'aarch64-apple-darwin' if arch == 'arm64' else 'x86_64-apple-darwin'}[system]
    features = 'native-media,local-bridge' + (',gpu' if not mac else '')
    out, key_build, key_install, app_build, stage = (work / d for d in ('artifacts', 'key-build', 'keychain', 'app', 'stage'))
    out.mkdir(parents=True)
    run('cmake', '-S', key_source, '-B', key_build, '-DCMAKE_BUILD_TYPE=Release', f'-DCMAKE_PREFIX_PATH={qt.as_posix()}',
        f'-DCMAKE_INSTALL_PREFIX={key_install.as_posix()}', '-DBUILD_WITH_QT5=OFF', '-DBUILD_TRANSLATIONS=OFF',
        '-DBUILD_TESTING=OFF', '-DBUILD_SHARED_LIBS=OFF')
    run('cmake', '--build', key_build, '--config', 'Release', '--parallel', '3')
    run('cmake', '--install', key_build, '--config', 'Release')
    notices = work / 'licenses'
    inventory(notices, qt, key_source, features, native_target)
    run('cmake', '-S', ROOT / 'desktop', '-B', app_build, '-DCMAKE_BUILD_TYPE=Release',
        f'-DCMAKE_PREFIX_PATH={qt.as_posix()};{key_install.as_posix()}',
        f'-DTRAMAVELO_KEYCHAIN_NOTICE={key_source.joinpath("COPYING").as_posix()}',
        f'-DTRAMAVELO_DISTRIBUTION_NOTICES={notices.as_posix()}', '-DTRAMAVELO_REQUIRE_KEYCHAIN=ON',
        '-DTRAMAVELO_ENABLE_VULKAN=' + ('OFF' if mac else 'ON'), '-DBUILD_TESTING=OFF')
    run('cmake', '--build', app_build, '--config', 'Release', '--parallel', '3')
    run('cmake', '--install', app_build, '--config', 'Release', '--prefix', stage / 'opt/tramavelo' if linux else stage)
    if linux:
        payload = stage / 'opt/tramavelo'
        for required in ('plugins/platforms/libqxcb.so', 'plugins/platforms/libqwayland.so',
                         'lib/libQt6WaylandClient.so.6'):
            if not (payload / required).is_file():
                raise RuntimeError(f'The Linux GUI payload is missing {required}')
    inventory_path = out / f'inventory-{system}-{arch}.json'
    entries = []
    for f in sorted(stage.rglob('*')):
        name = f.relative_to(stage).as_posix()
        if f.is_symlink():
            entries.append(dict(path=name, symlink=os.readlink(f)))
        elif f.is_file():
            entries.append(dict(path=name, sha256=digest(f), bytes=f.stat().st_size))
    write_json(inventory_path, {'version': version, 'source_commit': sha, 'system': system, 'arch': arch,
               'qt': QT_VERSION, 'qtkeychain_commit': QTKEYCHAIN_REV, 'rust_target': native_target,
               'features': features, 'signed': False, 'notarized': False,
               'scope': 'staged application payload before installer wrapping', 'files': entries})
    if linux:
        linux_packages(out, stage, work, version)
    else:
        suffix = 'dmg' if mac else 'exe'
        package_dir = work / 'cpack'
        run('cpack', '--config', app_build / 'CPackConfig.cmake', '-C', 'Release', '-B', package_dir)
        (package,) = package_dir.glob(f'*.{suffix}')
        shutil.move(package, out / f'TramaveloDesktop-{version}-{system}-{arch}.{suffix}')
    (out / f'SHA256SUMS-{system}-{arch}.txt').write_text(
        ''.join(f'{digest(f)}  {f.name}\n' for f in sorted(out.iterdir()) if f.is_file()), encoding='ascii')


if __name__ == '__main__':
    main()
