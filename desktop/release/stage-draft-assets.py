#!/usr/bin/env python3
"""Attach one tested platform's files to the matching GitHub draft only."""
import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path
from urllib.parse import quote

REPO = 'kathennn/tramavelo'
API = f'https://api.github.com/repos/{REPO}'
TAG = 'v0.4.0-beta.1'
BRANCH = 'release/v0.4.0'


def api(url, token, *args):
    # Feed headers through stdin, rather than putting the bearer in argv.
    headers = f'Authorization: Bearer {token}\nAccept: application/vnd.github+json\n'
    reply = subprocess.run(['curl', '--proto', '=https', '--silent', '--show-error', '--fail-with-body',
                            '--connect-timeout', '15', '--max-time', '300', '-H', '@-', *args, url],
                           input=headers, text=True, capture_output=True)
    if reply.returncode:
        raise RuntimeError(f'GitHub release API returned an error (curl {reply.returncode})')
    return json.loads(reply.stdout)


def digest(path):
    state = hashlib.sha256()
    with path.open('rb') as file:
        while data := file.read(1 << 20):
            state.update(data)
    return 'sha256:' + state.hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('artifacts', type=Path)
    parser.add_argument('platform', choices=['linux-x86_64', 'windows-x86_64', 'macos-x86_64', 'macos-arm64'])
    args = parser.parse_args()
    sha = os.environ.get('GITHUB_SHA', '')
    if (os.environ.get('GITHUB_REPOSITORY') != REPO or os.environ.get('GITHUB_REF') != f'refs/heads/{BRANCH}'
            or not re.fullmatch(r'[a-f0-9]{40}', sha)):
        raise ValueError('Wrong repository, ref, or commit for beta staging')
    token = os.environ['GH_TOKEN']
    # This workflow is manually invoked for one exact unpublished draft.
    releases = api(f'{API}/releases?per_page=100', token)
    targets = [item for item in releases if item.get('tag_name') == TAG]
    if not targets:
        raise ValueError('No matching release draft; no installer was attached')
    if len(targets) != 1:
        raise ValueError('Ambiguous beta draft')
    candidate = targets[0]
    marker = f'<!-- stage-verified-assets:{sha} -->'
    if (not candidate.get('draft') or not candidate.get('prerelease')
            or candidate.get('target_commitish') not in (sha, BRANCH)
            or marker not in (candidate.get('body') or '')):
        raise ValueError('Release is not the authorized, unpublished pre-release for this commit')
    if candidate['target_commitish'] == BRANCH:
        ref = api(f'{API}/git/ref/heads/{BRANCH}', token)
        if ref.get('object', {}).get('sha') != sha:
            raise ValueError('The staging branch moved after this run started')
    release_id = int(candidate['id'])
    upload = f'https://uploads.github.com/repos/{REPO}/releases/{release_id}/assets'
    assets_url = f'{API}/releases/{release_id}/assets?per_page=100'
    suffix = '.dmg' if args.platform.startswith('macos-') else '.exe'
    names = [f'TramaveloDesktop-0.4.0-beta.1-{args.platform}{suffix}']
    if args.platform == 'linux-x86_64':
        names = ['tramavelo-desktop_0.4.0-beta.1_amd64.deb', 'TramaveloDesktop-0.4.0-beta.1-linux-x86_64.AppImage',
                 'Tramavelo-AppImage-runtime-source.tar.gz', 'Tramavelo-Qt-ICU-source.tar.gz', 'qt-everywhere-src-6.12.1.tar.xz']
    names += [f'SHA256SUMS-{args.platform}.txt', f'inventory-{args.platform}.json']
    for name in names:
        item = args.artifacts / name
        if not item.is_file() or item.is_symlink():
            raise ValueError(f'Missing expected tested file: {name}')
        value = digest(item)
        current = api(f'{API}/releases/{release_id}', token)
        if not current.get('draft') or not current.get('prerelease') or marker not in (current.get('body') or ''):
            raise ValueError('The release draft changed during staging')
        if current.get('target_commitish') != candidate['target_commitish']:
            raise ValueError('The release target changed during staging')
        existing = [a for a in api(assets_url, token) if a['name'] == name]
        if existing:
            if len(existing) != 1 or existing[0].get('state') != 'uploaded' or existing[0].get('digest') != value:
                raise ValueError(f'Refusing to replace a draft attachment: {name}')
            continue
        uploaded = api(f'{upload}?name={quote(name)}', token, '-X', 'POST',
                       '-H', 'Content-Type: application/octet-stream', '--data-binary', '@' + str(item))
        if (uploaded.get('name') != name or uploaded.get('state') != 'uploaded' or uploaded.get('digest') != value
                or uploaded.get('size') != item.stat().st_size):
            raise ValueError(f'Release asset did not verify: {name}')
        print(f'Staged in GitHub draft: {name}, {value}')


if __name__ == '__main__':
    try:
        main()
    except (ValueError, RuntimeError, KeyError) as error:
        print(error, file=sys.stderr)
        sys.exit(1)
