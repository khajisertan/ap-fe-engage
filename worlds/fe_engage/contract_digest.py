"""Current campaign compatibility: identical named-input framing in Rust/Python."""
import hashlib
import json
import pkgutil
from pathlib import Path

VERSION = 27


def normalize(name, body):
    text = body.decode('utf-8').replace('\r\n', '\n').replace('\r', '\n')
    return text.encode('utf-8')


def calculate(manifest, read_input):
    spec = json.loads(manifest)
    names = spec['inputs']
    if spec['schema'] != 1 or spec['contract_version'] != VERSION or spec['domain'] != 'engage-contract-v1':
        raise ValueError('Unsupported contract manifest')
    if names != sorted(set(names)) or any('..' in name or '\\' in name or name.startswith('/') for name in names):
        raise ValueError('Contract inputs must be unique, sorted relative paths')
    digest = hashlib.sha256(b'engage-contract-v1\0')
    for name in ['contract_manifest.json', *names]:
        body = normalize(name, manifest if name == 'contract_manifest.json' else read_input(name))
        encoded = name.encode('utf-8')
        digest.update(len(encoded).to_bytes(8, 'big'))
        digest.update(encoded)
        digest.update(len(body).to_bytes(8, 'big'))
        digest.update(body)
    return digest.hexdigest()


def current():
    package = __package__
    manifest = pkgutil.get_data(package, 'contract_manifest.json')

    def read_input(name):
        if name.startswith('worlds/fe_engage/'):
            # Hash the files the generator actually imports, including in a ZIP.
            return pkgutil.get_data(package, name.removeprefix('worlds/fe_engage/'))
        # Source-tree imports and packaged APWorlds use the same input bytes.
        root = Path(__file__).resolve().parents[2]
        local = root / name
        if local.is_file():
            return local.read_bytes()
        return pkgutil.get_data(package, 'contract_inputs/' + name)

    return calculate(manifest, read_input)
