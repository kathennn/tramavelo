#!/usr/bin/env python3
"""Test the real unsigned package with no test-only options or Qt SDK environment."""
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile
import time

TESTS = Path(__file__).resolve().parents[1] / 'tests'
DESKTOP = runpy.run_path(str(TESTS / 'desktop-installed-smoke.py'))


def run(*args, **opts):
    return subprocess.run([str(arg) for arg in args], check=True, **opts)


def one(folder, pattern):
    (result,) = folder.glob(pattern)
    return result


@contextmanager
def linux_deb(folder, work):
    run('sudo', 'apt-get', 'install', '-y', one(folder, '*.deb'), timeout=150)
    try:
        run('dpkg-query', '-W', '-f=${Status} ${Version}\n', 'tramavelo-desktop', timeout=10)
        yield (Path('/usr/bin/tramavelo-desktop'), Path('/opt/tramavelo/bin/tramavelo-engine'),
               Path('/opt/tramavelo/share/tramavelo'))
    finally:
        run('sudo', 'dpkg', '--purge', 'tramavelo-desktop', timeout=60)
        if Path('/usr/bin/tramavelo-desktop').exists():
            raise RuntimeError('The DEB did not remove the application launcher')


@contextmanager
def linux_appimage(folder, work):
    package = one(folder, '*.AppImage')
    package.chmod(0o755)
    run(package, '--appimage-extract', cwd=work, stdout=subprocess.PIPE, timeout=120)
    bundle = work / 'squashfs-root'
    yield bundle / 'AppRun', bundle / 'usr/bin/tramavelo-engine', bundle / 'usr/share/tramavelo'


@contextmanager
def installed(folder, work):
    mac = sys.platform == 'darwin'
    kind, suffix = ('macos_install', 'dmg') if mac else ('windows_install', 'exe')
    with DESKTOP[kind](one(folder, f'*.{suffix}'), work) as gui:
        engine = gui.with_name('tramavelo-engine' + ('' if mac else '.exe'))
        data = gui.parent.parent / ('Resources' if mac else 'share/tramavelo')
        yield gui, engine, data


def launcher_check(gui, example, work, env):
    with (work / 'gui.log').open('wb') as log:
        process = subprocess.Popen([str(gui), '--software', str(example)], env=env, stdout=log, stderr=log)
        try:
            if sys.platform == 'win32':
                deadline = time.monotonic() + 20
                query = f'(Get-Process -Id {process.pid}).MainWindowHandle'
                while time.monotonic() < deadline:
                    if process.poll() is not None:
                        raise RuntimeError(f'Installed GUI exited {process.returncode}')
                    window = run('powershell', '-NoProfile', '-NonInteractive', '-Command', query,
                                 capture_output=True, text=True, timeout=8).stdout.strip()
                    if window.isdecimal() and int(window) != 0:
                        return
                    time.sleep(0.5)
                raise RuntimeError('Installed Windows GUI did not create a top-level window')
            time.sleep(5)
            if process.poll() is not None:
                raise RuntimeError(f'Installed GUI exited {process.returncode}')
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=5)


def verify(folder, mode):
    for line in one(folder, 'SHA256SUMS-*.txt').read_text(encoding='ascii').splitlines():
        expect, name = line.split('  ', 1)
        path = folder / name
        if path.parent != folder or not path.is_file():
            raise RuntimeError(f'Invalid checksum target: {name}')
        sha = hashlib.sha256()
        with path.open('rb') as f:
            while chunk := f.read(1 << 20):
                sha.update(chunk)
        if sha.hexdigest() != expect:
            raise RuntimeError(f'Checksum mismatch: {name}')
    manifest = json.loads(one(folder, 'inventory-*.json').read_text(encoding='utf-8'))
    if manifest['source_commit'] != os.environ['GITHUB_SHA']:
        raise RuntimeError('Wrong candidate commit')
    env = {k: v for k, v in os.environ.items() if not k.startswith(('QT_', 'QML', 'DYLD_', 'LD_LIBRARY_PATH'))}
    requested = ('ffmpeg', 'ffprobe')
    tools = {name: shutil.which(name) for name in requested}
    if not all(tools.values()):
        raise RuntimeError('The smoke runner requires external ffmpeg and ffprobe')
    if sys.platform == 'win32':
        system = Path(env['SYSTEMROOT'])
        base = [str(system / 'System32'), str(system)]
    else:
        base = ['/usr/bin', '/bin', '/usr/sbin', '/sbin']
    env['PATH'] = os.pathsep.join(list(dict.fromkeys([str(Path(p).parent) for p in tools.values()] + base)))
    with tempfile.TemporaryDirectory(prefix='tramavelo-release-smoke-') as root:
        work = Path(root)
        env['XDG_CONFIG_HOME'] = str(work / 'config')
        env['XDG_DATA_HOME'] = str(work / 'data')
        env['XDG_CACHE_HOME'] = str(work / 'cache')
        install = {'deb': linux_deb, 'appimage': linux_appimage, 'native': installed}[mode]
        with install(folder, work) as (gui, engine, resources):
            if not (resources / 'licenses/BUNDLED-COMPONENTS.txt').is_file():
                raise RuntimeError('The third-party notice is missing from the installed candidate')
            install_root = gui.parent.parent
            if sys.platform.startswith('linux'):
                install_root = resources.parent.parent
            if any(p.name.lower() in {'ffmpeg', 'ffprobe', 'ffmpeg.exe', 'ffprobe.exe'}
                   for p in install_root.rglob('*')):
                raise RuntimeError('The beta installer unexpectedly includes a media tool')
            project = resources / 'example/project.json'
            if not sys.platform.startswith('linux'):
                try:
                    launcher_check(gui, project, work, env)
                finally:
                    print((work / 'gui.log').read_text(encoding='utf-8', errors='replace'), flush=True)
            run(engine, 'timeline', 'export', project, '--output', work / 'verified.mp4', '--media', 'ffmpeg',
                env=env, timeout=100)
            run(sys.executable, TESTS / 'verify-smoke-media.py', work, timeout=20)
            if sys.platform == 'win32':
                if any(p.name.casefold() == 'opengl32sw.dll' for p in install_root.rglob('*')):
                    raise RuntimeError('The installed Windows beta includes the optional Mesa fallback')
                DESKTOP['windows_bridge_probe'](gui, work, env)
            if sys.platform.startswith('linux'):
                libdir = install_root / 'lib'
                for line in (resources / 'licenses/ICU-73.2-SHA256SUMS.txt').read_text(encoding='ascii').splitlines():
                    sha, name = line.split('  ', 1)
                    with (libdir / name).open('rb') as library:
                        actual_hash = hashlib.file_digest(library, 'sha256').hexdigest()
                    if actual_hash != sha:
                        raise RuntimeError(f'Packaged ICU library does not match its rebuild: {name}')
                loader = run('ldd', libdir / 'libQt6Core.so.6', env=env, capture_output=True, text=True,
                             timeout=10).stdout
                if 'not found' in loader:
                    raise RuntimeError(f'Packaged QtCore has an unresolved dependency:\n{loader}')
                for lib in ('icudata', 'icui18n', 'icuuc'):
                    name = f'lib{lib}.so.73'
                    if f'{name} => {libdir / name}' not in loader:
                        raise RuntimeError(f'Packaged QtCore is not loading the companion {name}:\n{loader}')
                # The independent Wayland test drives production GUI controls and checks its export.
                run('bash', Path(__file__).with_name('smoke-wayland.sh'), gui, work / 'wayland', timeout=75)
                # Check Qt's other public Linux platform path outside the SDK.
                x11 = work / 'x11'
                x11.mkdir()
                env['QT_QPA_PLATFORM'] = 'xcb'
                env['XDG_CONFIG_HOME'] = str(x11 / 'config')
                env['XDG_DATA_HOME'] = str(x11 / 'data')
                env['XDG_CACHE_HOME'] = str(x11 / 'cache')
                run('xvfb-run', '--auto-servernum', '--server-args=-screen 0 1440x900x24',
                    'dbus-run-session', '--', 'bash', TESTS / 'linux-atspi-installed.sh', gui, x11,
                    env=env, timeout=75)
                missing_env = {**env, 'TRAMAVELO_SMOKE_NO_FFMPEG': '1',
                               'XDG_CONFIG_HOME': str(work / 'without-ffmpeg' / 'config')}
                run('xvfb-run', '--auto-servernum', '--server-args=-screen 0 1440x900x24',
                    'dbus-run-session', '--', 'bash', TESTS / 'linux-atspi-installed.sh', gui,
                    work / 'without-ffmpeg', env=missing_env, timeout=75)
    print(f'Unsigned {mode} candidate verified for {manifest["source_commit"]}.')


if __name__ == '__main__':
    if len(sys.argv) != 3:
        raise SystemExit('usage: smoke.py <artifact directory> <deb|appimage|native>')
    verify(Path(sys.argv[1]).resolve(), sys.argv[2])
