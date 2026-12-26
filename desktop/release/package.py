#!/usr/bin/env python3
"""Build the unpublished desktop release candidates. This script never uploads."""
import argparse
import hashlib
import json
import os
import zipfile
import platform
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
QT_VERSION = '6.12.1'
BETA = 'beta.1'
CODEC_CRATES = {'rff-codec-h264', 'rusty_aac', 'rusty_h264', 'rusty_h264-encoder', 'rusty_h264-decoder'}
QTKEYCHAIN_REV = 'e86bc3cbb50b172be61ed857803a372412b6ad85'
LINUX_TOOLING = (
    ('appimagetool', 'https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage',
     'ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0'),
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


def upstream_rust_notices(source, name, version, destination):
    package = f'{name}-{version}'
    if not re.fullmatch(r'[A-Za-z0-9_+.-]+', package):
        raise RuntimeError('Invalid crate name for upstream notice lookup')
    archive = ROOT / 'desktop/release/notices/Rust-upstream-notices.zip'
    with zipfile.ZipFile(archive) as bundle:
        try:
            provenance = bundle.read(f'{package}/SOURCE.json')
        except KeyError as error:
            raise RuntimeError(f'No verified upstream license files for {package}') from error
        record = json.loads(provenance)
        revision = json.loads((source / '.cargo_vcs_info.json').read_text(encoding='utf-8'))['git']['sha1']
        if (record['crate'], record['version'], record['upstream_revision']) != (name, version, revision):
            raise RuntimeError(f'Upstream license provenance does not match the published {package} crate')
        destination.mkdir(parents=True, exist_ok=True)
        paths = []
        for entry in record['notices']:
            file_name = entry['file']
            if not re.fullmatch(r'[A-Za-z0-9_+.-]+', file_name) or file_name in ('.', '..'):
                raise RuntimeError(f'Invalid upstream notice filename for {package}')
            contents = bundle.read(f'{package}/{file_name}')
            if hashlib.sha256(contents).hexdigest() != entry['sha256']:
                raise RuntimeError(f'Upstream notice checksum mismatch for {package}')
            (destination / file_name).write_bytes(contents)
            paths.append(file_name)
        if not paths:
            raise RuntimeError(f'Empty upstream notice set for {package}')
        (destination / 'SOURCE.json').write_bytes(provenance)
        return paths + ['SOURCE.json']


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
        notice_origin = 'published crate source'
        if not copied:
            copied = upstream_rust_notices(source, p['name'], p['version'], license_folder)
            notice_origin = 'matching upstream revision with SOURCE.json provenance'
        crates.append({'name': p['name'], 'version': p['version'], 'source': p['source'],
                       'repository': p['repository'], 'declared_license': p['license'], 'license_files': copied,
                       'notice_origin': notice_origin})
    if CODEC_CRATES.intersection(p['name'] for p in crates):
        raise RuntimeError('The beta engine must not include native H.264/AAC crates')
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
    for filename in ('Qt-GPL-3.0-only.txt', 'Qt-LGPL-3.0-only.txt', 'Qt-6.12.1-third-party-notices.zip'):
        shutil.copyfile(notices / filename, destination / filename)
    if native_target.endswith('-linux-gnu'):
        shutil.copyfile(notices / 'ICU-73.2-LICENSE.txt', destination / 'ICU-73.2-LICENSE.txt')
        pico = ROOT / 'vendor/pico'
        shutil.copytree(pico / 'notices', destination / 'svox-pico')
        shutil.copyfile(pico / 'PROVENANCE.md', destination / 'svox-pico/PROVENANCE.md')
    shutil.copyfile(ROOT / 'desktop/release/BUNDLED-COMPONENTS.txt', destination / 'BUNDLED-COMPONENTS.txt')


def linux_packages(out, stage, work, version, runtime_build):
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
    rt = runtime_build / 'result'
    if not (rt / 'runtime-x86_64').is_file() or not (rt / 'Tramavelo-AppImage-runtime-source.tar.gz').is_file():
        raise RuntimeError('A source-traceable AppImage runtime and its corresponding source are required')
    for src, name in ((rt / 'Runtime-LICENSE.txt', 'AppImage-runtime-LICENSE.txt'),
                      (rt / 'runtime-archive-hashes.txt', 'AppImage-runtime-hashes.txt'),
                      (ROOT / 'docs/appimage-runtime.md', 'AppImage-rebuild.md')):
        shutil.copyfile(src, appdir / 'usr/share/tramavelo/licenses' / name)
    shutil.copyfile(rt / 'Tramavelo-AppImage-runtime-source.tar.gz',
                    out / 'Tramavelo-AppImage-runtime-source.tar.gz')
    shutil.copyfile(ROOT / 'desktop/branding/tramavelo.desktop', appdir / 'tramavelo.desktop')
    shutil.copyfile(ROOT / 'docs/media/logo.png', appdir / 'tramavelo.png')
    (appdir / '.DirIcon').symlink_to('tramavelo.png')
    launcher = appdir / 'AppRun'
    shutil.copyfile(ROOT / 'desktop/release/AppRun', launcher)
    launcher.chmod(0o755)
    run(pinned['appimagetool'], '--appimage-extract-and-run', '--runtime-file', rt / 'runtime-x86_64',
        '--no-appstream', appdir, out / f'TramaveloDesktop-{version}-{BETA}-linux-x86_64.AppImage',
        env={**os.environ, 'ARCH': 'x86_64'})
    debian = stage / 'DEBIAN'
    debian.mkdir()
    (debian / 'control').write_text(
        f'Package: tramavelo-desktop\nVersion: {version}~{BETA}\nArchitecture: amd64\nSection: video\nPriority: optional\n'
        'Maintainer: Tramavelo <mechelinux26@gmail.com>\nHomepage: https://github.com/kathennn/tramavelo\n'
        'Depends: libc6 (>= 2.39), libgl1, libegl1, libopengl0, libxkbcommon0, libxkbcommon-x11-0, libxcb-cursor0, '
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
    run('dpkg-deb', '--root-owner-group', '--build', stage, out / f'tramavelo-desktop_{version}-{BETA}_amd64.deb')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('qtkeychain', type=Path)
    parser.add_argument('work', type=Path)
    parser.add_argument('--expected-sha', required=True)
    parser.add_argument('--appimage-runtime', type=Path)
    parser.add_argument('--icu-build', type=Path)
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
    features = 'local-bridge' + (',gpu' if not mac else '')
    out, key_build, key_install, app_build, stage = (work / d for d in ('artifacts', 'key-build', 'keychain', 'app', 'stage'))
    out.mkdir(parents=True)
    run('cmake', '-S', key_source, '-B', key_build, '-DCMAKE_BUILD_TYPE=Release', f'-DCMAKE_PREFIX_PATH={qt.as_posix()}',
        f'-DCMAKE_INSTALL_PREFIX={key_install.as_posix()}', '-DBUILD_WITH_QT5=OFF', '-DBUILD_TRANSLATIONS=OFF',
        '-DBUILD_TESTING=OFF', '-DBUILD_SHARED_LIBS=OFF')
    run('cmake', '--build', key_build, '--config', 'Release', '--parallel', '3')
    run('cmake', '--install', key_build, '--config', 'Release')
    notices = work / 'licenses'
    inventory(notices, qt, key_source, features, native_target)
    distro_args = []
    if is_windows:
        redist = Path(os.environ['TRAMAVELO_MSVC_REDIST_DIRECTORY']).resolve()
        if redist.name != 'Microsoft.VC143.CRT' or redist.parent.name != 'x64':
            raise RuntimeError('Expected the official Visual C++ x64 redistribution directory')
        distro_args.append(f'-DTRAMAVELO_MSVC_REDIST_DIRECTORY={redist.as_posix()}')
    run('cmake', '-S', ROOT / 'desktop', '-B', app_build, '-DCMAKE_BUILD_TYPE=Release',
        f'-DCMAKE_PREFIX_PATH={qt.as_posix()};{key_install.as_posix()}',
        f'-DTRAMAVELO_KEYCHAIN_NOTICE={key_source.joinpath("COPYING").as_posix()}',
        f'-DTRAMAVELO_DISTRIBUTION_NOTICES={notices.as_posix()}', '-DTRAMAVELO_REQUIRE_KEYCHAIN=ON',
        '-DTRAMAVELO_DESKTOP_NATIVE_MEDIA=OFF',
        '-DTRAMAVELO_ENABLE_VULKAN=' + ('OFF' if mac else 'ON'), '-DBUILD_TESTING=OFF', *distro_args)
    run('cmake', '--build', app_build, '--config', 'Release', '--parallel', '3')
    run('cmake', '--install', app_build, '--config', 'Release', '--prefix', stage / 'opt/tramavelo' if linux else stage)
    if linux:
        payload = stage / 'opt/tramavelo'
        if not args.icu_build:
            raise RuntimeError('Linux beta requires the rebuilt Qt companion ICU')
        icu_build = args.icu_build.resolve()
        for lib in ('icudata', 'icui18n', 'icuuc'):
            name = f'lib{lib}.so.73.2'
            directory = payload / 'lib'
            soname = directory / f'lib{lib}.so.73'
            # Qt's deploy script may normalize ELF bytes. Keep the exact rebuilt
            # companion binaries and let QtCore resolve its direct $ORIGIN deps.
            (directory / name).unlink(missing_ok=True)
            soname.unlink(missing_ok=True)
            shutil.copy2(icu_build / 'install/lib' / name, directory / name)
            soname.symlink_to(name)
        icu_license = payload / 'share/tramavelo/licenses'
        shutil.copyfile(icu_build / 'rebuilt-icu-library-hashes.txt', icu_license / 'ICU-73.2-SHA256SUMS.txt')
        for folder in ('wayland-graphics-integration-server', 'wayland-shell-integration-server'):
            dropped = payload / 'plugins' / folder
            if dropped.is_dir():
                shutil.rmtree(dropped)
        # Treat GLVND as a system dependency, like EGL and the GL drivers,
        # and do not redistribute the CI runner's distribution binary.
        for glvnd in (payload / 'lib').glob('libOpenGL.so*'):
            glvnd.unlink()
        for required in ('plugins/platforms/libqxcb.so', 'plugins/platforms/libqwayland.so',
                         'lib/libQt6WaylandClient.so.6'):
            if not (payload / required).is_file():
                raise RuntimeError(f'The Linux GUI payload is missing {required}')
    else:
        if any(re.fullmatch(r'(?:lib)?icu(?:uc|data|i18n)[0-9.]*\.(?:dll|dylib)', f.name, re.I)
               for f in stage.rglob('*')):
            raise RuntimeError('Unexpected separately bundled ICU on a non-Linux target')
        if is_windows:
            if any(p.name.casefold() == 'opengl32sw.dll' for p in stage.rglob('*')):
                raise RuntimeError('The beta must use system OpenGL, not the optional Mesa fallback')
            vc_work = stage / 'share/tramavelo/licenses' / 'Microsoft-runtime-provenance.txt'
            bdir = stage / 'bin'
            crt_dlls = [p for p in sorted(redist.glob('*.dll')) if (bdir / p.name).is_file()]
            if not crt_dlls or any(digest(p) != digest(bdir / p.name) for p in crt_dlls):
                raise RuntimeError('Windows runtime DLLs must match the original REDIST files')
            vc_work.write_text('Visual Studio 2022 x64 REDIST runtime\n'
                               'https://learn.microsoft.com/en-us/visualstudio/releases/2022/redistribution\n'
                               f'Redistribution runtime version: {redist.parent.parent.name}\n' +
                               ''.join(f'{digest(p)}  {p.name}\n' for p in crt_dlls), encoding='utf-8')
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
               'features': features, 'channel': BETA, 'trusted_release_signature': False, 'notarized': False,
               'scope': 'staged application payload before installer wrapping', 'files': entries})
    if linux:
        if not args.appimage_runtime:
            raise RuntimeError('The Linux beta requires --appimage-runtime')
        linux_packages(out, stage, work, version, args.appimage_runtime.resolve())
        shutil.copyfile(icu_build / 'Tramavelo-Qt-ICU-source.tar.gz', out / 'Tramavelo-Qt-ICU-source.tar.gz')
        run(sys.executable, ROOT / 'desktop/release/qt-source.py', out)
    else:
        suffix = 'dmg' if mac else 'exe'
        package_dir = work / 'cpack'
        run('cpack', '--config', app_build / 'CPackConfig.cmake', '-C', 'Release', '-B', package_dir)
        (package,) = package_dir.glob(f'*.{suffix}')
        shutil.move(package, out / f'TramaveloDesktop-{version}-{BETA}-{system}-{arch}.{suffix}')
    (out / f'SHA256SUMS-{system}-{arch}.txt').write_text(
        ''.join(f'{digest(f)}  {f.name}\n' for f in sorted(out.iterdir()) if f.is_file()), encoding='ascii')


if __name__ == '__main__':
    main()
