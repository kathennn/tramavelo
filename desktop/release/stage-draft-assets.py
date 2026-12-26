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
RELEASE_ID = 498418400
RELEASE_URL = f'{API}/releases/{RELEASE_ID}'
TAG = 'v0.4.0-beta.1'
DRAFT_TAG = 'untagged-3d123c4eb004307dd2a1'
TITLE = 'Tramavelo v0.4.0 Beta 1'
BRANCH = 'release/v0.4.0'


def api(url, token, *args):
    # Feed headers through stdin, rather than putting the bearer in argv.
    headers = f'Authorization: Bearer {token}\nAccept: application/vnd.github+json\n'
    if not token:
        raise RuntimeError('Missing workflow token for private draft access')
    reply = subprocess.run(['curl', '--proto', '=https', '--silent', '--show-error', '--fail-with-body',
                            '--connect-timeout', '15', '--max-time', '300', '-H', '@-',
                            '-w', '\n%{http_code}', *args, url],
                           input=headers, text=True, capture_output=True)
    body, _, status = reply.stdout.rpartition('\n')
    if reply.returncode:
        raise RuntimeError(f'GitHub release API failed (HTTP {status}, curl {reply.returncode})')
    return json.loads(body)


def digest(path):
    state = hashlib.sha256()
    with path.open('rb') as file:
        while data := file.read(1 << 20):
            state.update(data)
    return 'sha256:' + state.hexdigest()


def verified_draft(token, sha):
    candidate = api(RELEASE_URL, token)
    marker = f'<!-- stage-verified-assets:{sha} -->'
    if (candidate.get('id') != RELEASE_ID or candidate.get('tag_name') not in (TAG, DRAFT_TAG)
            or candidate.get('name') != TITLE
            or not candidate.get('draft') or not candidate.get('prerelease')
            or candidate.get('published_at') is not None
            or candidate.get('target_commitish') != sha
            or marker not in (candidate.get('body') or '')):
        raise ValueError('Release is not the authorized, unpublished pre-release for this commit')
    return candidate


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('artifacts', type=Path, nargs='?')
    parser.add_argument('platform', nargs='?', choices=['linux-x86_64', 'windows-x86_64', 'macos-x86_64', 'macos-arm64'])
    parser.add_argument('--preflight', action='store_true')
    args = parser.parse_args()
    if not args.preflight and (args.artifacts is None or args.platform is None):
        parser.error('Specify artifacts and platform, or --preflight')
    sha = os.environ.get('GITHUB_SHA', '')
    if (os.environ.get('GITHUB_REPOSITORY') != REPO or os.environ.get('GITHUB_REF') != f'refs/heads/{BRANCH}'
            or os.environ.get('GITHUB_EVENT_NAME') != 'workflow_dispatch'
            or not re.fullmatch(r'[a-f0-9]{40}', sha)):
        raise ValueError('Wrong repository, ref, event or commit for beta staging')
    token = os.environ['GH_TOKEN']
    candidate = verified_draft(token, sha)
    if args.preflight:
        print('Confirmed access to the exact unpublished beta draft; no writes attempted')
        return
    release_id = RELEASE_ID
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
        current = verified_draft(token, sha)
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
