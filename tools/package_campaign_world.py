"""Build an APWorld from authored sources."""
import argparse
from io import BytesIO
from pathlib import Path
import json
import zipfile

ROOT = Path(__file__).resolve().parents[1]


def validate_shop_callbacks(catalog):
    rows = catalog['locations']
    if len(rows) != 10:
        raise ValueError('Shop catalog requires exactly ten native callback rows')
    for index, row in enumerate(rows):
        shop = 'weapon' if index % 2 == 0 else 'item'
        if (row['code'], row['mission'], row['key'], row['shop']) != (
            6310322 + index, 0, f'shop.{shop}.{index // 2 + 1}', shop
        ):
            raise ValueError(f'Shop catalog callback identity differs at row {index}')


def world_bytes():
    world = ROOT / 'worlds/fe_engage'
    validate_shop_callbacks(json.loads((world / 'shop_catalog.json').read_bytes()))
    manifest = json.loads((world / 'contract_manifest.json').read_bytes())
    names = manifest['inputs']
    if names != sorted(set(names)):
        raise ValueError('Contract inputs must be unique and sorted')
    out = BytesIO()
    with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED) as archive:
        info = zipfile.ZipInfo('archipelago.json', (2026, 11, 2, 0, 0, 0))
        info.compress_type = zipfile.ZIP_DEFLATED
        archive.writestr(info, json.dumps(json.loads((world / 'world_manifest.json').read_bytes())))
        for name in ('contract_manifest.json', 'world_manifest.json'):
            info = zipfile.ZipInfo('fe_engage/' + name, (2026, 11, 2, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            archive.writestr(info, (world / name).read_bytes())
        # Package generator code independently of the compatibility manifest.
        package_files = {path.relative_to(ROOT).as_posix() for path in world.iterdir()
                         if path.suffix in ('.py', '.json')
                         and path.name not in ('contract_manifest.json', 'world_manifest.json')}
        for name in sorted(package_files.union(names)):
            source = (ROOT / name).resolve()
            if '..' in name or '\\' in name or name.startswith('/') or not source.is_relative_to(ROOT.resolve()):
                raise ValueError('Unsafe contract input path')
            if name.startswith('worlds/fe_engage/'):
                destination = name.removeprefix('worlds/')
            else:
                destination = 'fe_engage/contract_inputs/' + name
            info = zipfile.ZipInfo(destination, (2026, 11, 2, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            archive.writestr(info, source.read_bytes())
    return out.getvalue()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    default_folder = 'release'
    target = args.output or ROOT / 'artifacts' / default_folder / 'fe_engage.apworld'
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(world_bytes())
    print(target)
