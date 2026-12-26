#!/usr/bin/env python3
"""Use the macOS disk image or Windows NSIS installer, not the build tree."""
from contextlib import contextmanager
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def run(*args, **options):
    return subprocess.run([str(a) for a in args], check=True, **options)


@contextmanager
def macos_install(package, root):
    volume = root / 'volume'
    volume.mkdir()
    run('hdiutil', 'attach', package, '-readonly', '-nobrowse', '-mountpoint', volume, timeout=60)
    try:
        target = root / 'TramaveloDesktop.app'
        run('ditto', volume / target.name, target, timeout=60)
        yield target / 'Contents' / 'MacOS' / 'TramaveloDesktop'
    finally:
        run('hdiutil', 'detach', volume, timeout=30)


@contextmanager
def windows_install(package, root):
    target = root / 'Installed app'
    # NSIS requires the unquoted /D= path at the end, including when it has spaces.
    subprocess.run(f'"{package}" /S /D={target}', executable=str(package), check=True, timeout=90)
    try:
        yield target / 'bin' / 'TramaveloDesktop.exe'
    finally:
        uninstaller = target / 'Uninstall.exe'
        if not uninstaller.is_file():
            raise RuntimeError(f'NSIS uninstaller was not found under {target}')
        subprocess.run(f'"{uninstaller}" /S _?={target}', executable=str(uninstaller), check=True, timeout=60)
        if (target / 'bin' / 'TramaveloDesktop.exe').exists():
            raise RuntimeError('NSIS uninstaller left the desktop executable installed')


def windows_bridge_probe(executable, parent, env):
    engine = executable.with_name('tramavelo-engine.exe')
    sample = executable.parent.parent / 'share' / 'tramavelo' / 'example'
    with tempfile.TemporaryDirectory(prefix='bridge-probe-', dir=parent) as work:
        root = Path(work)
        inputs, output = root / 'project', root / 'exports'
        shutil.copytree(sample, inputs)
        output.mkdir()
        params = {'protocolVersion': '2025-11-25', 'capabilities': {},
                  'clientInfo': {'name': 'installed-smoke', 'version': '1'}}
        request = json.dumps({'jsonrpc': '2.0', 'id': 1, 'method': 'initialize', 'params': params}) + '\n'
        completed = subprocess.run([str(engine), 'mcp', '--authorize-local', '--project', str(inputs / 'project.json'),
                                    '--output', str(output)], input=request, encoding='utf-8', errors='replace',
                                   env=env, capture_output=True, timeout=30, check=False)
        if completed.returncode != 0:
            raise RuntimeError(f'Installed console bridge exited {completed.returncode}: {completed.stderr.strip()[:512]}')
        reply = json.loads(completed.stdout)
        if reply.get('id') != 1 or reply.get('result', {}).get('protocolVersion') != '2025-11-25':
            raise RuntimeError('Installed console bridge did not initialize as MCP 2025-11-25')
        print('Independent Windows console bridge initialization passed.', flush=True)


def main():
    if len(sys.argv) != 3 or sys.platform not in ('darwin', 'win32'):
        raise SystemExit('usage: desktop-installed-smoke.py <package folder> <new captures directory> (macOS/Windows)')
    package_dir, captures = [Path(p).resolve() for p in sys.argv[1:]]
    mac = sys.platform == 'darwin'
    pattern = '*.dmg' if mac else '*.exe'
    installers = list(package_dir.glob(pattern))
    if len(installers) != 1:
        raise SystemExit(f'expected exactly one {pattern} installer under {package_dir}, found {len(installers)}')
    ffprobe = shutil.which('ffprobe')
    if ffprobe is None:
        raise SystemExit('ffprobe must be installed for independent test verification')
    captures.mkdir(parents=True)
    install = macos_install if mac else windows_install
    env = {**os.environ}
    for name in ('QT_PLUGIN_PATH', 'QT_ROOT_DIR', 'QTDIR', 'QML_IMPORT_PATH', 'QML2_IMPORT_PATH', 'DYLD_LIBRARY_PATH',
                 'QT_QPA_PLATFORM', 'QT_QUICK_BACKEND'):
        env.pop(name, None)
    if mac:
        env['PATH'] = '/usr/bin:/bin:/usr/sbin:/sbin'
    else:
        # Windows exposes environment keys in uppercase when copied to a dict.
        system_root = env.get('SYSTEMROOT') or env.get('WINDIR')
        if not system_root:
            raise SystemExit('SYSTEMROOT or WINDIR is required for the isolated Windows smoke test')
        system = Path(system_root)
        env['PATH'] = f'{system / "System32"};{system}'
    with tempfile.TemporaryDirectory(prefix='tramavelo-installed-') as base:
        with install(installers[0], Path(base)) as executable:
            if not mac:
                windows_bridge_probe(executable, captures.parent, env)
            try:
                run(executable, '--software', '--smoke-test', captures, timeout=75, env=env)
            except (subprocess.CalledProcessError, subprocess.TimeoutExpired):
                failure = captures / 'smoke-failure.txt'
                if failure.is_file():
                    print(failure.read_text(encoding='utf-8'), file=sys.stderr, flush=True)
                else:
                    print('The app exited before writing a smoke diagnostic.', file=sys.stderr, flush=True)
                raise
    run(sys.executable, Path(__file__).with_name('verify-smoke-media.py'), captures, '--bridge', timeout=15)


if __name__ == '__main__':
    main()
