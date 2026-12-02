"""Recreate the isolated, pinned AWS-LC research port without editing Cargo cache."""
import hashlib
import json
from pathlib import Path
import shutil

ROOT = Path(__file__).resolve().parent.parent
BASE = ROOT / '.tools/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/aws-lc-sys-0.47.0'
DESTINATION = ROOT / '.tools/aws-lc-sys-switch'


def sha(body):
    return hashlib.sha256(body).hexdigest()


def main():
    changes = json.loads((ROOT / 'patches/aws-lc/port-changes.json').read_text(encoding='utf-8'))
    if not BASE.is_dir():
        raise SystemExit('Fetch pinned aws-lc-sys 0.47.0 into workspace Cargo cache first.')
    prepared = []
    for change in changes['files']:
        relative = Path(change['path'])
        source = (BASE / relative).resolve()
        target = (DESTINATION / relative).resolve()
        if not source.is_relative_to(BASE.resolve()) or not target.is_relative_to(DESTINATION.resolve()):
            raise ValueError('Port path escapes source/destination')
        if change['source_sha256'] is not None:
            if sha(source.read_bytes()) != change['source_sha256']:
                raise ValueError(f'Pinned source differs: {relative}')
            body = source.read_text(encoding='utf-8')
        else:
            body = ''
        for edit in reversed(change['edits']):
            body = body[:edit['start']] + edit['text'] + body[edit['end']:]
        encoded = (body.replace('\n', '\r\n') if change['newline'] == 'crlf' else body).encode('utf-8')
        if sha(encoded) != change['patched_sha256']:
            raise ValueError(f'Reconstructed patch hash differs: {relative}')
        if target.exists() and sha(target.read_bytes()) not in {
                change['source_sha256'], change['patched_sha256']}:
            raise ValueError(f'Unrecognized local edits: {relative}')
        prepared.append((target, encoded))
    if not DESTINATION.exists():
        shutil.copytree(BASE, DESTINATION)
    for target, encoded in prepared:
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(encoded)
    print(f'Prepared isolated aws-lc-sys 0.47.0 port ({len(prepared)} changed files). No cache edits.')


if __name__ == '__main__':
    main()
