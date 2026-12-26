#!/usr/bin/env python3
"""Generic, offline MCP stdio client for a local project selected by its operator."""
import argparse
import json
from pathlib import Path
import subprocess
import time


class Client:
    def __init__(self, executable, project, output):
        self.process = subprocess.Popen([
            str(executable), 'mcp', '--authorize-local', '--project', str(project), '--output', str(output),
        ], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding='utf-8')
        self.counter = 0

    def __enter__(self):
        version = self.request('initialize', {
            'protocolVersion': '2025-11-25', 'capabilities': {},
            'clientInfo': {'name': 'tramavelo-local-example', 'version': '1.0.0'},
        })['protocolVersion']
        if version != '2025-11-25':
            self.__exit__(None, None, None)
            raise RuntimeError('The bridge did not negotiate the expected MCP version')
        self.send({'method': 'notifications/initialized'})
        return self

    def __exit__(self, *_):
        self.process.stdin.close()
        try:
            self.process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait(timeout=5)
        self.process.stdout.close()

    def send(self, request):
        self.process.stdin.write(json.dumps({'jsonrpc': '2.0', **request}) + '\n')
        self.process.stdin.flush()

    def request(self, method, params):
        self.counter += 1
        self.send({'id': self.counter, 'method': method, 'params': params})
        line = self.process.stdout.readline()
        if not line:
            raise RuntimeError('The bridge stopped. Check the project directory, output directory, and engine build.')
        response = json.loads(line)
        if response.get('id') != self.counter or 'error' in response:
            raise RuntimeError('Bridge protocol request failed')
        return response['result']

    def tool(self, tool_name, **arguments):
        result = self.request('tools/call', {'name': tool_name, 'arguments': arguments})
        body = result['structuredContent']
        if result.get('isError'):
            raise RuntimeError(body['error']['message'])
        return body


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('engine', type=Path)
    parser.add_argument('project', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--name', default='review.mp4')
    args = parser.parse_args()
    # Launching this client is the approval to use these exact, separate locations.
    with Client(args.engine.absolute(), args.project.absolute(), args.output.absolute()) as client:
        before = client.tool('project_inspect')['project']
        if not before['clips'] or before['clips'][0]['count'] < 3:
            raise RuntimeError('The sample must have a first clip with at least three frames')
        client.tool('timeline_edit', operation='split', clip=0, at=2)
        render = client.tool('render_start')['job']
        deadline = time.monotonic() + 120
        while True:
            status = client.tool('render_status', job=render)
            if status['state'] == 'verified':
                break
            if status['state'] in ('cancelled', 'failed'):
                raise RuntimeError('The render did not verify')
            if time.monotonic() >= deadline:
                client.tool('render_cancel', job=render)
                raise TimeoutError('Cancelled the local render after two minutes')
            time.sleep(0.1)
        print(json.dumps(client.tool('export_mp4', job=render, name=args.name), ensure_ascii=False))


if __name__ == '__main__':
    main()
