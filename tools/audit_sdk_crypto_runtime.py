"""Audit selected runtime exports in a locally supplied SDK NSO (no binary output).

Requires local lz4 and capstone packages. Reports exported function metadata and
direct calls, resolving AArch64 PLT entries through dynamic relocations. This is
static evidence, not runtime ABI or entropy qualification.
"""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / '.tools/python'))
import lz4.block
from capstone import Cs, CS_ARCH_ARM64, CS_MODE_LITTLE_ENDIAN


def inspect(path, include_exports=False):
    body = path.read_bytes()
    if body[:4] != b'NSO0':
        raise ValueError('Expected NSO0 SDK')
    flags = struct.unpack_from('<I', body, 12)[0]
    segments = []
    for index in range(3):
        offset, address, size = struct.unpack_from('<III', body, 16 + 16 * index)
        compressed = struct.unpack_from('<I', body, 96 + 4 * index)[0]
        data = (lz4.block.decompress(body[offset:offset + compressed], uncompressed_size=size)
                if flags & (1 << index) else body[offset:offset + size])
        if len(data) != size:
            raise ValueError('Truncated SDK segment')
        segments.append((address, data))
    memory = bytearray(max(address + len(data) for address, data in segments))
    for address, data in segments:
        memory[address:address + len(data)] = data
    mod = struct.unpack_from('<I', memory, 4)[0]
    dynamic = mod + struct.unpack_from('<i', memory, mod + 4)[0]
    tags = {}
    while True:
        key, value = struct.unpack_from('<QQ', memory, dynamic)
        dynamic += 16
        if not key:
            break
        tags[key] = value
    symbols = []
    for index in range(struct.unpack_from('<I', memory, tags[4] + 4)[0]):
        name, info, other, section, address, size = struct.unpack_from(
            '<IBBHQQ', memory, tags[6] + 24 * index)
        start = tags[5] + name
        end = memory.index(0, start)
        symbols.append(dict(name=memory[start:end].decode('utf-8'), address=address,
                            size=size, defined=section != 0))
    by_address = {symbol['address']: symbol for symbol in symbols if symbol['defined']}
    relocations = {}
    for start, size in [(tags.get(7, 0), tags.get(8, 0)),
                        (tags.get(23, 0), tags.get(2, 0))]:
        for offset in range(start, start + size, 24):
            address, info, addend = struct.unpack_from('<QQq', memory, offset)
            if info >> 32:
                relocations[address] = symbols[info >> 32]
    cs = Cs(CS_ARCH_ARM64, CS_MODE_LITTLE_ENDIAN)
    cs.detail = True

    def resolve(address):
        code = list(cs.disasm(memory[address:address + 16], address))
        if len(code) == 4 and [i.mnemonic for i in code] == ['adrp', 'ldr', 'add', 'br']:
            got = code[0].operands[1].imm + code[1].operands[1].mem.disp
            if got in relocations:
                return relocations[got]
        return by_address.get(address)

    roots = [s for s in symbols if s['defined'] and (
        '__nnmusl_pthread_rwlock_' in s['name'] or s['name'] in {
            '__nnmusl_pthread_once', '__nnmusl_MutexInit', '__nnmusl_MutexLock',
            '_ZN2nn6crypto15InitializeCsrngEv',
            '__nnmusl_MutexUnlock', '_ZN2nn2os19GenerateRandomBytesEPvm',
            '_ZN2nn6crypto36GenerateCryptographicallyRandomBytesEPvm',
            '_ZN2nn2os26InitializeReaderWriterLockEPNS0_20ReaderWriterLockTypeE'})]
    result = []
    for symbol in roots:
        address, size = symbol['address'], symbol['size']
        calls = []
        for instruction in cs.disasm(memory[address:address + size], address):
            if instruction.mnemonic in ('bl', 'b') and instruction.operands[0].type == 2:
                target = instruction.operands[0].imm
                callee = resolve(target)
                calls.append(dict(site=hex(instruction.address), target=hex(target),
                                  symbol=callee['name'] if callee else None,
                                  resolved_address=hex(callee['address']) if callee else None))
        result.append(dict(name=symbol['name'], address=hex(address), size=size, calls=calls))
    # Engage 2.0.0's CSRNG implementation constructs this vtable. Record
    # relative relocations so its indirect service call can be traced locally.
    csrng_vtable = []
    for offset in range(tags.get(7, 0), tags.get(7, 0) + tags.get(8, 0), 24):
        address, info, addend = struct.unpack_from('<QQq', memory, offset)
        if 0xc3ac00 <= address < 0xc3ac48:
            csrng_vtable.append(dict(address=hex(address), relocation=hex(info),
                                     addend=hex(addend)))
    report = dict(sdk_sha256=hashlib.sha256(body).hexdigest(),
                limits='Static direct-call/PLT audit only; not live ABI or entropy qualification.',
                functions=result, engage_200_csrng_vtable=csrng_vtable)
    if include_exports:
        report['exported_names'] = sorted({s['name'] for s in symbols if s['defined']})
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('sdk', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    report = inspect(args.sdk)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
    print(json.dumps({'functions': len(report['functions']), 'output': str(args.output)}))


if __name__ == '__main__':
    main()
