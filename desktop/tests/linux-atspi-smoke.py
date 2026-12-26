#!/usr/bin/env python3
"""Exercise the installed app through the Linux accessibility bus, independently of Qt internals."""
from pathlib import Path
import sys
import time

import pyatspi


def nodes(node, depth=0):
    if depth > 18:
        return
    try:
        state = node.getState()
        if state.contains(pyatspi.STATE_SHOWING):
            yield node, node.getRoleName(), node.name, state
        for i in range(node.childCount):
            yield from nodes(node.getChildAtIndex(i), depth + 1)
    except (AttributeError, RuntimeError):
        return


def find(role, name, require_enabled=True):
    end = time.monotonic() + 8
    while time.monotonic() < end:
        for app in pyatspi.Registry.getDesktop(0):
            if 'tramavelodesktop' != app.name.lower():
                continue
            for node, label, text, state in nodes(app):
                enabled = state.contains(pyatspi.STATE_ENABLED)
                if label == role and text == name and (enabled or not require_enabled):
                    print(f'{role}: {name}', flush=True)
                    return node
        time.sleep(.06)
    raise RuntimeError(f'Visible AT-SPI {role!r} named {name!r} was not found')


def press(name):
    action = find('push button', name).queryAction()
    for i in range(action.nActions):
        if action.getName(i).lower() in ('press', 'click') and action.doAction(i):
            return
    raise RuntimeError(f'AT-SPI could not press {name!r}')


def enter_path(path):
    field = find('text', 'Local path')
    if not field.getState().contains(pyatspi.STATE_EDITABLE):
        raise RuntimeError('The named path control is not editable')
    if not field.queryEditableText().setTextContents(str(path)):
        raise RuntimeError('AT-SPI could not enter the local path')


def main():
    output = Path(sys.argv[1]).resolve(strict=True)
    project = output / 'example project with spaces'
    project.mkdir()
    press('New from example…')
    enter_path(project)
    press('Create project')
    find('push button', 'Split')
    if not (project / 'project.json').exists():
        raise RuntimeError('Project did not land in the folder selected through AT-SPI')
    find('push button', 'Play preview')
    press('Export MP4…')
    enter_path(output / 'verified.mp4')
    press('Export video')
    if '--no-ffmpeg' in sys.argv[2:]:
        find('push button', 'FFmpeg downloads')
        if (output / 'verified.mp4').exists():
            raise RuntimeError('An MP4 was written without the external encoders')
        print('Linux AT-SPI: local project opened without FFmpeg; export offered installation help.')
        return
    find('progress bar', 'Render progress')
    find('label', 'Verified MP4 saved.')
    if not (output / 'verified.mp4').is_file():
        raise RuntimeError('Export did not land at the path entered through AT-SPI')
    print('Linux AT-SPI: project creation, edit controls, local export, progress and completion verified.')


if __name__ == '__main__':
    main()
