"""Extract selected files from a local RomFS export; no keys or game data bundled."""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import struct


def entries(stream):
    stream.seek(0, 2)
    length = stream.tell()
    stream.seek(0)
    header = stream.read(80)
    if len(header) != 80:
        raise ValueError("Truncated RomFS header")
    h = struct.unpack('<10Q', header)
    if h[0] != 80:
        raise ValueError("Unsupported RomFS header")
    tables = []
    for offset, size in [(h[3], h[4]), (h[7], h[8])]:
        if size > 128 * 1024 * 1024 or offset + size > length:
            raise ValueError("Invalid metadata bounds")
        stream.seek(offset)
        tables.append(stream.read(size))
    dirs, files = tables
    pending = [(0, PurePosixPath('/'))]
    seen_dirs, seen_files = set(), set()

    def name(table, offset, header_size, size):
        if offset + header_size + size > len(table):
            raise ValueError("Metadata name out of bounds")
        result = table[offset + header_size:offset + header_size + size].decode('utf-8')
        if result in ('.', '..') or '/' in result or '\\' in result or ':' in result:
            raise ValueError("Unsafe entry name")
        return result

    while pending:
        offset, parent = pending.pop()
        if offset in seen_dirs or offset + 24 > len(dirs):
            raise ValueError("Invalid or cyclic directory")
        seen_dirs.add(offset)
        _, sibling, child, file_offset, _, size = struct.unpack_from('<6I', dirs, offset)
        directory = parent / name(dirs, offset, 24, size)
        if sibling != 0xffffffff:
            pending.append((sibling, parent))
        if child != 0xffffffff:
            pending.append((child, directory))
        while file_offset != 0xffffffff:
            if file_offset in seen_files or file_offset + 32 > len(files):
                raise ValueError("Invalid or cyclic file")
            seen_files.add(file_offset)
            _, sibling, data, data_size, _, size = struct.unpack_from('<IIQQII', files, file_offset)
            filename = name(files, file_offset, 32, size)
            if not filename or h[9] + data + data_size > length:
                raise ValueError("Invalid file bounds/name")
            yield str(directory / filename), h[9] + data, data_size
            file_offset = sibling


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('romfs', type=Path)
    parser.add_argument('out', type=Path)
    parser.add_argument('--all-deployments', action='store_true',
                        help='Include every deployment bundle for a campaign-wide behavior audit.')
    args = parser.parse_args()
    root = args.out.resolve()
    selected = []
    chapters = {'m001', 'm002', 'm003', 'm010', 'm011', 'm021', 'm022'}
    with args.romfs.open('rb') as source:
        for path, offset, size in entries(source):
            lower = path.lower()
            base = PurePosixPath(path).name.split('.')[0]
            wanted = '/fe_assets_scripts/' in lower or (
                '/fe_assets_gamedata/dispos/' in lower and (args.all_deployments or base in chapters)) or (
                '/fe_assets_gamedata/' in lower and PurePosixPath(lower).name
                in {'chapter.xml.bundle', 'person.xml.bundle', 'god.xml.bundle'})
            if not wanted:
                continue
            if size > 32 * 1024 * 1024:
                raise ValueError("Selected asset unexpectedly large")
            target = root.joinpath(*PurePosixPath(path).parts[1:]).resolve()
            if not target.is_relative_to(root):
                raise ValueError("Output escapes extraction root")
            target.parent.mkdir(parents=True, exist_ok=True)
            source.seek(offset)
            body = source.read(size)
            if len(body) != size:
                raise ValueError("Truncated selected asset")
            if target.exists() and target.read_bytes() != body:
                raise ValueError("Refusing to replace a different extracted asset")
            target.write_bytes(body)
            selected.append({'path': path, 'size': size, 'sha256': hashlib.sha256(body).hexdigest()})
    root.mkdir(parents=True, exist_ok=True)
    (root / 'manifest.json').write_text(json.dumps(selected, indent=2) + '\n', encoding='utf-8')
    print(f"Extracted {len(selected)} selected assets ({sum(x['size'] for x in selected)} bytes)")


if __name__ == '__main__':
    main()
