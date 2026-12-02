"""Index direct AArch64 B/BL sites in a locally supplied decompressed text segment."""
import argparse
import hashlib
import json
from pathlib import Path
import struct

TARGETS = {
    'MapDispos.ActualData.GetUnit': 0x24bf350,
    'ScriptUnit.UnitJoinImpl': 0x2199cb0,
    'UnitUtil.JoinUnit.PersonData': 0x1c73960,
    'ScriptUnit.GodUnitCreate': 0x21a07c0,
    'ScriptUnit.GodUnitDelete': 0x21a0870,
    'ScriptUnit.GodUnitSetEscape': 0x21a0a60,
    'BasicMenu.CloseParentMenu': 0x245e9e0,
    'MainSequence.JumpToLabelImpl': 0x1edd130,
    'MainSequence.TryJumpToContinueMap': 0x1ede310,
}


def branch(word, address):
    opcode = word >> 26
    if opcode not in (0b000101, 0b100101):
        return None
    displacement = word & 0x3ffffff
    if displacement & 0x2000000:
        displacement -= 0x4000000
    return ('bl' if opcode == 0b100101 else 'b', address + 4 * displacement)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('text', type=Path)
    parser.add_argument('out', type=Path)
    args = parser.parse_args()
    body = args.text.read_bytes()
    targets = {address: name for name, address in TARGETS.items()}
    sites = {name: [] for name in TARGETS}
    for address in range(0, len(body) - 3, 4):
        result = branch(struct.unpack_from('<I', body, address)[0], address)
        if result and result[1] in targets:
            sites[targets[result[1]]].append({'address': hex(address), 'instruction': result[0]})
    report = {'text_sha256': hashlib.sha256(body).hexdigest(),
              'limits': 'Direct branches only. Indirect/delegate calls and runtime reachability are not established.',
              'targets': {name: {'target': hex(TARGETS[name]), 'sites': value} for name, value in sites.items()}}
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
    print(json.dumps({name: len(value) for name, value in sites.items()}))


if __name__ == '__main__':
    main()
